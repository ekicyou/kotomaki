//! 対象の指定からプロジェクトを開く処理と、対象による報告の絞り込み。

use std::collections::BTreeSet;
use std::path::Path;

use kotomaki_core::project::{
    Config, EditionSetting, Exclusion, LocateError, Location, OpenError, Project, locate,
};
use kotomaki_core::report::{ProjectPath, Report, sort_reports};

const CONFIG_FILE: &str = "kotomaki.toml";
const INHERITED_FILES: [&str; 2] = ["_kotomaki.rules", "_kotomaki.css"];
const UNREADABLE_FOLDER: &str = "layout/unreadable-folder";

/// 対象から開いたプロジェクト。
pub(crate) struct Opened {
    pub(crate) project: Project,
    /// 根から対象までのパス。
    pub(crate) target: ProjectPath,
    /// 対象の中にある本文のファイル。文書の中の順。
    pub(crate) files: Vec<ProjectPath>,
}

/// 一覧や検査に進めない理由。
#[derive(Debug)]
pub(crate) enum Failure {
    /// `kotomaki.toml` に誤りがある。警告も含む、設定の報告のすべて。終了コードは 1。
    Config(Vec<Report>),
    /// 処理を実行できない。標準エラー出力に書く、日本語の理由。終了コードは 2。
    CannotRun(String),
}

/// 対象のファイルかフォルダから、根を探してプロジェクトを開き、対象の中の本文のファイルを選ぶ。
pub(crate) fn open(given: &Path) -> Result<Opened, Failure> {
    let Location { root, target } =
        locate(given).map_err(|error| Failure::CannotRun(locate_reason(given, &error)))?;
    let project = Project::open(&root).map_err(|error| open_failure(given, &root, error))?;
    let files = project
        .select(&target)
        .map_err(|exclusion| Failure::CannotRun(exclusion_reason(given, exclusion)))?
        .into_iter()
        .cloned()
        .collect();
    Ok(Opened {
        project,
        target,
        files,
    })
}

/// 名前の一致する出力の設定。
pub(crate) fn find_edition<'a>(
    config: &'a Config,
    name: &str,
) -> Result<&'a EditionSetting, Failure> {
    let editions = &config.editions;
    if let Some(edition) = editions.iter().find(|edition| edition.name == name) {
        return Ok(edition);
    }
    let usable = if editions.is_empty() {
        format!("{CONFIG_FILE} に出力の設定がありません")
    } else {
        let names: String = editions
            .iter()
            .map(|edition| format!("「{}」", edition.name))
            .collect();
        format!("使える名前は{names}です")
    };
    Err(Failure::CannotRun(format!(
        "名前が「{name}」の出力の設定はありません。{usable}"
    )))
}

/// 対象で絞り、決めた順に並べた報告。
///
/// `keep` は、対象の外にあっても報告を残すファイルの集合。
pub(crate) fn scoped(
    mut reports: Vec<Report>,
    target: &ProjectPath,
    keep: &BTreeSet<ProjectPath>,
) -> Vec<Report> {
    reports.retain(|report| in_scope(report, target, keep));
    sort_reports(&mut reports);
    reports
}

/// 対象を絞ったときに、報告を残すか。
///
/// 根が対象なら、根の外のファイルの報告も含めてすべて残す。根より下が対象なら、対象の中の報告と、
/// 根から対象までの各フォルダにある設定と継承のファイルの報告を残す。根を読めない報告は、本文を
/// 1つも調べられなかったことを示すので、いつも残す。`keep` にあるファイルの報告も残す。
fn in_scope(report: &Report, target: &ProjectPath, keep: &BTreeSet<ProjectPath>) -> bool {
    let root = ProjectPath::root();
    let path = &report.path;
    *target == root
        || path.is_in(target)
        || keep.contains(path)
        || (*path == root && report.code.as_str() == UNREADABLE_FOLDER)
        || path.parent().is_some_and(|folder| {
            folder.is_in(&root)
                && target.is_in(&folder)
                && path.file_name().is_some_and(is_config_or_inherited)
        })
}

