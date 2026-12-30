//! 注釈ルールの仕様書の例を読み、正しい例に報告がなく、誤りの例が書いてある種別の報告になることを確かめる。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use kotomaki_core::model::INSTRUCTIONS;
use kotomaki_core::report::ProjectPath;
use kotomaki_rules::model::{BUILTIN_NAMES, Definition};
use kotomaki_rules::syntax::{LineKind, parse_file, parse_line};

const RULES: &str = "rules";
const RULES_ERROR: &str = "rules-error";
/// 注釈ファイルの例ではないコードブロックの、言語の名前。
const OTHER_LANGUAGES: [&str; 2] = ["ebnf", "text"];

/// 仕様書の中の、注釈ファイルの例。
struct Example {
    /// 中身の最初の行の、仕様書の中の番号。
    first_line: usize,
    /// 誤りの例か。
    error: bool,
    text: String,
}

fn document() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../doc/言巻_注釈ルール文法.md");
    fs::read_to_string(path).unwrap()
}

/// 注釈ファイルの例をすべて取り出す。知らない言語の名前は、例の読み落としになるので誤りにする。
fn examples(document: &str) -> Result<Vec<Example>, String> {
    let mut examples = Vec::new();
    let mut lines = document.lines().enumerate();
    while let Some((at, line)) = lines.next() {
        let number = at + 1;
        let line = line.trim_start_matches([' ', '>']);
        if line.starts_with("~~~") || line.starts_with("````") {
            return Err(format!(
                "{number} 行目: コードブロックは ``` で囲んでください"
            ));
        }
        let Some(language) = line.strip_prefix("```") else {
            continue;
        };
        let language = language.trim_end();
        let mut text = String::new();
        loop {
            let (_, line) = lines
                .next()
                .ok_or_else(|| format!("{number} 行目: コードブロックが閉じていません"))?;
            if line.trim() == "```" {
                break;
            }
            text.push_str(line);
            text.push('\n');
        }
        if language == RULES || language == RULES_ERROR {
            examples.push(Example {
                first_line: number + 1,
                error: language == RULES_ERROR,
                text,
            });
        } else if !OTHER_LANGUAGES.contains(&language) {
            return Err(format!(
                "{number} 行目: 知らない言語の名前「{language}」です。注釈ファイルの例は \
                 {RULES} か {RULES_ERROR} と書き、ほかの言語は OTHER_LANGUAGES に足してください"
            ));
        }
    }
    for (error, language) in [(false, RULES), (true, RULES_ERROR)] {
        if !examples.iter().any(|example| example.error == error) {
            return Err(format!("{language} のコードブロックがありません"));
        }
    }
    Ok(examples)
}

/// 例の中の、`rules/` で始まる種別の名前。
fn codes(comment: &str) -> BTreeSet<&str> {
    comment
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '-')
        .filter(|word| word.starts_with("rules/"))
        .collect()
}

/// すべての例を読み、正しい例の定義を返す。
fn check(document: &str) -> Result<Vec<Definition>, String> {
    let mut definitions = Vec::new();
    for example in examples(document)? {
        let file = parse_file(&ProjectPath::new("例.rules"), example.text.as_bytes());
        let mut expected = BTreeSet::new();
        let mut read = 0;
        for line in &file.lines {
            let written = &file.text[line.range.start.offset..line.range.end.offset];
            match &line.kind {
                LineKind::Blank => continue,
                LineKind::Comment => {
                    expected = codes(written);
                    continue;
                }
                LineKind::Definition(line) if !example.error => {
                    definitions.push(line.definition.clone());
                }
                _ => {}
            }
            read += 1;
            let reports = || {
                file.reports.iter().filter(|report| {
                    let start = report.range.expect("範囲のない報告").start;
                    start.line == line.number
                })
            };
            let found: BTreeSet<_> = reports().map(|report| report.code.as_str()).collect();
            let place = format!("{} 行目「{written}」", example.first_line + line.number - 1);
            if !example.error && !found.is_empty() {
                let messages: Vec<_> = reports().map(|report| &report.message).collect();
                return Err(format!(
                    "{place}: 正しい例に報告があります: {found:?} {messages:?}"
                ));
            }
            if example.error && found.is_empty() {
                return Err(format!("{place}: 誤りの例に報告がありません"));
            }
            if example.error && found != expected {
                return Err(format!(
                    "{place}: 前のコメントに書いた種別 {expected:?} と、報告 {found:?} が違います"
                ));
            }
        }
        if read == 0 {
            return Err(format!(
                "{} 行目: 定義も指定もない例です",
                example.first_line
            ));
        }
    }
    Ok(definitions)
}

