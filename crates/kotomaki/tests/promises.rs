//! `list` と `check` が守る約束のテスト。実行できないときの出し先と終了コード、
//! 原稿を変えないこと、JSON の形、相手が先に閉じたときの終了コード、結果が変わらないこと。

mod common;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use common::project;

const COMMANDS: [&str; 2] = ["list", "check"];
const FORMATS: [&str; 2] = ["text", "json"];

const EDITION: &str = "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n";
const BROKEN_EDITION: &str = "[[edition]]\nname = \"欠け\"\nrules = \"ない.rules\"\n";

fn command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kotomaki"));
    command.current_dir(folder).args(args);
    command
}

fn run(folder: &Path, args: &[&str]) -> Output {
    command(folder, args).output().unwrap()
}

#[track_caller]
fn assert_cannot_run(folder: &Path, args: &[OsString], reason: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .current_dir(folder)
        .args(args)
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "", "{args:?}");
    assert!(stderr.contains(reason), "{args:?}: {stderr}");
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// `list` と `check` の両方を、2つの形式で実行し、どれも実行できないことを確かめる。
#[track_caller]
fn assert_no_command_runs(folder: &Path, rest: &[&str], reason: &str) {
    for name in COMMANDS {
        for format in FORMATS {
            let args = [&[name], rest, &["--format", format]].concat();
            assert_cannot_run(folder, &os(&args), reason);
        }
    }
}

#[test]
fn argument_errors_write_only_the_reason() {
    let (_temp, root) = project(&[("kotomaki.toml", ""), ("010.md", "")]);

    for (rest, reason) in [
        (&["--unknown"][..], "エラー: 引数「--unknown」は使えません"),
        (&[".", "余分"], "エラー: 引数「余分」は余分です"),
        (&[""], "エラー: 対象のパスが空です"),
        (&["--help=x"], "エラー: --help に値は指定できません"),
    ] {
        assert_no_command_runs(&root, rest, reason);
    }
    for format in FORMATS {
        for (args, reason) in [
            (
                &["list", "--edition", "甲", "--edition", "乙"][..],
                "エラー: --edition は1回だけ指定できます",
            ),
            (&["list", "--edition"], "エラー: --edition の値がありません"),
            (
                &["check", "--edition", "甲"],
                "エラー: 引数「--edition」は使えません",
            ),
            (&["lst"], "エラー: サブコマンド「lst」はありません"),
        ] {
            let args = [args, &["--format", format]].concat();
            assert_cannot_run(&root, &os(&args), reason);
        }
    }
    for name in COMMANDS {
        for (rest, reason) in [
            (&["--format"][..], "エラー: --format の値がありません"),
            (
                &["--format", "xml"],
                "エラー: --format の値「xml」は使えません",
            ),
            (
                &["--format", "text", "--format", "json"],
                "エラー: --format は1回だけ指定できます",
            ),
        ] {
            assert_cannot_run(&root, &os(&[&[name], rest].concat()), reason);
        }
    }
    assert_cannot_run(&root, &[], "使い方: kotomaki list");
}

#[test]
fn targets_that_cannot_be_opened_write_only_the_reason() {
    let (temp, _root) = project(&[
        ("kotomaki.toml", ""),
        ("010_章/010.md", ""),
        ("_下書き/010.md", ""),
        (".控え/010.md", ""),
        ("_kotomaki.rules", ""),
        ("覚え書き.txt", ""),
        ("../根のない場所/010.md", ""),
    ]);

    for (target, reason) in [
        ("作品/ない章", "がありません"),
        ("根のない場所", "のプロジェクトが見つかりません"),
        ("根のない場所/010.md", "のプロジェクトが見つかりません"),
        ("作品/_下書き", "名前が「_」で始まる"),
        ("作品/_下書き/010.md", "名前が「_」で始まる"),
        ("作品/_kotomaki.rules", "名前が「_」で始まる"),
        ("作品/.控え", "名前が「.」で始まる"),
        ("作品/.控え/010.md", "名前が「.」で始まる"),
        ("作品/覚え書き.txt", "拡張子が .md のファイルだけです"),
        ("作品/kotomaki.toml", "拡張子が .md のファイルだけです"),
    ] {
        assert_no_command_runs(temp.path(), &[target], reason);
    }
}

#[cfg(unix)]
#[test]
fn links_write_only_the_reason() {
    use std::os::unix::fs::symlink;

    let (temp, root) = project(&[
        ("kotomaki.toml", ""),
        ("010_章/010.md", ""),
        ("../設定/kotomaki.toml", ""),
        ("../別の作品/010.md", ""),
    ]);
    symlink(root.join("010_章"), root.join("リンク")).unwrap();
    symlink(
        temp.path().join("設定/kotomaki.toml"),
        temp.path().join("別の作品/kotomaki.toml"),
    )
    .unwrap();
    symlink("輪", root.join("輪")).unwrap();

    for (target, reason) in [
        ("作品/リンク", "を通っています"),
        ("作品/リンク/010.md", "を通っています"),
        ("別の作品", "がリンクになっています"),
        ("作品/輪", "を読めません"),
    ] {
        assert_no_command_runs(temp.path(), &[target], reason);
    }
}