fn is_config_or_inherited(name: &str) -> bool {
    name == CONFIG_FILE
        || INHERITED_FILES
            .iter()
            .any(|fixed| fixed.to_uppercase() == name.to_uppercase())
}

fn locate_reason(given: &Path, error: &LocateError) -> String {
    let given = shown(given);
    match error {
        LocateError::TargetNotFound => format!("対象「{given}」がありません"),
        LocateError::TargetUnreadable(cause) => {
            format!("対象「{given}」か、{CONFIG_FILE} を探すフォルダを読めません（{cause}）")
        }
        LocateError::TargetNotUnicode => format!(
            "対象「{given}」を開けません。プロジェクトの根から対象までの名前に、\
             Unicode の文字として読めないものがあります"
        ),
        LocateError::TargetThroughLink { link } => format!(
            "対象「{given}」は、リンク「{}」を通っています。リンクを通らないパスを指定してください",
            shown(link)
        ),
        LocateError::RootNotFound { start } => format!(
            "対象「{given}」のプロジェクトが見つかりません。\
             フォルダ「{}」から上へ順に探しましたが、{CONFIG_FILE} がありません",
            shown(start)
        ),
        LocateError::ConfigIsLink { path } => format!(
            "対象「{given}」のプロジェクトを開けません。\
             「{}」がリンクになっています。リンクではなく、ファイルを置いてください",
            shown(path)
        ),
    }
}

fn open_failure(given: &Path, root: &Path, error: OpenError) -> Failure {
    match error {
        OpenError::Config(reports) => Failure::Config(reports),
        OpenError::Unreadable(cause) => Failure::CannotRun(format!(
            "対象「{}」のプロジェクトを開けません。「{}」を読めません（{cause}）",
            shown(given),
            shown(&root.join(CONFIG_FILE))
        )),
    }
}

fn exclusion_reason(given: &Path, exclusion: Exclusion) -> String {
    let reason = match exclusion {
        Exclusion::Underscore => {
            "名前が「_」で始まるファイルとフォルダは、中身ごと本文から除きます"
        }
        Exclusion::Dot => "名前が「.」で始まるファイルとフォルダは、中身ごと本文から除きます",
        Exclusion::NotMarkdown => "本文に含めるのは、拡張子が .md のファイルだけです",
        Exclusion::Link => "リンクと、リンクの先は本文から除きます",
        Exclusion::OtherProject => {
            "中に別の kotomaki.toml があるフォルダは、別のプロジェクトとみなします"
        }
        Exclusion::UnreadableFolder => "対象より上に、読めないフォルダがあります",
        Exclusion::NotListed => "本文のファイルを調べたときに、対象が見つかりませんでした",
    };
    format!("対象「{}」は本文に含まれません。{reason}", shown(given))
}

fn shown(path: &Path) -> String {
    without_verbatim_prefix(&path.to_string_lossy())
}

