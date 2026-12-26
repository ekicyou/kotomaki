//! 検査のコマンドを通した、本文の検査のテスト。

mod common;

use std::process::Command;

use common::project;

#[test]
fn dangling_reference_is_reported_in_the_format_of_other_checks() {
    let (_temp, root) = project(&[
        ("kotomaki.toml", "title = 1\n"),
        ("010_序章.md", "# 序章\n\n次は[](#第一章)で。\n"),
    ]);
    let output = Command::new(env!("CARGO_BIN_EXE_kotomaki"))
        .current_dir(&root)
        .arg("check")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "010_序章.md:3:3: エラー: 参照が指す固定ID「第一章」が、文書の中にありません [body/unresolved-reference]\n\
         kotomaki.toml:1:1: 警告: 「title」は、知らない項目です [layout/config-unknown-key]\n\
         エラー 1 件、警告 1 件\n"
    );
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(output.status.code(), Some(1));
}
