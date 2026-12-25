//! 検査のコマンドの出力、出し先、終了コードのテスト。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

const CONFIG: &str = r#"title = "旅"

[[edition]]
name = "文庫"
rules = "判型/共通.rules"
css = "../共通/文庫.css"

[[edition]]
name = "四六"
rules = "判型/共通.rules"
css = "/四六.css"
"#;

const UNKNOWN_KEY: &str =
    "kotomaki.toml:1:1: 警告: 「title」は、知らない項目です [layout/config-unknown-key]\n";
const EDITION_ERRORS: &str = "\
kotomaki.toml:5:9: エラー: 注釈のファイル「判型/共通.rules」がありません [layout/edition-file-missing]
kotomaki.toml:10:9: エラー: 注釈のファイル「判型/共通.rules」がありません [layout/edition-file-missing]
kotomaki.toml:11:7: エラー: CSS のファイル「/四六.css」は、絶対パスです。根からの相対パスで書いてください [layout/edition-path-absolute]
";
const UNEVEN_DIGITS: &str = "\
020_第一章: 警告: 番号の桁数がそろっていません（1桁: 2_再会.md、3桁: 010_出会い.md） [layout/uneven-digits]
  020_第一章/2_再会.md: 1桁の番号
  020_第一章/010_出会い.md: 3桁の番号
";
const NESTED: &str = "030_外伝: 警告: 中に kotomaki.toml があるので、別のプロジェクトとみなし、本文に含めません [layout/nested-project]\n";

/// パスと中身の組から、一時フォルダの中の `作品` をプロジェクトの根として作る。
fn project(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("作品");
    for (path, content) in files {
        let mut real = root.clone();
        for name in path.split('/') {
            if name == ".." {
                real.pop();
            } else {
                real.push(name);
            }
        }
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(real, content).unwrap();
    }
    (temp, root)
}

fn novel(config: &str) -> (TempDir, PathBuf) {
    project(&[
        ("kotomaki.toml", config),
        ("_下書き/010.md", ""),
        ("010_序章.md", ""),
        ("020_第一章/2_再会.md", ""),
        ("020_第一章/010_出会い.md", ""),
        ("030_外伝/kotomaki.toml", ""),
        ("../共通/文庫.css", ""),
    ])
}

#[track_caller]
fn assert_check(folder: &Path, args: &[&str], code: i32, stdout: &str, stderr: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .current_dir(folder)
        .arg("check")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), stderr);
    assert_eq!(output.status.code(), Some(code));
}

#[test]
fn project_without_problems_reports_nothing() {
    let (_temp, root) = project(&[
        (
            "kotomaki.toml",
            "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\ncss = \"../共通/文庫.css\"\n",
        ),
        ("文庫.rules", ""),
        ("../共通/文庫.css", ""),
        ("010_序章.md", ""),
    ]);
    assert_check(&root, &[], 0, "エラー 0 件、警告 0 件\n", "");
    assert_check(
        &root,
        &["--format", "json"],
        0,
        "{\n  \"version\": 1,\n  \"reports\": []\n}\n",
        "",
    );
}

#[test]
fn every_problem_of_the_document_and_of_all_editions_is_reported_in_order() {
    let (_temp, root) = novel(CONFIG);
    let expected =
        format!("{UNEVEN_DIGITS}{NESTED}{UNKNOWN_KEY}{EDITION_ERRORS}エラー 3 件、警告 3 件\n");
    assert_check(&root, &[], 1, &expected, "");
    assert_check(&root, &["."], 1, &expected, "");
}

#[test]
fn warnings_alone_do_not_fail() {
    let (_temp, root) = novel("title = 1\n");
    assert_check(
        &root,
        &[],
        0,
        &format!("{UNEVEN_DIGITS}{NESTED}{UNKNOWN_KEY}エラー 0 件、警告 3 件\n"),
        "",
    );
}

