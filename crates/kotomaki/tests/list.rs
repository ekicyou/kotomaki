//! 一覧のコマンドの出力、出し先、終了コードのテスト。

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

use common::project;

const CONFIG: &str = r#"title = "旅"

[[edition]]
name = "文庫"
rules = "判型/文庫.rules"
css = "../共通/文庫.css"

[[edition]]
name = "四六"
rules = "判型/四六.rules"
css = "判型/四六.css"
"#;

const UNKNOWN_KEY: &str =
    "kotomaki.toml:1:1: 警告: 「title」は、知らない項目です [layout/config-unknown-key]\n";
const MISSING_RULES: &str = "kotomaki.toml:10:9: エラー: \
     注釈のファイル「判型/四六.rules」がありません [layout/edition-file-missing]\n";
const UNEVEN_DIGITS: &str = "\
020_第一章: 警告: 番号の桁数がそろっていません（1桁: 2_再会.md、3桁: 010_出会い.md） [layout/uneven-digits]
  020_第一章/2_再会.md: 1桁の番号
  020_第一章/010_出会い.md: 3桁の番号
";

fn novel() -> (TempDir, PathBuf) {
    project(&[
        ("kotomaki.toml", CONFIG),
        ("_kotomaki.rules", ""),
        ("_kotomaki.css", ""),
        ("_下書き/010.md", ""),
        ("020_第一章/_kotomaki.rules", ""),
        ("020_第一章/2_再会.md", ""),
        ("020_第一章/010_出会い.md", ""),
        ("010_序章.md", ""),
        ("判型/文庫.rules", ""),
        ("判型/四六.css", ""),
        ("../共通/文庫.css", ""),
    ])
}

fn command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kotomaki"));
    command.current_dir(folder).arg("list").args(args);
    command
}

#[track_caller]
fn assert_output(output: Output, code: i32, stdout: &str, stderr: &str) {
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), stderr);
    assert_eq!(output.status.code(), Some(code));
}

#[track_caller]
fn assert_list(folder: &Path, args: &[&str], code: i32, stdout: &str, stderr: &str) {
    assert_output(
        command(folder, args).output().unwrap(),
        code,
        stdout,
        stderr,
    );
}

#[track_caller]
fn assert_cannot_run(folder: &Path, args: &[&str], reason: &str) {
    for format in ["text", "json"] {
        let args = [args, &["--format", format]].concat();
        assert_list(folder, &args, 2, "", &format!("エラー: {reason}\n"));
    }
}

#[test]
fn root_lists_every_file_in_order_with_its_layers() {
    let (_temp, root) = novel();
    let expected = "\
010_序章.md
  注釈  _kotomaki.rules
  CSS   _kotomaki.css
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  020_第一章/_kotomaki.rules
  CSS   _kotomaki.css
020_第一章/2_再会.md
  注釈  _kotomaki.rules
  注釈  020_第一章/_kotomaki.rules
  CSS   _kotomaki.css
";
    let reports = format!("{UNEVEN_DIGITS}{UNKNOWN_KEY}");
    assert_list(&root, &[], 0, expected, &reports);
    assert_list(&root, &["."], 0, expected, &reports);
}

#[test]
fn folder_lists_its_files_with_layers_from_above() {
    let (_temp, root) = novel();
    let expected = "\
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  020_第一章/_kotomaki.rules
  CSS   _kotomaki.css
020_第一章/2_再会.md
  注釈  _kotomaki.rules
  注釈  020_第一章/_kotomaki.rules
  CSS   _kotomaki.css
";
    let reports = format!("{UNEVEN_DIGITS}{UNKNOWN_KEY}");
    assert_list(&root, &["020_第一章"], 0, expected, &reports);
    assert_list(&root.join("020_第一章"), &[], 0, expected, &reports);
}

#[test]
fn file_with_edition_lists_only_itself_with_the_edition_layers_last() {
    let (_temp, root) = novel();
    assert_list(
        &root,
        &["020_第一章/010_出会い.md", "--edition", "文庫"],
        0,
        "\
020_第一章/010_出会い.md
  注釈  _kotomaki.rules
  注釈  020_第一章/_kotomaki.rules
  注釈  判型/文庫.rules（出力の設定）
  CSS   _kotomaki.css
  CSS   ../共通/文庫.css（出力の設定）
",
        UNKNOWN_KEY,
    );
}

#[test]
fn missing_layer_of_the_selected_edition_is_an_error() {
    let (_temp, root) = novel();
    assert_list(
        &root,
        &["010_序章.md", "--edition", "四六"],
        1,
        "\
010_序章.md
  注釈  _kotomaki.rules
  CSS   _kotomaki.css
  CSS   判型/四六.css（出力の設定）
",
        &format!("{UNKNOWN_KEY}{MISSING_RULES}"),
    );
}