// Unicode でない名前のファイルは、macOS では作れない。
#[cfg(target_os = "linux")]
#[test]
fn target_whose_name_is_not_unicode_writes_only_the_reason() {
    use std::os::unix::ffi::OsStringExt;

    let (_temp, root) = project(&[("kotomaki.toml", "")]);
    let name = OsString::from_vec(b"\xff.md".to_vec());
    fs::write(root.join(&name), "").unwrap();

    for command in COMMANDS {
        for format in FORMATS {
            let mut args = os(&[command, "--format", format]);
            args.push(name.clone());
            assert_cannot_run(&root, &args, "Unicode の文字として読めないものがあります");
        }
    }
}

#[test]
fn unusable_edition_writes_only_the_reason() {
    let (_temp, with) = project(&[("kotomaki.toml", EDITION), ("010.md", "")]);
    let (_temp2, without) = project(&[("kotomaki.toml", ""), ("010.md", "")]);

    for (root, reason) in [
        (&with, "使える名前は「文庫」です"),
        (&without, "kotomaki.toml に出力の設定がありません"),
    ] {
        for format in FORMATS {
            let args = os(&["list", "--edition", "ない", "--format", format]);
            assert_cannot_run(root, &args, reason);
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn failure_to_write_ends_with_code_2() {
    let (_temp, root) = project(&[("kotomaki.toml", ""), ("010.md", "")]);

    for name in COMMANDS {
        for format in FORMATS {
            let full = OpenOptions::new().write(true).open("/dev/full").unwrap();
            let output = command(&root, &[name, "--format", format])
                .stdout(full)
                .output()
                .unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                stderr.starts_with("エラー: 結果を書き出せませんでした"),
                "{name} {format}: {stderr}"
            );
            assert_eq!(output.status.code(), Some(2), "{name} {format}");
        }
    }
}

/// 警告とエラーが混ざる原稿。
fn troubled() -> (tempfile::TempDir, PathBuf) {
    let config = format!("title = \"旅\"\n{BROKEN_EDITION}");
    project(&[
        ("kotomaki.toml", &config),
        ("_kotomaki.rules", ""),
        ("_下書き/010.md", ""),
        ("2_章/010.md", ""),
        ("010_章/_kotomaki.css", ""),
        ("010_章/010.md", "本文\r\n"),
        ("外伝/kotomaki.toml", ""),
    ])
}

/// 設定に誤りがある原稿。
fn misconfigured() -> (tempfile::TempDir, PathBuf) {
    project(&[
        ("kotomaki.toml", "[body]\nreading = \"詩\"\n"),
        ("010.md", ""),
    ])
}

/// 取り込み、継承を止める指定、誤りのある注釈ファイルを置いた原稿。取り込み先は根の外にもある。
fn annotated() -> (tempfile::TempDir, PathBuf) {
    project(&[
        ("kotomaki.toml", EDITION),
        (
            "_kotomaki.rules",
            "台詞\n甲 : 乙 :\n丙 : 丁 :\n戊 : 己 :\n\
             @include \"人物.rules\"\n@include \"../共通/用語.rules\"\n",
        ),
        ("人物.rules", "@include \"_kotomaki.rules\"\n"),
        ("../共通/用語.rules", "庚 : 辛 :\n"),
        ("文庫.rules", "壬 : 癸 :\n"),
        ("010_章/010.md", ""),
        ("020_章/_kotomaki.rules", "@no-inherit\n子 : 丑 :\n"),
        ("020_章/010.md", ""),
    ])
}

/// 実行できる場合と、できない場合の引数。
const RUNS: [&[&str]; 7] = [
    &["list"],
    &["list", "--edition", "欠け"],
    &["list", "--edition", "文庫"],
    &["list", "010_章/010.md"],
    &["check"],
    &["check", "010_章"],
    &["check", "ない章"],
];

/// フォルダの中のすべての項目の、中身と更新日時。
type Snapshot = BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime)>;

fn snapshot(folder: &Path) -> Snapshot {
    let mut found = Snapshot::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(path) = waiting.pop() {
        let metadata = fs::metadata(&path).unwrap();
        let content = if metadata.is_dir() {
            waiting.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            None
        } else {
            Some(fs::read(&path).unwrap())
        };
        found.insert(path, (content, metadata.modified().unwrap()));
    }
    found
}

/// 同じ内容の書き直しも分かるように、更新日時を過去にする。
fn backdate(paths: impl IntoIterator<Item = PathBuf>) {
    let past = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    for path in paths {
        let mut options = OpenOptions::new();
        #[cfg(not(windows))]
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // フォルダを開くには、FILE_FLAG_BACKUP_SEMANTICS が要る。
            options.write(true).custom_flags(0x0200_0000);
        }
        options.open(path).unwrap().set_modified(past).unwrap();
    }
}

