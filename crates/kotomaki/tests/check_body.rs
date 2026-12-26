//! 検査のコマンドを通した、本文の検査のテスト。

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::project;

const NO_PROBLEMS: &str = "エラー 0 件、警告 0 件\n";

#[track_caller]
fn assert_check(folder: &Path, args: &[&str], code: i32, stdout: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .current_dir(folder)
        .arg("check")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(output.status.code(), Some(code));
}

/// フォルダの下のすべてのパスと中身。フォルダの中身は `None`。
fn snapshot(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut entries = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            entries.extend(snapshot(&path));
            entries.insert(path, None);
        } else {
            let bytes = fs::read(&path).unwrap();
            entries.insert(path, Some(bytes));
        }
    }
    entries
}

#[test]
fn dangling_reference_is_reported_in_the_format_of_other_checks() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", "title = 1\n"),
        ("010_序章.md", "# 序章\n\n次は[](#第一章)で。\n"),
    ]);
    assert_check(
        &root,
        &[],
        1,
        "010_序章.md:3:3: エラー: 参照が指す固定ID「第一章」が、文書の中にありません [body/unresolved-reference]\n\
         kotomaki.toml:1:1: 警告: 「title」は、知らない項目です [layout/config-unknown-key]\n\
         エラー 1 件、警告 1 件\n",
    );
}

#[test]
fn manuscript_using_the_notations_correctly_reports_nothing() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        (
            "010_序章.md",
            "# 序章 {#序章}\n\n\
             [岡本]{読み=おかもと}は旅に出た。[^旅]続きは[](#第一章)と[地図](#地図)で。\n\n\
             [^旅]: 春の旅。\n",
        ),
        (
            "020_第一章/010_出会い.md",
            "# 第一章 {#第一章}\n\n\
             [](020_第一章/010_出会い.md#第一章)の前に、[始まり](../010_序章.md#序章)があった。\n\n\
             ![地図](../図/地図.png){#地図}\n町の地図\n",
        ),
        ("図/地図.png", ""),
    ]);
    assert_check(&root, &[], 0, NO_PROBLEMS);
    assert_check(
        &root,
        &["--format", "json"],
        0,
        "{\n  \"version\": 1,\n  \"reports\": []\n}\n",
    );
}

#[test]
fn json_holds_the_whole_report_of_a_dangling_reference() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("020_第一章/010.md", "# 一章\n\n次は[](#ない)で。\n"),
    ]);
    assert_check(
        &root,
        &["--format", "json"],
        1,
        r#"{
  "version": 1,
  "reports": [
    {
      "code": "body/unresolved-reference",
      "severity": "error",
      "message": "参照が指す固定ID「ない」が、文書の中にありません",
      "path": "020_第一章/010.md",
      "range": {
        "start": {
          "offset": 16,
          "line": 3,
          "column": 3
        },
        "end": {
          "offset": 27,
          "line": 3,
          "column": 10
        }
      }
    }
  ]
}
"#,
    );
}

#[test]
fn reading_setting_of_the_project_decides_how_lines_are_read() {
    let manuscript = "一行目。\n二行目{#二行目}\n---\n\n[先](#二行目)へ。\n";
    let technical = "010.md:1:1: 警告: 「-」の下線で書いた見出しです。下線を消し、行の頭に「## 」を付けてください [body/setext-heading]\n\
                     エラー 0 件、警告 1 件\n";
    for (config, expected) in [
        ("", technical),
        ("[body]\nreading = \"technical\"\n", technical),
        ("[body]\nreading = \"novel\"\n", NO_PROBLEMS),
    ] {
        let (_temp, root) = project(&[("kotomaki.toml", config), ("010.md", manuscript)]);
        assert_check(&root, &[], 0, expected);
    }
}

#[test]
fn front_matter_does_not_change_the_reading_setting() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        (
            "010.md",
            "---\nreading: novel\nbody:\n  reading: novel\n---\n甲\n---\n",
        ),
    ]);
    assert_check(
        &root,
        &[],
        0,
        "010.md:6:1: 警告: 「-」の下線で書いた見出しです。下線を消し、行の頭に「## 」を付けてください [body/setext-heading]\n\
         エラー 0 件、警告 1 件\n",
    );
}

#[test]
fn narrowing_to_one_file_keeps_references_to_other_files_resolved() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", "[](#二章)\n"),
        ("020.md", "# 二章 {#二章}\n\n**強い**\n"),
    ]);
    assert_check(&root, &["010.md"], 0, NO_PROBLEMS);

    let (_temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", "[](#三章)\n"),
        ("020.md", "# 二章 {#二章}\n\n**強い**\n"),
    ]);
    assert_check(
        &root,
        &["010.md"],
        1,
        "010.md:1:1: エラー: 参照が指す固定ID「三章」が、文書の中にありません [body/unresolved-reference]\n\
         エラー 1 件、警告 0 件\n",
    );
}

#[test]
fn checking_leaves_every_file_as_it_was() {
    let (temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010.md", "\u{feff}# 序章\r\n\r\n[](#ない)  \r\n**甲**"),
        ("020.md", "![図](ない.png)\n"),
    ]);
    fs::write(root.join("030.md"), b"\x82\xa0\n").unwrap();
    let before = snapshot(temp.path());

    for args in [&[][..], &["--format", "json"], &["010.md"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
            .current_dir(&root)
            .arg("check")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert_eq!(snapshot(temp.path()), before, "{args:?}");
    }
}
