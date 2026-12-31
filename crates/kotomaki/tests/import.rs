//! 取り込みのコマンドの出力、終了コード、書き出すもののテスト。

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

/// ルビ、傍点、字下げ、見出し、外字、変換しない注記、底本との違いを含む作品の Shift_JIS。
const SHIFT_JIS: &[u8] = b"\
\x94L\x82\xCC\x98b\r\n\
\x8ER\x93c\x91\xBE\x98Y\r\n\
\r\n\
\x81m\x81\x94\x82R\x8E\x9A\x89\xBA\x82\xB0\x81n\x88\xEA\x81m\x81\x94\x81u\x88\xEA\x81v\x82\xCD\x91\xE5\x8C\xA9\x8Fo\x82\xB5\x81n\r\n\
\x8C\xE1\x94y\x81s\x82\xED\x82\xAA\x82\xCD\x82\xA2\x81t\x82\xCD\x94L\x81m\x81\x94\x81u\x94L\x81v\x82\xC9\x96T\x93_\x81n\x82\xC5\x82\xA0\x82\xE9\x81B\r\n\
\x81\xA6\x81m\x81\x94\x81u\x82\xC4\x82\xD6\x82\xF1\x81{\x97\xF2\x81v\x81A\x91\xE63\x90\x85\x8F\x801-84-77\x81n\x82\xE9\x81m\x81\x94\x8A\x84\x82\xE8\x92\x8D\x81n\x8Db\x81m\x81\x94\x8A\x84\x82\xE8\x92\x8D\x8FI\x82\xED\x82\xE8\x81n\r\n\
\x90p\x81m\x81\x94\x81u\x90p\x81v\x82\xCD\x92\xEA\x96{\x82\xC5\x82\xCD\x81u\x94C\x81v\x81n\r\n\
\x92\xEA\x96{\x81F\x81u\x8Db\x81v\r\n\
\x93\xFC\x97\xCD\x81F\x89\xB3\r\n";

/// [`SHIFT_JIS`] と同じ作品の UTF-8。
const UTF_8: &str = "猫の話\r\n\
山田太郎\r\n\
\r\n\
［＃３字下げ］一［＃「一」は大見出し］\r\n\
吾輩《わがはい》は猫［＃「猫」に傍点］である。\r\n\
※［＃「てへん＋劣」、第3水準1-84-77］る［＃割り注］甲［＃割り注終わり］\r\n\
壬［＃「壬」は底本では「任」］\r\n\
底本：「甲」\r\n\
入力：乙\r\n";

const BODY: &str = r#"---
title: "猫の話"
author: "山田太郎"
aozora_colophon: |2
  底本：「甲」
  入力：乙
---
# 一
吾輩は猫である。
挘る甲
壬
"#;

const RULES: &str = r#"aozora.indent.0001.at : <"" "一" ""> :
aozora.indent.0001 : body.block has=aozora.indent.0001.at : class="aozora-indent-3"
aozora.ruby.0002 : <"" "吾輩" ""> : ruby="わがはい"
aozora.kenten.0003 : <"" "猫" ""> : kenten
aozora.note.0004 : <"" "る" "甲"> : aozora_note="［＃割り注］"
aozora.note.0005 : <"" "甲" ""> : aozora_note="［＃割り注終わり］"
aozora.remark.0006 : <"" "壬" ""> : aozora_remark="［＃「壬」は底本では「任」］"
"#;

const TEXT: &str = "\
猫.txt:6:25: 警告: 注記［＃割り注］は変換できません。割り注に当たる注釈がありません。元の書き方は、情報 aozora_note として残しました [import/unsupported-note]
猫.txt:6:32: 警告: 注記［＃割り注終わり］は変換できません。割り注に当たる注釈がありません。元の書き方は、情報 aozora_note として残しました [import/unsupported-note]
変換 5 件、情報として残した注記 3 件、報告だけの注記 0 件
エラー 0 件、警告 2 件
";

/// `offset` は、Shift_JIS の元のファイルのバイト数。
const JSON: &str = r#"{
  "version": 1,
  "counts": {
    "converted": 5,
    "kept_as_info": 3,
    "reported_only": 0
  },
  "reports": [
    {
      "code": "import/unsupported-note",
      "severity": "warning",
      "message": "注記［＃割り注］は変換できません。割り注に当たる注釈がありません。元の書き方は、情報 aozora_note として残しました",
      "path": "猫.txt",
      "range": {
        "start": {
          "offset": 148,
          "line": 6,
          "column": 25
        },
        "end": {
          "offset": 160,
          "line": 6,
          "column": 31
        }
      },
      "data": {
        "note": "［＃割り注］"
      }
    },
    {
      "code": "import/unsupported-note",
      "severity": "warning",
      "message": "注記［＃割り注終わり］は変換できません。割り注に当たる注釈がありません。元の書き方は、情報 aozora_note として残しました",
      "path": "猫.txt",
      "range": {
        "start": {
          "offset": 162,
          "line": 6,
          "column": 32
        },
        "end": {
          "offset": 180,
          "line": 6,
          "column": 41
        }
      },
      "data": {
        "note": "［＃割り注終わり］"
      }
    }
  ]
}
"#;

