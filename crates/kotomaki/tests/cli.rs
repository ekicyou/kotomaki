//! 引数、ヘルプ、版の表示と、誤りの出し先・文・終了コードのテスト。

use std::ffi::OsStr;
use std::process::Command;

const HOW_TO_USE: &str =
    "使い方を見るには、kotomaki --help か kotomaki <サブコマンド> --help を実行してください。";

struct Outcome {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn kotomaki<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>) -> Outcome {
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .args(args)
        .output()
        .unwrap();
    Outcome {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

#[track_caller]
fn assert_stdout<const N: usize>(args: [&str; N], expected: &str) {
    let outcome = kotomaki(args);
    assert_eq!(outcome.stdout, expected);
    assert_eq!(outcome.stderr, "");
    assert_eq!(outcome.code, Some(0));
}

#[track_caller]
fn assert_rejected<S: AsRef<OsStr>>(args: impl IntoIterator<Item = S>, reason: &str) {
    let outcome = kotomaki(args);
    assert_eq!(outcome.stderr, format!("エラー: {reason}\n{HOW_TO_USE}\n"));
    assert_eq!(outcome.stdout, "");
    assert_eq!(outcome.code, Some(2));
}

const HELP: &str = "\
言巻：テキストに注釈とスタイルを合成して組む日本語組版システム

使い方: kotomaki list [対象] [--edition <名前>] [--format <形式>]
        kotomaki check [対象] [--format <形式>]
        kotomaki import <元のファイル> <出力先> [--format <形式>]

サブコマンド:
  list    本文の並びと、効く注釈と CSS を表示する
  check   問題を報告する
  import  青空文庫のテキストを、言巻の作品として取り込む

オプション:
  -h, --help     ヘルプを表示する
  -V, --version  版を表示する
";

const LIST_HELP: &str = "\
本文の並びと、効く注釈と CSS を表示する

使い方: kotomaki list [対象] [--edition <名前>] [--format <形式>]

引数:
  [対象]
          対象のフォルダか本文のファイル。省略すると、現在のフォルダを対象にする

オプション:
      --edition <名前>
          出力の設定の名前。指定すると、その設定の注釈と CSS を加えて表示する
      --format <形式>
          出力の形式。text（人が読む形式）か json（機械で読む形式）。省略すると text
  -h, --help
          ヘルプを表示する
";

const CHECK_HELP: &str = "\
問題を報告する

使い方: kotomaki check [対象] [--format <形式>]

引数:
  [対象]
          対象のフォルダか本文のファイル。省略すると、現在のフォルダを対象にする

オプション:
      --format <形式>
          出力の形式。text（人が読む形式）か json（機械で読む形式）。省略すると text
  -h, --help
          ヘルプを表示する
";

const IMPORT_HELP: &str = "\
青空文庫のテキストを、言巻の作品として取り込む

使い方: kotomaki import <元のファイル> <出力先> [--format <形式>]

引数:
  <元のファイル>
          青空文庫のテキストのファイル。ルビと注記の付いた .txt を指定する
  <出力先>
          作品を書き出すフォルダ。空のフォルダか、まだないフォルダを指定する

オプション:
      --format <形式>
          出力の形式。text（人が読む形式）か json（機械で読む形式）。省略すると text
  -h, --help
          ヘルプを表示する
";

#[test]
fn help_lists_subcommands_with_their_arguments() {
    assert_stdout(["--help"], HELP);
    assert_stdout(["-h"], HELP);
}

#[test]
fn subcommand_help_describes_its_arguments() {
    assert_stdout(["list", "--help"], LIST_HELP);
    assert_stdout(["list", "-h"], LIST_HELP);
    assert_stdout(["check", "--help"], CHECK_HELP);
    assert_stdout(["import", "--help"], IMPORT_HELP);
}

#[test]
fn version_is_printed() {
    let expected = concat!("kotomaki ", env!("CARGO_PKG_VERSION"), "\n");
    assert_stdout(["--version"], expected);
    assert_stdout(["-V"], expected);
}

#[test]
fn no_arguments_prints_help_to_stderr() {
    let outcome = kotomaki::<&str>([]);
    assert_eq!(outcome.stderr, HELP);
    assert_eq!(outcome.stdout, "");
    assert_eq!(outcome.code, Some(2));
}

#[test]
fn unknown_subcommand_is_rejected() {
    assert_rejected(["lst"], "サブコマンド「lst」はありません");
    assert_rejected(["help"], "サブコマンド「help」はありません");
}

#[test]
fn unknown_option_is_rejected() {
    assert_rejected(["--formt"], "引数「--formt」は使えません");
    assert_rejected(["list", "--formt", "json"], "引数「--formt」は使えません");
    assert_rejected(["list", "-x"], "引数「-x」は使えません");
    assert_rejected(
        ["check", "--edition", "文庫"],
        "引数「--edition」は使えません",
    );
}

#[test]
fn extra_argument_is_rejected() {
    assert_rejected(["list", "甲", "乙"], "引数「乙」は余分です");
    assert_rejected(["import", "甲", "乙", "丙"], "引数「丙」は余分です");
}

#[test]
fn repeated_option_is_rejected() {
    assert_rejected(
        ["list", "--edition", "甲", "--edition", "乙"],
        "--edition は1回だけ指定できます",
    );
    assert_rejected(
        ["check", "--format", "json", "--format", "json"],
        "--format は1回だけ指定できます",
    );
}

#[test]
fn missing_value_and_wrong_value_have_different_reasons() {
    let edition = "--edition の値がありません。出力の設定の名前を指定してください";
    assert_rejected(["list", "--edition"], edition);
    assert_rejected(["list", "--edition", "--format", "json"], edition);
    assert_rejected(
        ["list", "--format"],
        "--format の値がありません。text か json を指定してください",
    );
    assert_rejected(
        ["check", "--format", "xml"],
        "--format の値「xml」は使えません。text か json を指定してください",
    );
}

#[test]
fn control_characters_in_a_value_are_escaped() {
    assert_rejected(
        ["list", "--format", "x\ny\u{1b}"],
        r"--format の値「x\ny\u{1b}」は使えません。text か json を指定してください",
    );
}

#[test]
fn empty_target_is_rejected() {
    assert_rejected(["list", ""], "対象のパスが空です");
}

#[test]
fn import_needs_two_paths_that_are_not_empty() {
    let how = "元のファイルと、出力先のフォルダを指定してください";
    assert_rejected(
        ["import"],
        &format!("<元のファイル> と <出力先> の指定がありません。{how}"),
    );
    assert_rejected(
        ["import", "猫.txt", "--format", "json"],
        &format!("<出力先> の指定がありません。{how}"),
    );
    assert_rejected(["import", "", "猫"], "元のファイルのパスが空です");
    assert_rejected(["import", "猫.txt", ""], "出力先のパスが空です");
}

#[test]
fn value_for_a_flag_is_rejected() {
    assert_rejected(["list", "--help=x"], "--help に値は指定できません");
}

#[cfg(unix)]
#[test]
fn values_that_are_not_unicode_are_rejected() {
    use std::os::unix::ffi::OsStrExt;

    let broken = OsStr::from_bytes(b"\xff");
    assert_rejected(
        [OsStr::new("list"), OsStr::new("--edition"), broken],
        "Unicode の文字として読めない値は指定できません",
    );
    assert_rejected(
        [OsStr::new("list"), OsStr::new("--format"), broken],
        "--format の値「\u{fffd}」は使えません。text か json を指定してください",
    );
}

#[cfg(target_os = "linux")]
#[test]
fn failure_to_write_help_is_reported() {
    let full = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .arg("--help")
        .stdout(full)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "エラー: 結果を書き出せませんでした（No space left on device (os error 28)）\n"
    );
    assert_eq!(output.status.code(), Some(2));
}