#[test]
fn json_holds_the_list_and_the_reports_in_one_value() {
    let (_temp, root) = novel();
    assert_list(
        &root,
        &["010_序章.md", "--edition", "四六", "--format", "json"],
        1,
        r#"{
  "version": 1,
  "files": [
    {
      "path": "010_序章.md",
      "rules": [
        {
          "path": "_kotomaki.rules",
          "origin": "folder"
        }
      ],
      "css": [
        {
          "path": "_kotomaki.css",
          "origin": "folder"
        },
        {
          "path": "判型/四六.css",
          "origin": "edition"
        }
      ]
    }
  ],
  "reports": [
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
      "message": "注釈のファイル「判型/四六.rules」がありません",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 139,
          "line": 10,
          "column": 9
        },
        "end": {
          "offset": 160,
          "line": 10,
          "column": 22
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
fn json_of_a_folder_lists_its_files_in_order() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010_序章.md", ""),
        ("020_第一章/_kotomaki.css", ""),
        ("020_第一章/020_別れ.md", ""),
        ("020_第一章/010_出会い.md", ""),
    ]);
    assert_list(
        &root,
        &["020_第一章", "--format", "json"],
        0,
        r#"{
  "version": 1,
  "files": [
    {
      "path": "020_第一章/010_出会い.md",
      "rules": [],
      "css": [
        {
          "path": "020_第一章/_kotomaki.css",
          "origin": "folder"
        }
      ]
    },
    {
      "path": "020_第一章/020_別れ.md",
      "rules": [],
      "css": [
        {
          "path": "020_第一章/_kotomaki.css",
          "origin": "folder"
        }
      ]
    }
  ],
  "reports": []
}
"#,
        "",
    );
}

#[test]
fn project_without_text_files_is_an_empty_list() {
    let (_temp, root) = project(&[("kotomaki.toml", "")]);
    assert_list(&root, &[], 0, "本文のファイルはありません\n", "");
    assert_list(
        &root,
        &["--format", "json"],
        0,
        "{\n  \"version\": 1,\n  \"files\": [],\n  \"reports\": []\n}\n",
        "",
    );
}

