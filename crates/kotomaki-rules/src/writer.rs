//! 定義を1行に書き出し、既存の文字列に行を足すか差し替える。

use std::ops::Range;

use crate::codes::{INCLUDE_PATH, RuleCode, SYNTAX};
use crate::model::{Atom, Condition, Definition, Pattern};
use crate::render;
use crate::syntax::{LineKind, LineProblem, MAX_DEPTH, parse_line};

/// 書き出しの誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FormatError {
    /// 文法で表せない。理由が1つ以上入る。範囲は、書き出そうとした行の中のバイトの範囲で、
    /// 行を組み立てる前に断ったときは `0..0`。
    NotRepresentable(Vec<LineProblem>),
}

/// 定義を、正規化した1行にする。
pub fn format_definition(definition: &Definition) -> Result<String, FormatError> {
    // 組み立て・読み直し・比較は再帰で動くので、深さは先に確かめる。
    if nests_too_deeply(definition) {
        return Err(refused(
            SYNTAX,
            0..0,
            format!(
                "括弧の入れ子が深すぎます。入れ子は {MAX_DEPTH} 段までです。\
                 内側を別の定義に分けて、その定義名を書いてください"
            ),
        ));
    }
    let line = render::definition(definition);
    match read_back(&line)? {
        LineKind::Definition(read) if read.definition == *definition => Ok(line),
        _ => Err(refused(
            SYNTAX,
            0..line.len(),
            "書き出した行を読むと、渡した定義と違う定義になります。クラスの名前の空白、\
             ルビの読みの `|`、指示と同じ名前の情報、中身のない枝の並びなどは、文法で表せません"
                .to_owned(),
        )),
    }
}

/// 取り込みの指定の行を作る。
pub fn format_include(path: &str) -> Result<String, FormatError> {
    let line = render::include(path);
    let range = match read_back(&line)? {
        LineKind::Include(read) if read.path == path => read.path_range,
        _ => {
            return Err(refused(
                INCLUDE_PATH,
                0..line.len(),
                "書き出した行を読むと、渡したパスと違う指定になります".to_owned(),
            ));
        }
    };
    match include_path_problem(path) {
        Some(message) => Err(refused(INCLUDE_PATH, range, message.to_owned())),
        None => Ok(line),
    }
}

/// 読み取れても、取り込みには必ず失敗するパスの理由。
fn include_path_problem(path: &str) -> Option<&'static str> {
    if path.chars().any(char::is_control) {
        Some("取り込むファイルのパスに、制御文字は書けません")
    } else if path.starts_with('/')
        || matches!(path.as_bytes(), [d, b':', ..] if d.is_ascii_alphabetic())
    {
        Some(
            "絶対パスは取り込めません。取り込む側のファイルのフォルダからの相対パスを書いてください",
        )
    } else if path.contains('\\') {
        Some("パスの区切りに `\\` は使えません。`/` で書いてください")
    } else if !path.ends_with(".rules") {
        Some("取り込めるのは、`.rules` で終わるファイルだけです")
    } else {
        None
    }
}

fn read_back(line: &str) -> Result<LineKind, FormatError> {
    // 正規表現の中身はそのまま書き出すので、改行が残ることがある。`parse_line` には渡せない。
    if let Some(at) = line.find(['\n', '\r']) {
        return Err(refused(
            SYNTAX,
            at..at + 1,
            "正規表現の中に改行は書けません。1行に収まりません".to_owned(),
        ));
    }
    parse_line(line).map_err(FormatError::NotRepresentable)
}

fn refused(code: RuleCode, range: Range<usize>, message: String) -> FormatError {
    FormatError::NotRepresentable(vec![LineProblem {
        code,
        range,
        message,
    }])
}

/// 括弧の入れ子が上限を超えるか。再帰を使わずに調べる。
fn nests_too_deeply(definition: &Definition) -> bool {
    let values = definition.conditions.iter().filter_map(Condition::atom);
    let mut pending: Vec<(&Atom, usize)> = definition
        .pattern
        .iter()
        .flat_map(atoms)
        .chain(values)
        .map(|atom| (atom, 1))
        .collect();
    while let Some((atom, depth)) = pending.pop() {
        if let Atom::Group(pattern) = atom {
            if depth > MAX_DEPTH {
                return true;
            }
            pending.extend(atoms(pattern).map(|atom| (atom, depth + 1)));
        }
    }
    false
}