#[test]
fn examples_in_the_document_read_as_written() {
    if let Err(message) = check(&document()) {
        panic!("{message}");
    }
}

#[test]
fn correct_examples_cover_every_condition_instruction_and_builtin_name() {
    let definitions = check(&document()).unwrap();
    let mut conditions = BTreeSet::new();
    let mut instructions = BTreeSet::new();
    let mut names = BTreeSet::new();
    // 構文木の列挙の名前（`NotIn(…)`）を、`-` を除いた小文字のキーと比べる。
    let variant = |debug: String| {
        let end = debug.find('(').unwrap_or(debug.len());
        debug[..end].to_ascii_lowercase()
    };
    for definition in &definitions {
        conditions.extend(
            definition
                .conditions
                .iter()
                .map(|c| variant(format!("{c:?}"))),
        );
        let written = definition.content.instructions();
        instructions.extend(written.map(|(i, _)| variant(format!("{i:?}"))));
        names.extend(
            definition
                .references()
                .iter()
                .map(|used| used.name.as_str().to_owned()),
        );
        names.insert(definition.name.as_str().to_owned());
    }

    let problems = parse_line("a : \"b\" 知らないキー=1 :").unwrap_err();
    let (_, listed) = problems[0].message.split_once("書けるキーは").unwrap();
    let keys: Vec<_> = listed.split('`').skip(1).step_by(2).collect();
    assert_eq!(keys.len(), 28);
    for key in keys {
        assert!(
            conditions.contains(&key.replace('-', "")),
            "{key}: 例がない"
        );
    }
    for name in INSTRUCTIONS {
        assert!(instructions.contains(name), "{name}: 例がない");
    }
    for &name in BUILTIN_NAMES {
        assert!(names.contains(name), "{name}: 例がない");
    }
}

#[test]
fn examples_that_would_be_missed_or_wrong_are_refused() {
    let good = "```rules\na : \"b\" :\n```\n";
    let bad = "```rules-error\n# rules/syntax\na : \"b\"\n```\n";
    assert_eq!(check(&format!("{good}{bad}")).unwrap().len(), 1);

    let both = |extra: &str| format!("{good}{bad}{extra}");
    for (document, message) in [
        (String::new(), "rules のコードブロックがありません"),
        (bad.to_owned(), "rules のコードブロックがありません"),
        (good.to_owned(), "rules-error のコードブロックがありません"),
        (
            both("```rule\na : \"b\" :\n```\n"),
            "8 行目: 知らない言語の名前「rule」",
        ),
        (
            both("```Rules\na : \"b\" :\n```\n"),
            "知らない言語の名前「Rules」",
        ),
        (
            both("```rules error\na\n```\n"),
            "知らない言語の名前「rules error」",
        ),
        (both("```\na : \"b\" :\n```\n"), "知らない言語の名前「」"),
        (
            both("- a\n  ```rule\n  a\n  ```\n"),
            "知らない言語の名前「rule」",
        ),
        (both("~~~rules\na\n~~~\n"), "``` で囲んでください"),
        (both("````rules\na\n````\n"), "``` で囲んでください"),
        (both("```rules\na : \"b\" :\n"), "閉じていません"),
        (both("```rules\n# a\n```\n"), "定義も指定もない例"),
        (
            both("```rules\na : \"b\" :\n\nb : \"c\"\n```\n"),
            "11 行目「b : \"c\"」: 正しい例に報告",
        ),
        (
            both("```rules-error\n# rules/syntax\na : \"b\"\nb : \"c\" :\n```\n"),
            "11 行目「b : \"c\" :」: 誤りの例に報告がありません",
        ),
        (
            both("```rules-error\n# rules/syntax\n@no-inherit\n```\n"),
            "誤りの例に報告がありません",
        ),
        (
            both("```rules-error\n# rules/syntax\n@no-inherit 1\n```\n"),
            "種別 {\"rules/syntax\"} と、報告 {\"rules/directive-syntax\"} が違います",
        ),
        (both("```rules-error\na : \"b\"\n```\n"), "種別 {} と"),
    ] {
        let found = check(&document).map(|_| ()).unwrap_err();
        assert!(found.contains(message), "{document}\n{found}");
    }
}