/// Windows の絶対パスから、`canonicalize` が付ける `\\?\` を除く。
fn without_verbatim_prefix(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
            // `Volume{…}` などは、`\\?\` を除くと開けないパスになる。
            None => path.to_owned(),
        },
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::{fs, io};

    use kotomaki_core::report::Code;
    use tempfile::TempDir;

    use super::*;

    /// パスと中身の組から、一時フォルダの中にファイルを作る。
    fn tree(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        for (path, content) in files {
            let mut real = base.clone();
            real.extend(path.split('/'));
            fs::create_dir_all(real.parent().unwrap()).unwrap();
            fs::write(real, content).unwrap();
        }
        (temp, base)
    }

    #[track_caller]
    fn opened(target: &Path) -> Opened {
        match open(target) {
            Ok(opened) => opened,
            Err(failure) => panic!("{target:?}: {failure:?}"),
        }
    }

    #[track_caller]
    fn reason(failure: Failure) -> String {
        match failure {
            Failure::CannotRun(reason) => reason,
            Failure::Config(reports) => panic!("{reports:?}"),
        }
    }

    #[track_caller]
    fn open_reason(target: &Path) -> String {
        match open(target) {
            Ok(_) => panic!("{target:?} を開けた"),
            Err(failure) => reason(failure),
        }
    }

    fn report(path: &str) -> Report {
        Report::warning(Code::new("test/any"), ProjectPath::new(path), "説明")
    }

    #[test]
    fn opens_the_project_that_contains_the_target() {
        let (_temp, base) = tree(&[
            ("kotomaki.toml", ""),
            ("010_序章.md", ""),
            ("020_第一章/010_出会い.md", ""),
            ("020_第一章/020_別れ.md", ""),
        ]);
        for (given, target, files) in [
            (
                base.clone(),
                ".",
                &[
                    "010_序章.md",
                    "020_第一章/010_出会い.md",
                    "020_第一章/020_別れ.md",
                ][..],
            ),
            (
                base.join("020_第一章"),
                "020_第一章",
                &["020_第一章/010_出会い.md", "020_第一章/020_別れ.md"],
            ),
            (
                base.join("020_第一章").join("020_別れ.md"),
                "020_第一章/020_別れ.md",
                &["020_第一章/020_別れ.md"],
            ),
        ] {
            let opened = opened(&given);
            assert_eq!(opened.project.root(), base);
            assert_eq!(opened.target.as_str(), target);
            let found: Vec<&str> = opened.files.iter().map(ProjectPath::as_str).collect();
            assert_eq!(found, files, "{target}");
        }
    }

    #[test]
    fn config_errors_are_returned_even_when_the_target_is_not_in_the_text() {
        let (_temp, base) = tree(&[
            ("kotomaki.toml", "unknown = 1\n[body]\nreading = \"詩\"\n"),
            ("_下書き/010.md", ""),
        ]);
        let Err(Failure::Config(reports)) = open(&base.join("_下書き").join("010.md")) else {
            panic!("設定の誤りのはず");
        };
        let codes: Vec<&str> = reports.iter().map(|report| report.code.as_str()).collect();
        assert_eq!(codes, ["layout/config-unknown-key", "layout/config-value"]);
        for report in &reports {
            assert!(in_scope(
                report,
                &ProjectPath::new("_下書き/010.md"),
                &BTreeSet::new()
            ));
        }
    }

    #[test]
    fn missing_root_names_the_target_and_the_starting_folder() {
        let (_temp, base) = tree(&[("原稿/010.md", "")]);
        let start = base.join("原稿");
        let target = start.join("010.md");
        assert_eq!(
            open_reason(&target),
            format!(
                "対象「{}」のプロジェクトが見つかりません。\
                 フォルダ「{}」から上へ順に探しましたが、kotomaki.toml がありません",
                shown(&target),
                shown(&start),
            )
        );
    }

    #[test]
    fn missing_target_is_a_reason() {
        let (_temp, base) = tree(&[("kotomaki.toml", "")]);
        let target = base.join("ない.md");
        assert_eq!(
            open_reason(&target),
            format!("対象「{}」がありません", shown(&target))
        );
    }

    #[test]
    fn target_outside_the_text_is_a_reason() {
        let (_temp, base) = tree(&[("kotomaki.toml", ""), ("_下書き/010.md", "")]);
        let target = base.join("_下書き").join("010.md");
        assert_eq!(
            open_reason(&target),
            format!(
                "対象「{}」は本文に含まれません。\
                 名前が「_」で始まるファイルとフォルダは、中身ごと本文から除きます",
                shown(&target)
            )
        );
    }

    #[test]
    fn every_locate_error_has_its_own_reason() {
        let denied = || io::Error::new(io::ErrorKind::PermissionDenied, "OS の説明");
        let path = |name: &str| PathBuf::from(format!(r"\\?\C:\原稿\{name}"));
        for (error, expected) in [
            (LocateError::TargetNotFound, "対象「第一章」がありません"),
            (
                LocateError::TargetUnreadable(denied()),
                "対象「第一章」か、kotomaki.toml を探すフォルダを読めません（OS の説明）",
            ),
            (
                LocateError::TargetNotUnicode,
                "対象「第一章」を開けません。プロジェクトの根から対象までの名前に、\
                 Unicode の文字として読めないものがあります",
            ),
            (
                LocateError::TargetThroughLink {
                    link: path("別名")
                },
                "対象「第一章」は、リンク「C:\\原稿\\別名」を通っています。\
                 リンクを通らないパスを指定してください",
            ),
            (
                LocateError::RootNotFound {
                    start: path("第一章"),
                },
                "対象「第一章」のプロジェクトが見つかりません。\
                 フォルダ「C:\\原稿\\第一章」から上へ順に探しましたが、kotomaki.toml がありません",
            ),
            (
                LocateError::ConfigIsLink {
                    path: path("kotomaki.toml"),
                },
                "対象「第一章」のプロジェクトを開けません。\
                 「C:\\原稿\\kotomaki.toml」がリンクになっています。\
                 リンクではなく、ファイルを置いてください",
            ),
        ] {
            assert_eq!(locate_reason(Path::new("第一章"), &error), expected);
        }
    }

    #[test]
    fn config_without_permission_cannot_run() {
        let root = PathBuf::from("原稿");
        let error =
            OpenError::Unreadable(io::Error::new(io::ErrorKind::PermissionDenied, "OS の説明"));
        assert_eq!(
            reason(open_failure(Path::new("第一章"), &root, error)),
            format!(
                "対象「第一章」のプロジェクトを開けません。「{}」を読めません（OS の説明）",
                root.join("kotomaki.toml").display()
            )
        );
    }

    #[test]
    fn every_exclusion_has_its_own_reason() {
        for (exclusion, expected) in [
            (
                Exclusion::Underscore,
                "名前が「_」で始まるファイルとフォルダは、中身ごと本文から除きます",
            ),
            (
                Exclusion::Dot,
                "名前が「.」で始まるファイルとフォルダは、中身ごと本文から除きます",
            ),
            (
                Exclusion::NotMarkdown,
                "本文に含めるのは、拡張子が .md のファイルだけです",
            ),
            (Exclusion::Link, "リンクと、リンクの先は本文から除きます"),
            (
                Exclusion::OtherProject,
                "中に別の kotomaki.toml があるフォルダは、別のプロジェクトとみなします",
            ),
            (
                Exclusion::UnreadableFolder,
                "対象より上に、読めないフォルダがあります",
            ),
            (
                Exclusion::NotListed,
                "本文のファイルを調べたときに、対象が見つかりませんでした",
            ),
        ] {
            assert_eq!(
                exclusion_reason(Path::new("第一章"), exclusion),
                format!("対象「第一章」は本文に含まれません。{expected}")
            );
        }
    }

    #[test]
    fn edition_is_found_by_name() {
        let (_temp, base) = tree(&[(
            "kotomaki.toml",
            "[[edition]]\nname = \"文庫\"\n[[edition]]\nname = \"A5\"\n",
        )]);
        let project = opened(&base).project;
        assert_eq!(
            find_edition(project.config(), "A5").ok().unwrap().name,
            "A5"
        );
        for name in ["四六判", "", "a5"] {
            let failure = find_edition(project.config(), name).err().unwrap();
            assert_eq!(
                reason(failure),
                format!("名前が「{name}」の出力の設定はありません。使える名前は「文庫」「A5」です")
            );
        }
    }

    #[test]
    fn project_without_editions_says_so() {
        let (_temp, base) = tree(&[("kotomaki.toml", "")]);
        let project = opened(&base).project;
        for name in ["文庫", ""] {
            let failure = find_edition(project.config(), name).err().unwrap();
            assert_eq!(
                reason(failure),
                format!(
                    "名前が「{name}」の出力の設定はありません。kotomaki.toml に出力の設定がありません"
                )
            );
        }
    }

    #[test]
    fn verbatim_prefix_is_removed() {
        for (path, expected) in [
            (r"\\?\C:\原稿\010.md", r"C:\原稿\010.md"),
            (r"\\?\UNC\server\share\原稿", r"\\server\share\原稿"),
            (r"C:\原稿", r"C:\原稿"),
            (r"\\server\share", r"\\server\share"),
            (r"\\?\Volume{1a2b}\原稿", r"\\?\Volume{1a2b}\原稿"),
            ("/home/原稿", "/home/原稿"),
            (".", "."),
        ] {
            assert_eq!(without_verbatim_prefix(path), expected);
        }
    }

    #[test]
    fn root_target_keeps_every_report() {
        for path in [".", "kotomaki.toml", "020/010.md", "..", "../共通/文庫.css"] {
            assert!(
                in_scope(&report(path), &ProjectPath::root(), &BTreeSet::new()),
                "{path}"
            );
        }
    }

    #[test]
    fn folder_target_keeps_itself_and_the_inherited_files() {
        let target = ProjectPath::new("020/030");
        for (path, expected) in [
            ("020/030", true),
            ("020/030/010.md", true),
            ("020/030/040/_kotomaki.rules", true),
            ("kotomaki.toml", true),
            ("_kotomaki.rules", true),
            ("020/_kotomaki.css", true),
            ("020/_Kotomaki.CSS", true),
            ("020/030/_KOTOMAKI.rules", true),
            ("020/_kotomakı.rules", true),
            ("020/kotomaki.toml", true),
            ("Kotomaki.toml", false),
            (".", false),
            ("020", false),
            ("020/010.md", false),
            ("020/人物.rules", false),
            ("020/030-2.md", false),
            ("020/031/_kotomaki.css", false),
            ("010/_kotomaki.rules", false),
            ("../_kotomaki.rules", false),
            ("../共通/_kotomaki.css", false),
            ("../共通/文庫.css", false),
        ] {
            assert_eq!(
                in_scope(&report(path), &target, &BTreeSet::new()),
                expected,
                "{path}"
            );
        }
    }

    #[test]
    fn file_target_keeps_itself_and_the_inherited_files() {
        let target = ProjectPath::new("020/010.md");
        for (path, expected) in [
            ("020/010.md", true),
            ("kotomaki.toml", true),
            ("_kotomaki.css", true),
            ("020/_kotomaki.rules", true),
            ("020", false),
            ("020/020.md", false),
            ("010.md", false),
        ] {
            assert_eq!(
                in_scope(&report(path), &target, &BTreeSet::new()),
                expected,
                "{path}"
            );
        }
    }

    #[test]
    fn unreadable_root_is_kept_for_every_target() {
        let unreadable = |path| {
            Report::error(
                Code::new("layout/unreadable-folder"),
                ProjectPath::new(path),
                "フォルダを読めません",
            )
        };
        let target = ProjectPath::new("020/010.md");
        assert!(in_scope(&unreadable("."), &target, &BTreeSet::new()));
        assert!(!in_scope(&unreadable("030"), &target, &BTreeSet::new()));
    }

    #[test]
    fn kept_files_are_added_to_the_target() {
        let target = ProjectPath::new("020/010.md");
        let keep = BTreeSet::from(["人物.rules", "../共通/用語.rules"].map(ProjectPath::new));
        for (path, expected) in [
            ("人物.rules", true),
            ("../共通/用語.rules", true),
            ("020/010.md", true),
            ("_kotomaki.rules", true),
            ("020/人物.rules", false),
            ("../共通/_kotomaki.rules", false),
        ] {
            assert_eq!(in_scope(&report(path), &target, &keep), expected, "{path}");
        }
    }
}