fn atoms(pattern: &Pattern) -> impl Iterator<Item = &Atom> {
    let items = pattern.branches.iter().flat_map(|branch| &branch.items);
    items.map(|item| &item.atom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AttributeName, Content, ContentItem, Instruction, Item, Name, Sequence};

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn pattern(atom: Atom) -> Pattern {
        let item = Item {
            atom,
            repeat: None,
            label: None,
        };
        Pattern {
            branches: vec![Sequence { items: vec![item] }],
        }
    }

    fn text(text: &str) -> Atom {
        Atom::Text(text.into())
    }

    fn definition(defined: &str, atom: Atom, items: Vec<ContentItem>) -> Definition {
        Definition {
            name: name(defined),
            pattern: Some(pattern(atom)),
            conditions: vec![],
            content: Content { items },
        }
    }

    fn instruction(instruction: Instruction) -> ContentItem {
        ContentItem::Instruction {
            instruction,
            target: None,
        }
    }

    fn assert_refused<T: std::fmt::Debug>(
        result: Result<T, FormatError>,
        code: RuleCode,
        hint: &str,
    ) {
        let Err(FormatError::NotRepresentable(problems)) = result else {
            panic!("{hint}: {result:?}");
        };
        assert_eq!(problems.first().map(|p| p.code), Some(code), "{problems:?}");
        assert!(problems[0].message.contains(hint), "{problems:?}");
    }

    fn nested(levels: usize) -> Atom {
        (0..levels).fold(text("a"), |atom, _| Atom::Group(Box::new(pattern(atom))))
    }

    #[test]
    fn a_definition_becomes_one_line() {
        let info = ContentItem::Info {
            name: AttributeName::new("reading").unwrap(),
            value: "a\nb".into(),
            target: None,
        };
        let line = format_definition(&definition("人物", text("岡本"), vec![info]));
        assert_eq!(line.as_deref(), Ok(r#"人物 : "岡本" : reading="a\nb""#));
    }

    #[test]
    fn what_the_grammar_cannot_say_is_refused_with_the_reason() {
        use crate::codes::{ATTRIBUTE_VALUE, NAME_RESERVED, REGEX_UNSUPPORTED};

        let plain = |atom| definition("a", atom, vec![]);
        let with = |value| definition("a", text("x"), vec![instruction(value)]);
        assert_refused(
            format_definition(&definition("ruby", text("x"), vec![])),
            NAME_RESERVED,
            "ruby",
        );
        assert_refused(format_definition(&plain(text(""))), SYNTAX, "空の文字列");
        assert_refused(
            format_definition(&plain(Atom::Regex("^a".into()))),
            REGEX_UNSUPPORTED,
            "^",
        );
        for changed in [
            with(Instruction::Ruby(Some(vec!["ゆう|しゃ".into()]))),
            with(Instruction::Class(vec!["a b".into()])),
            Definition {
                pattern: Some(Pattern { branches: vec![] }),
                ..plain(text("x"))
            },
        ] {
            assert_refused(format_definition(&changed), SYNTAX, "違う定義");
        }
        assert_refused(
            format_definition(&with(Instruction::Ruby(Some(vec![])))),
            ATTRIBUTE_VALUE,
            "ruby",
        );
    }

    #[test]
    fn a_line_break_inside_a_regex_is_refused_before_reading() {
        for source in ["a\nb", "a\rb"] {
            let broken = definition("a", Atom::Regex(source.into()), vec![]);
            assert_refused(format_definition(&broken), SYNTAX, "改行");
        }
    }

    #[test]
    fn groups_nest_up_to_250_levels_in_parts_and_condition_values() {
        let in_value = |atom| Definition {
            conditions: vec![Condition::In(atom)],
            ..definition("a", text("x"), vec![])
        };
        let in_part = |atom| definition("a", atom, vec![]);
        assert!(format_definition(&in_part(nested(250))).is_ok());
        assert!(format_definition(&in_value(nested(250))).is_ok());
        for levels in [251, 100_000] {
            for deep in [in_part(nested(levels)), in_value(nested(levels))] {
                let result = format_definition(&deep);
                // 深い構文木は、破棄も再帰で動く。
                std::mem::forget(deep);
                let Err(FormatError::NotRepresentable(problems)) = result else {
                    panic!("{levels}: {result:?}");
                };
                assert_eq!(problems[0].range, 0..0, "{levels}");
                assert!(problems[0].message.contains("250"), "{problems:?}");
            }
        }
    }

    #[test]
    fn an_include_line_reads_back_as_the_same_path() {
        for path in ["人物.rules", "../用語/a \"b\".rules"] {
            let line = format_include(path).unwrap();
            let Ok(LineKind::Include(read)) = parse_line(&line) else {
                panic!("{line}");
            };
            assert_eq!(read.path, path);
        }
        assert_eq!(
            format_include("人物.rules").as_deref(),
            Ok(r#"@include "人物.rules""#)
        );
    }

    #[test]
    fn an_include_path_that_can_never_be_taken_in_is_refused() {
        for (path, hint) in [
            ("", ".rules"),
            ("a.txt", ".rules"),
            ("a.RULES", ".rules"),
            ("/a.rules", "絶対パス"),
            ("C:/a.rules", "絶対パス"),
            (r"a\b.rules", r"`\`"),
            ("a\nb.rules", "制御文字"),
        ] {
            assert_refused(format_include(path), INCLUDE_PATH, hint);
        }
    }
}
