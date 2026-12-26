//! ゴールデンテストのすべての入力で、位置の対応・改行の違い・決定性の性質を確かめる。

#[path = "body/properties.rs"]
mod properties;
#[path = "body/support.rs"]
mod support;

use kotomaki_core::model::ParsedFile;
use support::{Case, cases, dump, golden_folder};

#[test]
fn golden_inputs_keep_positions_and_nested_ranges() {
    let failures: Vec<_> = cases(&golden_folder())
        .iter()
        .filter_map(|case| {
            let problem = properties::check(case.read()).err()?;
            Some(format!("{}: {problem}\n{}", case.snapshot, shown(case)))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn golden_inputs_have_the_same_text_with_crlf() {
    for mut case in cases(&golden_folder()) {
        case.bytes = with_line_ends(&case.bytes, b"\n");
        let expected = texts(&case.read());
        case.bytes = with_line_ends(&case.bytes, b"\r\n");
        let found = texts(&case.read());
        assert_eq!(found, expected, "{}: {}", case.snapshot, shown(&case));
    }
}

#[test]
fn golden_inputs_give_the_same_result_twice() {
    for case in cases(&golden_folder()) {
        let (first, second) = (dump(&case.read()), dump(&case.read()));
        assert_eq!(first, second, "{}: {}", case.snapshot, shown(&case));
    }
}

fn shown(case: &Case) -> String {
    format!("入力：{:?}", String::from_utf8_lossy(&case.bytes))
}

/// ブロックごとの種類の名前と論理テキスト。
fn texts(file: &ParsedFile) -> Vec<(&'static str, Option<String>)> {
    file.blocks()
        .iter()
        .map(|block| {
            let text = block.text.as_ref().map(|text| text.as_str().to_owned());
            (block.kind.name(), text)
        })
        .collect()
}

/// CRLF・LF・CR を、どれも1つの newline に置き換える。
fn with_line_ends(bytes: &[u8], newline: &[u8]) -> Vec<u8> {
    let mut replaced = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let [first, after @ ..] = rest {
        rest = match (first, after) {
            (b'\r', [b'\n', after @ ..]) => after,
            _ => after,
        };
        if matches!(first, b'\r' | b'\n') {
            replaced.extend_from_slice(newline);
        } else {
            replaced.push(*first);
        }
    }
    replaced
}