#[test]
fn config_error_shows_only_its_reports() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", "title = 1\n[body]\nreading = \"詩\"\n"),
        ("010_序章.md", ""),
        ("020_第一章/2_再会.md", ""),
        ("020_第一章/010_出会い.md", ""),
    ]);
    assert_list(
        &root,
        &["--edition", "ない"],
        1,
        "",
        &format!(
            "{UNKNOWN_KEY}kotomaki.toml:3:11: エラー: \
             「reading」には、\"technical\" か \"novel\" を書いてください [layout/config-value]\n"
        ),
    );
    assert_list(
        &root,
        &["--format", "json"],
        1,
        r#"{
  "version": 1,
  "files": [],
  "reports": [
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
      "code": "layout/config-value",
      "severity": "error",
      "message": "「reading」には、\"technical\" か \"novel\" を書いてください",
      "path": "kotomaki.toml",
      "range": {
        "start": {
          "offset": 27,
          "line": 3,
          "column": 11
        },
        "end": {
          "offset": 32,
          "line": 3,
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
fn config_that_is_not_toml_shows_only_its_report() {
    let (_temp, root) = project(&[("kotomaki.toml", "a = 1\nb =\n"), ("010_序章.md", "")]);
    assert_list(
        &root,
        &["010_序章.md"],
        1,
        "",
        "kotomaki.toml:2:4: エラー: TOML の書き方に誤りがあります [layout/config-syntax]\n",
    );
}

#[test]
fn unknown_edition_shows_the_usable_names() {
    let (_temp, root) = novel();
    assert_cannot_run(
        &root,
        &["--edition", "新\n書"],
        r"名前が「新\n書」の出力の設定はありません。使える名前は「文庫」「四六」です",
    );
}

#[test]
fn target_that_cannot_be_listed_is_a_reason() {
    let (_temp, root) = novel();
    assert_cannot_run(&root, &["ない章"], "対象「ない章」がありません");
    assert_cannot_run(
        &root,
        &["_下書き"],
        "対象「_下書き」は本文に含まれません。\
         名前が「_」で始まるファイルとフォルダは、中身ごと本文から除きます",
    );
}

#[cfg(target_os = "linux")]
#[test]
fn failure_to_write_is_reported() {
    let (_temp, root) = novel();
    let full = || {
        std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap()
    };
    for format in ["text", "json"] {
        let output = command(&root, &["--format", format])
            .stdout(full())
            .output()
            .unwrap();
        assert_output(
            output,
            2,
            "",
            "エラー: 結果を書き出せませんでした（No space left on device (os error 28)）\n",
        );
    }
    let output = command(&root, &[]).stderr(full()).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn closed_reader_does_not_change_the_exit_code() {
    let (_temp, root) = novel();
    for (edition, code, reports) in [
        ("文庫", 0, format!("{UNEVEN_DIGITS}{UNKNOWN_KEY}")),
        (
            "四六",
            1,
            format!("{UNEVEN_DIGITS}{UNKNOWN_KEY}{MISSING_RULES}"),
        ),
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = command(&root, &["--edition", edition])
            .stdout(Stdio::from(writer))
            .output()
            .unwrap();
        assert_output(output, code, "", &reports);
    }
}

const EDITIONS: &str = "[[edition]]\nname = \"文庫\"\nrules = \"判型/文庫.rules\"\n\
                        [[edition]]\nname = \"四六\"\nrules = \"四六.rules\"\n";

/// 取り込みと継承を止める指定があり、`四六` だけに誤りのあるプロジェクト。
fn with_includes() -> (TempDir, PathBuf) {
    project(&[
        ("kotomaki.toml", EDITIONS),
        (
            "_kotomaki.rules",
            "@include \"人物.rules\"\n@include \"地名.rules\"\n",
        ),
        ("人物.rules", "@include \"../共通/用語.rules\"\n"),
        ("地名.rules", "@include \"../共通/用語.rules\"\n"),
        ("../共通/用語.rules", ""),
        ("010.md", ""),
        ("020_章/_kotomaki.rules", "@include \"../地名.rules\"\n"),
        ("020_章/010.md", ""),
        (
            "030_外伝/_kotomaki.rules",
            "@no-inherit\n@include \"外伝.rules\"\n",
        ),
        ("030_外伝/_kotomaki.css", ""),
        ("030_外伝/外伝.rules", ""),
        ("030_外伝/010.md", ""),
        ("_kotomaki.css", ""),
        ("判型/文庫.rules", "@include \"紙面.rules\"\n"),
        ("判型/紙面.rules", "@include \"../地名.rules\"\n"),
        ("四六.rules", "@include \"ない.rules\"\n"),
    ])
}

#[test]
fn included_files_follow_the_including_file_and_stopped_files_are_gone() {
    let (_temp, root) = with_includes();
    assert_list(
        &root,
        &[],
        0,
        "\
010.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  注釈  ../共通/用語.rules（人物.rules から取り込み）
  注釈  地名.rules（_kotomaki.rules から取り込み）
  CSS   _kotomaki.css
020_章/010.md
  注釈  _kotomaki.rules
  注釈  人物.rules（_kotomaki.rules から取り込み）
  注釈  ../共通/用語.rules（人物.rules から取り込み）
  注釈  地名.rules（_kotomaki.rules から取り込み）
  注釈  020_章/_kotomaki.rules
  注釈  地名.rules（020_章/_kotomaki.rules から取り込み）
  注釈  ../共通/用語.rules（地名.rules から取り込み）
  CSS   _kotomaki.css
030_外伝/010.md
  注釈  030_外伝/_kotomaki.rules
  注釈  030_外伝/外伝.rules（030_外伝/_kotomaki.rules から取り込み）
  CSS   _kotomaki.css
  CSS   030_外伝/_kotomaki.css
",
        "",
    );
}

#[test]
fn files_included_by_the_edition_layer_are_marked_with_both() {
    let (_temp, root) = with_includes();
    assert_list(
        &root,
        &["030_外伝", "--edition", "文庫"],
        0,
        "\
030_外伝/010.md
  注釈  030_外伝/_kotomaki.rules
  注釈  030_外伝/外伝.rules（030_外伝/_kotomaki.rules から取り込み）
  注釈  判型/文庫.rules（出力の設定）
  注釈  判型/紙面.rules（出力の設定、判型/文庫.rules から取り込み）
  注釈  地名.rules（出力の設定、判型/紙面.rules から取り込み）
  注釈  ../共通/用語.rules（出力の設定、地名.rules から取り込み）
  CSS   _kotomaki.css
  CSS   030_外伝/_kotomaki.css
",
        "",
    );
}

#[test]
fn json_names_the_directly_including_file() {
    let (_temp, root) = with_includes();
    assert_list(
        &root,
        &["030_外伝", "--edition", "文庫", "--format", "json"],
        0,
        r#"{
  "version": 1,
  "files": [
    {
      "path": "030_外伝/010.md",
      "rules": [
        {
          "path": "030_外伝/_kotomaki.rules",
          "origin": "folder"
        },
        {
          "path": "030_外伝/外伝.rules",
          "origin": "folder",
          "included_from": "030_外伝/_kotomaki.rules"
        },
        {
          "path": "判型/文庫.rules",
          "origin": "edition"
        },
        {
          "path": "判型/紙面.rules",
          "origin": "edition",
          "included_from": "判型/文庫.rules"
        },
        {
          "path": "地名.rules",
          "origin": "edition",
          "included_from": "判型/紙面.rules"
        },
        {
          "path": "../共通/用語.rules",
          "origin": "edition",
          "included_from": "地名.rules"
        }
      ],
      "css": [
        {
          "path": "_kotomaki.css",
          "origin": "folder"
        },
        {
          "path": "030_外伝/_kotomaki.css",
          "origin": "folder"
        }
      ]
    }
  ],
  "reports": []
}
"#,
        "",
    );
}

#[test]
fn only_the_selected_edition_is_read_and_its_reports_survive_a_narrow_target() {
    let (_temp, root) = with_includes();
    let layers = "\
030_外伝/010.md
  注釈  030_外伝/_kotomaki.rules
  注釈  030_外伝/外伝.rules（030_外伝/_kotomaki.rules から取り込み）
";
    let css = "  CSS   _kotomaki.css\n  CSS   030_外伝/_kotomaki.css\n";
    let target = "030_外伝/010.md";
    assert_list(&root, &[target], 0, &format!("{layers}{css}"), "");
    let output = command(&root, &["--edition", "文庫"]).output().unwrap();
    assert_eq!(
        (found(&output.stderr), output.status.code()),
        (vec![], Some(0))
    );
    assert_list(
        &root,
        &[target, "--edition", "四六"],
        1,
        &format!("{layers}  注釈  四六.rules（出力の設定）\n{css}"),
        "四六.rules:1:1: エラー: 取り込むファイル「ない.rules」がありません。\
         取り込む側のファイルのフォルダからの相対パスと、大文字と小文字の違いを確かめてください \
         [rules/include-missing]\n",
    );
}

/// 標準エラー出力の報告ごとの、`パス:行:列` と種別。
fn found(stderr: &[u8]) -> Vec<String> {
    let stderr = std::str::from_utf8(stderr).unwrap();
    let reports = stderr.lines().filter(|line| !line.starts_with("  "));
    reports
        .map(|line| {
            let place = line.split(": ").next().unwrap();
            let code = line.rsplit(' ').next().unwrap();
            format!("{place} {code}")
        })
        .collect()
}

#[test]
fn errors_that_change_the_list_are_reported_and_readable_files_are_listed() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", ""),
        (
            "_kotomaki.rules",
            "台詞\n甲 : 乙 :\n@no-inherit\n@no-inherit\n@知らない\n@include \"/絶対.rules\"\n\
             @include \"ない.rules\"\n@include \"壊れ.rules\"\n@include \"人物.rules\"\n",
        ),
        ("人物.rules", "@no-inherit\n@include \"_kotomaki.rules\"\n"),
        ("壊れ.rules", ""),
    ]);
    std::fs::write(root.join("壊れ.rules"), b"\xFF").unwrap();
    for target in [".", "010.md"] {
        let output = command(&root, &[target]).output().unwrap();
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            "010.md\n  注釈  _kotomaki.rules\n  注釈  人物.rules（_kotomaki.rules から取り込み）\n"
        );
        assert_eq!(
            found(&output.stderr),
            [
                "_kotomaki.rules:5:1 [rules/directive-syntax]",
                "_kotomaki.rules:6:1 [rules/include-path]",
                "_kotomaki.rules:7:1 [rules/include-missing]",
                "人物.rules:2:1 [rules/include-cycle]",
                "壊れ.rules:1:1 [rules/invalid-utf8]",
            ]
        );
        assert_eq!(output.status.code(), Some(1));
    }
}

#[test]
fn errors_in_definitions_and_warnings_of_directives_are_not_reported() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", ""),
        (
            "_kotomaki.rules",
            "台詞\n甲 : 乙 :\n@no-inherit\n@no-inherit\n@include \"人物.rules\"\n",
        ),
        ("人物.rules", "@no-inherit\n戊 : 戊 :\n"),
    ]);
    assert_list(
        &root,
        &[],
        0,
        "010.md\n  注釈  _kotomaki.rules\n  注釈  人物.rules（_kotomaki.rules から取り込み）\n",
        "",
    );
}

#[test]
fn narrow_target_drops_the_reports_of_files_that_do_not_apply() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", ""),
        ("020_章/010.md", ""),
        ("020_章/_kotomaki.rules", "@include \"章.rules\"\n"),
        ("020_章/章.rules", "@知らない\n"),
    ]);
    assert_list(&root, &["010.md"], 0, "010.md\n", "");
    let output = command(&root, &[]).output().unwrap();
    assert_eq!(
        found(&output.stderr),
        ["020_章/章.rules:1:1 [rules/directive-syntax]"]
    );
    assert_eq!(output.status.code(), Some(1));
}