#[test]
fn narrowed_target_keeps_its_own_problems_and_the_config() {
    let (_temp, root) = novel(CONFIG);
    assert_check(
        &root,
        &["020_第一章"],
        1,
        &format!("{UNEVEN_DIGITS}{UNKNOWN_KEY}{EDITION_ERRORS}エラー 3 件、警告 2 件\n"),
        "",
    );
    assert_check(
        &root.join("020_第一章"),
        &["010_出会い.md"],
        1,
        &format!("{UNKNOWN_KEY}{EDITION_ERRORS}エラー 3 件、警告 1 件\n"),
        "",
    );
    let (_temp, root) = novel("");
    assert_check(&root, &["010_序章.md"], 0, "エラー 0 件、警告 0 件\n", "");
}

#[test]
fn json_holds_only_the_version_and_the_reports() {
    let (_temp, root) = novel(
        "title = 1\n[[edition]]\nname = \"文庫\"\n[[edition]]\nname = \"四六\"\nrules = \"ない.rules\"\n",
    );
    assert_check(
        &root,
        &["020_第一章", "--format", "json"],
        1,
        r#"{
  "version": 1,
  "reports": [
    {
      "code": "layout/uneven-digits",
      "severity": "warning",
      "message": "番号の桁数がそろっていません（1桁: 2_再会.md、3桁: 010_出会い.md）",
      "path": "020_第一章",
      "related": [
        {
          "path": "020_第一章/2_再会.md",
          "message": "1桁の番号"
        },
        {
          "path": "020_第一章/010_出会い.md",
          "message": "3桁の番号"
        }
      ]
    },
    {
      "code": "layout/config-unknown-key",
      "severity": "warning",
      "message": "「title」は、知らない項目です",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 0,
          "line": 1,
          "column": 1
        },
        "end": {
          "offset": 5,
          "line": 1,
          "column": 6
        }
      }
    },
    {
      "code": "layout/edition-file-missing",
      "severity": "error",
      "message": "注釈のファイル「ない.rules」がありません",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 74,
          "line": 6,
          "column": 9
        },
        "end": {
          "offset": 88,
          "line": 6,
          "column": 19
        }
      }
    }
  ]
}
"#,
        "",
    );
}

#[test]
fn config_error_shows_only_the_config_reports() {
    let (_temp, root) = novel(
        "title = 1\n[body]\nreading = \"詩\"\n[[edition]]\nname = \"文庫\"\nrules = \"ない.rules\"\n",
    );
    assert_check(
        &root,
        &[],
        1,
        &format!(
            "{UNKNOWN_KEY}kotomaki.toml:3:11: エラー: \
             「reading」には、\"technical\" か \"novel\" を書いてください [layout/config-value]\n\
             エラー 1 件、警告 1 件\n"
        ),
        "",
    );
    let (_temp, root) = novel("a = 1\nb =\n");
    assert_check(
        &root,
        &["010_序章.md"],
        1,
        "kotomaki.toml:2:4: エラー: TOML の書き方に誤りがあります [layout/config-syntax]\n\
         エラー 1 件、警告 0 件\n",
        "",
    );
}

#[test]
fn config_error_in_json_is_an_ordinary_report() {
    let (_temp, root) = novel("[body]\nreading = \"詩\"\n");
    assert_check(
        &root,
        &["--format", "json"],
        1,
        r#"{
  "version": 1,
  "reports": [
    {
      "code": "layout/config-value",
      "severity": "error",
      "message": "「reading」には、\"technical\" か \"novel\" を書いてください",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 17,
          "line": 2,
          "column": 11
        },
        "end": {
          "offset": 22,
          "line": 2,
          "column": 14
        }
      }
    }
  ]
}
"#,
        "",
    );
}

#[test]
fn target_that_cannot_be_checked_is_a_reason() {
    let (_temp, root) = novel(CONFIG);
    for (target, reason) in [
        ("ない章", "対象「ない章」がありません"),
        (
            "_下書き",
            "対象「_下書き」は本文に含まれません。\
             名前が「_」で始まるファイルとフォルダは、中身ごと本文から除きます",
        ),
    ] {
        for format in ["text", "json"] {
            assert_check(
                &root,
                &[target, "--format", format],
                2,
                "",
                &format!("エラー: {reason}\n"),
            );
        }
    }
}
