//! 定義を1行に書き出し、既存の文字列に行を足すか差し替える。

use std::ops::Range;

use crate::codes::{INCLUDE_PATH, RuleCode, SYNTAX};
use crate::model::{Atom, Condition, Definition, Name, Pattern};
use crate::render;
use crate::syntax::{LineKind, LineProblem, MAX_DEPTH, Newline, parse_line, split_lines};

/// 書き出しの誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum FormatError {
    /// 文法で表せない。理由が1つ以上入る。範囲は、書き出そうとした行の中のバイトの範囲で、
    /// 行を組み立てる前に断ったときは `0..0`。
    NotRepresentable(Vec<LineProblem>),
}

/// 差し替える行。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LineTarget<'a> {
    /// 1 から数える行の番号。`ParsedLine::number` と同じ数え方。
    pub line: usize,
    /// その行にあるはずの定義名。
    pub name: &'a Name,
}

/// 行を差し替えられない理由。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditError {
    /// その番号の行がない。
    LineNotFound,
    /// 定義の行ではない。誤りのある行も含む。
    NotADefinition,
    /// 別の定義名の行である。
    NameMismatch,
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

/// 末尾に1行を足す。改行は `text` の最後の改行に合わせ、なければ LF にする。
///
/// `line` には、`format_definition` か `format_include` の結果を渡す。
pub fn append_line(text: &str, line: &str) -> String {
    let mut newline = Newline::Lf;
    let mut ended = true;
    for (_, found) in split_lines(text) {
        ended = found.is_some();
        newline = found.unwrap_or(newline);
    }
    let newline = newline.as_str();
    let missing = if ended { "" } else { newline };
    format!("{text}{missing}{line}{newline}")
}

/// 1つの定義の行の中身を差し替える。その行の改行と、ほかの行は変えない。
///
/// `line` には、`format_definition` か `format_include` の結果を渡す。
pub fn replace_line(text: &str, target: LineTarget<'_>, line: &str) -> Result<String, EditError> {
    let at = target.line.checked_sub(1).ok_or(EditError::LineNotFound)?;
    let (range, _) = split_lines(text).nth(at).ok_or(EditError::LineNotFound)?;
    match parse_line(&text[range.clone()]) {
        Ok(LineKind::Definition(read)) if read.definition.name == *target.name => {
            Ok([&text[..range.start], line, &text[range.end..]].concat())
        }
        Ok(LineKind::Definition(_)) => Err(EditError::NameMismatch),
        _ => Err(EditError::NotADefinition),
    }
}

/// 読み取れても、取り込みには必ず失敗するパスの理由。
pub(crate) fn include_path_problem(path: &str) -> Option<&'static str> {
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

    #[test]
    fn a_line_is_added_at_the_end_with_the_last_line_ending() {
        for (before, after) in [
            ("", "NEW\n"),
            ("a : :", "a : :\nNEW\n"),
            ("a : :\n", "a : :\nNEW\n"),
            ("a : :\r\n", "a : :\r\nNEW\r\n"),
            ("a : :\r", "a : :\rNEW\r"),
            ("a : :\r\nb : :", "a : :\r\nb : :\r\nNEW\r\n"),
            ("a : :\r\nb : :\n", "a : :\r\nb : :\nNEW\n"),
            ("a : :\nb : :\r\nc", "a : :\nb : :\r\nc\r\nNEW\r\n"),
            ("# x\n\n", "# x\n\nNEW\n"),
            ("\u{feff}", "\u{feff}NEW\n"),
            ("\u{feff}a : :", "\u{feff}a : :\nNEW\n"),
        ] {
            assert_eq!(append_line(before, "NEW"), after, "{before:?}");
        }
    }

    const MIXED: &str = "\u{feff}人物:\"岡本\":  \r\n\
                         # 人物 : :\n\
                         \t\r\
                         @include  \"a.rules\"\r\n\
                         壊れた行 :\n\
                         \n\
                         地名   :   \"東京\"   :\r\
                         組織 : :";

    fn replace(line: usize, defined: &str) -> Result<String, EditError> {
        let name = name(defined);
        replace_line(MIXED, LineTarget { line, name: &name }, "NEW")
    }

    #[test]
    fn only_the_content_of_the_target_line_is_replaced() {
        for (line, defined, old) in [
            (1, "人物", "人物:\"岡本\":  "),
            (7, "地名", "地名   :   \"東京\"   :"),
            (8, "組織", "組織 : :"),
        ] {
            assert_eq!(MIXED.matches(old).count(), 1, "{old}");
            assert_eq!(replace(line, defined), Ok(MIXED.replace(old, "NEW")));
        }
    }

    #[test]
    fn a_line_that_is_not_the_definition_is_not_replaced() {
        for line in [0, 9, usize::MAX] {
            assert_eq!(replace(line, "人物"), Err(EditError::LineNotFound));
        }
        for line in 2..=6 {
            let result = replace(line, "人物");
            assert_eq!(result, Err(EditError::NotADefinition), "{line}");
        }
        assert_eq!(replace(7, "人物"), Err(EditError::NameMismatch));

        let a = name("a");
        for (text, line) in [("", 1), ("\u{feff}", 1), ("a : :\n", 2)] {
            let result = replace_line(text, LineTarget { line, name: &a }, "NEW");
            assert_eq!(result, Err(EditError::LineNotFound), "{text:?}");
        }
    }
}
