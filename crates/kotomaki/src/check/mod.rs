//! 検査の登録と実行。

mod body;
mod layout;
mod rules;

use kotomaki_core::project::Project;
use kotomaki_core::report::Report;

use crate::cli::{CheckArgs, Format};
use crate::output::{Outcome, check_json, count_line, reports_text};
use crate::rules::{affecting, all_editions};
use crate::target::{Failure, open, scoped};

/// 検査の1つ。文書の全体を調べ、見つけた報告をすべて返す。
pub(crate) type Check = fn(&Project) -> Vec<Report>;

/// 検査の一覧。検査を足すときは、ここに1行足す。
const CHECKS: &[Check] = &[layout::check, body::check, rules::check];

/// すべての検査を動かし、結果をまとめる。処理を実行できなければ、日本語の理由を返す。
pub(crate) fn run(args: &CheckArgs) -> Result<Outcome, String> {
    run_checks(args, CHECKS)
}

fn run_checks(args: &CheckArgs, checks: &[Check]) -> Result<Outcome, String> {
    let reports = match open(&args.common.target) {
        Ok(opened) => {
            let found = checks
                .iter()
                .flat_map(|check| check(&opened.project))
                .collect();
            let editions = all_editions(&opened.project);
            let editions: Vec<_> = editions.iter().collect();
            scoped(found, &opened.target, &affecting(&opened, &editions))
        }
        Err(Failure::Config(reports)) => reports,
        Err(Failure::CannotRun(reason)) => return Err(reason),
    };
    let stdout = match args.common.format {
        Format::Text => reports_text(&reports) + &count_line(&reports),
        Format::Json => check_json(&reports),
    };
    Ok(Outcome::new(stdout, String::new(), &reports))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use kotomaki_core::report::{Code, ProjectPath};
    use tempfile::TempDir;

    use super::*;
    use crate::cli::CommonArgs;

    const UNKNOWN_KEY: &str =
        "kotomaki.toml:1:1: 警告: 「title」は、知らない項目です [layout/config-unknown-key]\n";

    fn project(config: &str) -> TempDir {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("kotomaki.toml"), config).unwrap();
        fs::write(temp.path().join("010.md"), "").unwrap();
        temp
    }

    #[track_caller]
    fn assert_run(target: &Path, checks: &[Check], code: u8, expected: &str) {
        let args = CheckArgs {
            common: CommonArgs {
                target: target.to_owned(),
                format: Format::Text,
            },
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let written = run_checks(&args, checks)
            .unwrap()
            .write(&mut stdout, &mut stderr);
        assert_eq!(String::from_utf8(stdout).unwrap(), expected);
        assert_eq!(String::from_utf8(stderr).unwrap(), "");
        assert_eq!(written, Ok(code));
    }

    fn warnings_around_the_config(_: &Project) -> Vec<Report> {
        ["人物.rules", "010.md"]
            .map(|path| Report::warning(Code::new("test/any"), ProjectPath::new(path), "説明"))
            .to_vec()
    }

    fn error_outside_the_root(_: &Project) -> Vec<Report> {
        vec![Report::error(
            Code::new("test/outside"),
            ProjectPath::new("../共通/文庫.css"),
            "説明",
        )]
    }

    #[test]
    fn reports_of_an_added_check_are_merged_in_order() {
        let temp = project("title = 1\n");
        assert_run(
            temp.path(),
            &[layout::check, warnings_around_the_config],
            0,
            &format!(
                "010.md: 警告: 説明 [test/any]\n\
                 {UNKNOWN_KEY}\
                 人物.rules: 警告: 説明 [test/any]\n\
                 エラー 0 件、警告 3 件\n"
            ),
        );
    }

    #[test]
    fn error_outside_the_root_fails_only_when_the_root_is_the_target() {
        let temp = project("title = 1\n");
        let checks: &[Check] = &[layout::check, error_outside_the_root];
        assert_run(
            temp.path(),
            checks,
            1,
            &format!(
                "../共通/文庫.css: エラー: 説明 [test/outside]\n\
                 {UNKNOWN_KEY}エラー 1 件、警告 1 件\n"
            ),
        );
        assert_run(
            &temp.path().join("010.md"),
            checks,
            0,
            &format!("{UNKNOWN_KEY}エラー 0 件、警告 1 件\n"),
        );
    }

    #[test]
    fn checks_do_not_run_when_the_config_has_an_error() {
        let temp = project("b =\n");
        assert_run(
            temp.path(),
            &[|_| panic!("設定に誤りがあるのに、検査が動いた")],
            1,
            "kotomaki.toml:1:4: エラー: TOML の書き方に誤りがあります [layout/config-syntax]\n\
             エラー 1 件、警告 0 件\n",
        );
    }
}