/// 一時フォルダに、元のファイル `元/猫.txt` を置く。
fn source(bytes: &[u8]) -> TempDir {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("元")).unwrap();
    fs::write(temp.path().join("元/猫.txt"), bytes).unwrap();
    temp
}

fn kotomaki(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kotomaki"));
    command.current_dir(folder).args(args);
    command
}

fn import(folder: &Path, rest: &[&str]) -> Output {
    let args = [&["import", "元/猫.txt", "作品"], rest].concat();
    kotomaki(folder, &args).output().unwrap()
}

#[track_caller]
fn assert_output(output: Output, code: i32, stdout: &str) {
    assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(output.status.code(), Some(code));
}

#[track_caller]
fn assert_cannot_run(output: Output, reason: &str) {
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "");
    assert!(stderr.contains(reason), "{stderr}");
    assert_eq!(output.status.code(), Some(2), "{stderr}");
}

/// フォルダの直下の、名前と中身。
fn contents(folder: &Path) -> BTreeMap<String, String> {
    fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read_to_string(entry.path()).unwrap())
        })
        .collect()
}

fn work() -> BTreeMap<String, String> {
    [
        ("010_本文.md", BODY),
        ("_kotomaki.rules", RULES),
        ("kotomaki.toml", "[body]\nreading = \"novel\"\n"),
    ]
    .map(|(name, content)| (name.to_owned(), content.to_owned()))
    .into()
}

#[test]
fn both_encodings_become_the_three_files_with_lf_and_no_css() {
    for bytes in [SHIFT_JIS, UTF_8.as_bytes()] {
        let temp = source(bytes);
        let output = import(temp.path(), &[]);
        assert_output(output, 0, TEXT);
        assert_eq!(contents(&temp.path().join("作品")), work());
    }
}

#[test]
fn json_output_counts_and_places_in_bytes_of_the_source() {
    let temp = source(SHIFT_JIS);
    assert_output(import(temp.path(), &["--format", "json"]), 0, JSON);
}

#[test]
fn an_imported_work_passes_list_and_check() {
    let temp = source(SHIFT_JIS);
    assert_eq!(import(temp.path(), &[]).status.code(), Some(0));
    for (args, stdout) in [
        (&["list"][..], "010_本文.md\n  注釈  _kotomaki.rules\n"),
        (&["check"], "エラー 0 件、警告 0 件\n"),
        (
            &["check", "--format", "json"],
            "{\n  \"version\": 1,\n  \"reports\": []\n}\n",
        ),
    ] {
        let output = kotomaki(&temp.path().join("作品"), args).output().unwrap();
        assert_output(output, 0, stdout);
    }
}

#[test]
fn only_a_missing_or_empty_folder_is_written() {
    let temp = source(SHIFT_JIS);
    let folder = temp.path().join("作品");

    fs::create_dir(&folder).unwrap();
    assert_output(import(temp.path(), &[]), 0, TEXT);
    assert_eq!(contents(&folder), work());

    // 取り込んだ直後の出力先は、ファイルがあるフォルダである。
    assert_cannot_run(
        import(temp.path(), &[]),
        "すでにファイルかフォルダがあります",
    );
    assert_eq!(contents(&folder), work());

    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "覚え書き").unwrap();
    assert_cannot_run(import(temp.path(), &[]), "はフォルダではありません");
    assert_eq!(fs::read_to_string(&folder).unwrap(), "覚え書き");
}

#[test]
fn a_missing_source_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    assert_cannot_run(
        import(temp.path(), &[]),
        "元のファイル「元/猫.txt」がありません",
    );
    assert!(!temp.path().join("作品").exists());
}

#[test]
fn unreadable_bytes_are_an_error_and_write_nothing() {
    let temp = source(b"\x94L\r\n\xF0\x40");
    let output = import(temp.path(), &[]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.starts_with("猫.txt:2:1: エラー: "), "{stdout}");
    let rest = " [import/undecodable]\n\
                変換 0 件、情報として残した注記 0 件、報告だけの注記 0 件\n\
                エラー 1 件、警告 0 件\n";
    assert!(stdout.ends_with(rest), "{stdout}");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(output.status.code(), Some(1));
    assert!(!temp.path().join("作品").exists());
}

#[test]
fn the_source_is_left_as_it_was_and_the_locale_changes_nothing() {
    let temp = source(SHIFT_JIS);
    let path = temp.path().join("元/猫.txt");
    // 同じ内容の書き直しも分かるように、更新日時を過去にする。
    let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(past).unwrap();
    drop(file);

    let [first, second] = ["C", "ja_JP.UTF-8"].map(|locale| {
        let folder = format!("作品-{locale}");
        let output = kotomaki(temp.path(), &["import", "元/猫.txt", &folder])
            .env("LANG", locale)
            .env("LC_ALL", locale)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0));
        let written = contents(&temp.path().join(folder));
        (output.stdout, output.stderr, written)
    });
    assert_eq!(first, second);
    assert_eq!(fs::read(&path).unwrap(), SHIFT_JIS);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), past);
}