#[test]
fn commands_change_nothing_in_the_project() {
    for (temp, root) in [troubled(), misconfigured(), annotated()] {
        backdate(snapshot(temp.path()).into_keys());
        let before = snapshot(temp.path());
        for args in RUNS {
            for format in FORMATS {
                run(&root, &[args, &["--format", format]].concat());
                assert_eq!(snapshot(temp.path()), before, "{args:?} {format}");
            }
        }
    }
}

#[test]
fn two_runs_give_the_same_bytes() {
    for (_temp, root) in [troubled(), misconfigured(), annotated()] {
        for args in RUNS {
            for format in FORMATS {
                let args = [args, &["--format", format]].concat();
                let [first, second] = ["C", "ja_JP.UTF-8"].map(|locale| {
                    let output = command(&root, &args)
                        .env("LANG", locale)
                        .env("LC_ALL", locale)
                        .output()
                        .unwrap();
                    (output.status.code(), output.stdout, output.stderr)
                });
                assert_eq!(first, second, "{args:?}");
            }
        }
    }
    // 注釈の報告が出ていないと、上の比較は空振りになる。
    let (_temp, root) = annotated();
    for name in COMMANDS {
        for format in FORMATS {
            let output = run(&root, &[name, "--format", format]);
            let shown = [output.stdout, output.stderr].concat();
            let shown = String::from_utf8(shown).unwrap();
            assert!(shown.contains("rules/"), "{name} {format}: {shown}");
        }
    }
}

#[test]
fn json_output_is_one_value_without_a_bom() {
    let (_temp, troubled) = troubled();
    let (_temp2, misconfigured) = misconfigured();
    let (_temp3, empty) = project(&[("kotomaki.toml", "")]);

    for (root, args, code) in [
        (&troubled, &["list"][..], 0),
        (&troubled, &["list", "--edition", "欠け"], 1),
        (&troubled, &["check"], 1),
        (&misconfigured, &["list"], 1),
        (&misconfigured, &["check"], 1),
        (&empty, &["list"], 0),
        (&empty, &["check"], 0),
    ] {
        let output = run(root, &[args, &["--format", "json"]].concat());
        assert_eq!(output.status.code(), Some(code), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{args:?}");
        // BOM も、値の後の2つ目の値も、`from_slice` は受け付けない。
        let value: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|error| panic!("{args:?}: {error}"));
        assert_eq!(value["version"], 1, "{args:?}");
    }
}

/// パイプに入りきらない大きさの一覧と報告になる原稿。
fn huge(edition: &str) -> (tempfile::TempDir, PathBuf) {
    let unknown: String = (0..1500).map(|i| format!("key{i} = 1\n")).collect();
    let (temp, root) = project(&[
        ("kotomaki.toml", &format!("{unknown}{edition}")),
        ("_kotomaki.rules", ""),
        ("_kotomaki.css", ""),
        ("文庫.rules", ""),
    ]);
    for i in 0..1500 {
        fs::write(root.join(format!("{i:04}_本文.md")), "").unwrap();
    }
    (temp, root)
}

const PIPE_BUFFER: usize = 64 * 1024;

/// 出し先を1バイトだけ読んで閉じ、残りの結果を返す。
fn close_early(mut command: Command, pick_stderr: bool) -> Output {
    let mut child = command.spawn().unwrap();
    let mut reader: Box<dyn Read> = if pick_stderr {
        Box::new(child.stderr.take().unwrap())
    } else {
        Box::new(child.stdout.take().unwrap())
    };
    reader.read_exact(&mut [0]).unwrap();
    drop(reader);
    child.wait_with_output().unwrap()
}

#[test]
fn reader_that_closes_early_does_not_change_the_exit_code() {
    let (_temp, warnings) = huge(EDITION);
    let (_temp2, errors) = huge(BROKEN_EDITION);

    for (root, edition, code) in [(&warnings, "文庫", 0), (&errors, "欠け", 1)] {
        for args in [&["list", "--edition", edition][..], &["check"]] {
            for format in FORMATS {
                let args = [args, &["--format", format]].concat();
                let whole = run(root, &args);
                assert_eq!(whole.status.code(), Some(code), "{args:?}");
                assert!(whole.stdout.len() > PIPE_BUFFER, "{args:?}");

                let mut piped = command(root, &args);
                piped.stdout(Stdio::piped()).stderr(Stdio::piped());
                let closed = close_early(piped, false);
                assert_eq!(closed.status.code(), Some(code), "{args:?}");
                assert_eq!(closed.stderr, whole.stderr, "{args:?}");
            }
        }

        let args = ["list", "--edition", edition];
        assert!(run(root, &args).stderr.len() > PIPE_BUFFER);
        let mut piped = command(root, &args);
        piped.stdout(Stdio::null()).stderr(Stdio::piped());
        assert_eq!(close_early(piped, true).status.code(), Some(code));
    }
}
