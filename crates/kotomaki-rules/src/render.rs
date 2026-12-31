//! 構文木を正規化した1行に組み立てる。

use crate::model::{
    Atom, AttributeName, AttributeTest, Condition, ContentItem, Definition, Instruction, Item,
    Name, Nth, NumberRange, Pattern,
};

/// 取り込みの指定の行。
pub(crate) fn include(path: &str) -> String {
    let mut out = "@include ".to_owned();
    push_string(&mut out, path);
    out
}

/// 定義の行。文法で表せない構文木かどうかは確かめない。
pub(crate) fn definition(definition: &Definition) -> String {
    let mut out = definition.name.as_str().to_owned();
    out.push_str(" :");
    if let Some(pattern) = &definition.pattern {
        out.push(' ');
        push_pattern(&mut out, pattern);
    }
    for condition in &definition.conditions {
        out.push(' ');
        push_condition(&mut out, condition);
    }
    out.push_str(" :");
    for item in &definition.content.items {
        out.push(' ');
        push_content_item(&mut out, &definition.name, item);
    }
    out
}

fn push_joined<T>(out: &mut String, items: &[T], separator: &str, push: fn(&mut String, &T)) {
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            out.push_str(separator);
        }
        push(out, item);
    }
}

fn push_pattern(out: &mut String, pattern: &Pattern) {
    push_joined(out, &pattern.branches, " | ", |out, branch| {
        push_joined(out, &branch.items, " ", push_item);
    });
}

fn push_item(out: &mut String, item: &Item) {
    push_atom(out, &item.atom);
    if let Some(repeat) = item.repeat {
        out.push_str(&format!("{{{},{}}}", repeat.min, bound(repeat.max)));
    }
    push_label(out, item.label.as_ref());
}

fn push_atom(out: &mut String, atom: &Atom) {
    match atom {
        Atom::Text(text) => push_string(out, text),
        Atom::Regex(source) => {
            out.push('/');
            out.push_str(source);
            out.push('/');
        }
        Atom::Reference { name, filter } => {
            out.push_str(name.as_str());
            if !filter.is_empty() {
                push_filter(out, filter);
            }
        }
        Atom::Group(pattern) => {
            out.push('(');
            push_pattern(out, pattern);
            out.push(')');
        }
        Atom::Quote {
            prefix,
            exact,
            suffix,
        } => {
            out.push('<');
            push_joined(out, &[prefix, exact, suffix], " ", |out, text| {
                push_string(out, text);
            });
            out.push('>');
        }
    }
}

fn push_filter(out: &mut String, filter: &[AttributeTest]) {
    out.push('[');
    push_joined(out, filter, " ", |out, test| {
        push_attribute_name(out, &test.name);
        if let Some(value) = &test.value {
            out.push('=');
            push_string(out, value);
        }
    });
    out.push(']');
}

fn push_condition(out: &mut String, condition: &Condition) {
    out.push_str(condition.key());
    out.push('=');
    match condition {
        Condition::In(atom)
        | Condition::NotIn(atom)
        | Condition::Has(atom)
        | Condition::NotHas(atom)
        | Condition::Before(atom)
        | Condition::NotBefore(atom)
        | Condition::After(atom)
        | Condition::NotAfter(atom)
        | Condition::NotPrecededBy(atom)
        | Condition::NotFollowedBy(atom) => push_atom(out, atom),
        Condition::Fold(value) => out.push_str(value.as_str()),
        Condition::Boundary(value) => out.push_str(value.as_str()),
        Condition::Start(value) => out.push_str(value.as_str()),
        Condition::End(value) => out.push_str(value.as_str()),
        Condition::Scope(value) => out.push_str(value.as_str()),
        Condition::Group(value) => out.push_str(value.as_str()),
        Condition::Expect(value) => out.push_str(value.as_str()),
        Condition::Block(kind) => out.push_str(kind),
        Condition::Level(level) => out.push_str(&level.to_string()),
        Condition::Anchor(id) => push_string(out, id),
        Condition::Meta(filter) => push_filter(out, filter),
        Condition::Length(range) | Condition::Count(range) | Condition::Interval(range) => {
            let NumberRange { min, max } = *range;
            out.push_str(&format!("{}..{}", bound(min), bound(max)));
        }
        Condition::Nth(nth) | Condition::BlockNth(nth) => match nth {
            Nth::Exactly(n) => out.push_str(&n.to_string()),
            Nth::From(n) => out.push_str(&format!("{n}..")),
            Nth::Last => out.push_str("last"),
        },
        Condition::Force(name) | Condition::Suppress(name) => out.push_str(name.as_str()),
    }
}

fn push_content_item(out: &mut String, definition: &Name, item: &ContentItem) {
    match item {
        ContentItem::Inherit => out.push_str(definition.as_str()),
        ContentItem::Priority(priority) => out.push_str(&format!("priority={priority}")),
        ContentItem::Info {
            name,
            value,
            target,
        } => {
            push_attribute_name(out, name);
            push_label(out, target.as_ref());
            out.push('=');
            push_string(out, value);
        }
        ContentItem::Instruction {
            instruction,
            target,
        } => {
            let (name, value) = match instruction {
                Instruction::Class(classes) => ("class", Some(classes.join(" "))),
                Instruction::Ruby(groups) => ("ruby", groups.as_ref().map(|g| g.join("|"))),
                Instruction::Kenten => ("kenten", None),
                Instruction::Tcy => ("tcy", None),
                Instruction::Nobreak => ("nobreak", None),
                Instruction::Index(reading) => ("index", reading.clone()),
                Instruction::Abbr(formal_name) => ("abbr", formal_name.clone()),
            };
            out.push_str(name);
            push_label(out, target.as_ref());
            if let Some(value) = value {
                out.push('=');
                push_string(out, &value);
            }
        }
    }
}

fn push_attribute_name(out: &mut String, name: &AttributeName) {
    let text = name.as_str();
    if Name::new(text).is_ok() {
        out.push_str(text);
    } else {
        push_string(out, text);
    }
}

fn push_label(out: &mut String, label: Option<&Name>) {
    if let Some(label) = label {
        out.push('$');
        out.push_str(label.as_str());
    }
}

fn bound(value: Option<u32>) -> String {
    value.map_or_else(String::new, |value| value.to_string())
}

fn push_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') => {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use kotomaki_core::model::INSTRUCTIONS;

    use super::*;
    use crate::model::{
        Boundary, Content, EndEdge, Expectation, Fold, GroupKind, Repeat, Scope, Sequence,
        StartEdge,
    };

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn text(text: &str) -> Atom {
        Atom::Text(text.into())
    }

    fn reference(text: &str) -> Atom {
        filtered(text, vec![])
    }

    fn filtered(text: &str, filter: Vec<AttributeTest>) -> Atom {
        Atom::Reference {
            name: name(text),
            filter,
        }
    }

    fn test(name: &str, value: Option<&str>) -> AttributeTest {
        AttributeTest {
            name: AttributeName::new(name).unwrap(),
            value: value.map(Into::into),
        }
    }

    fn quote(prefix: &str, exact: &str, suffix: &str) -> Atom {
        Atom::Quote {
            prefix: prefix.into(),
            exact: exact.into(),
            suffix: suffix.into(),
        }
    }

    fn plain(atom: Atom) -> Item {
        item(atom, None, None)
    }

    fn item(atom: Atom, repeat: Option<(u32, Option<u32>)>, label: Option<&str>) -> Item {
        Item {
            atom,
            repeat: repeat.map(|(min, max)| Repeat { min, max }),
            label: label.map(name),
        }
    }

    fn sequence(items: Vec<Item>) -> Pattern {
        Pattern {
            branches: vec![Sequence { items }],
        }
    }

    fn choice(atoms: Vec<Atom>) -> Pattern {
        Pattern {
            branches: atoms
                .into_iter()
                .map(|atom| Sequence {
                    items: vec![plain(atom)],
                })
                .collect(),
        }
    }

    fn group(pattern: Pattern) -> Atom {
        Atom::Group(Box::new(pattern))
    }

    fn info(name: &str, value: &str) -> ContentItem {
        ContentItem::Info {
            name: AttributeName::new(name).unwrap(),
            value: value.into(),
            target: None,
        }
    }

    fn instruction(instruction: Instruction, target: Option<&str>) -> ContentItem {
        ContentItem::Instruction {
            instruction,
            target: target.map(name),
        }
    }

    fn line(
        defined: &str,
        pattern: impl Into<Option<Pattern>>,
        conditions: Vec<Condition>,
        items: Vec<ContentItem>,
    ) -> String {
        definition(&Definition {
            name: name(defined),
            pattern: pattern.into(),
            conditions,
            content: Content { items },
        })
    }

    fn matched(pattern: Pattern) -> String {
        line("a", pattern, vec![], vec![])
    }

    fn range(min: Option<u32>, max: Option<u32>) -> NumberRange {
        NumberRange { min, max }
    }

    #[test]
    fn typical_definitions_become_these_lines() {
        for (actual, expected) in [
            (
                line(
                    "人物.勇者岡本",
                    choice(vec![text("勇者岡本"), text("岡本")]),
                    vec![Condition::Group(GroupKind::Term)],
                    vec![info("reading", "ゆうしゃおかもと"), info("分類", "人物")],
                ),
                r#"人物.勇者岡本 : "勇者岡本" | "岡本" group=term : reading="ゆうしゃおかもと" 分類="人物""#,
            ),
            (
                line(
                    "人物.賢者ミナ",
                    choice(vec![text("賢者ミナ"), text("ミナ")]),
                    vec![Condition::Group(GroupKind::Term)],
                    vec![info("reading", "けんじゃみな"), info("分類", "人物")],
                ),
                r#"人物.賢者ミナ : "賢者ミナ" | "ミナ" group=term : reading="けんじゃみな" 分類="人物""#,
            ),
            (
                line(
                    "人物",
                    choice(vec![reference("人物.勇者岡本")]),
                    vec![],
                    vec![info("分類", "人物")],
                ),
                r#"人物 : 人物.勇者岡本 : 分類="人物""#,
            ),
            (
                line(
                    "ルビ.人物初出",
                    choice(vec![reference("人物")]),
                    vec![
                        Condition::Scope(Scope::Chapter),
                        Condition::Nth(Nth::Exactly(1)),
                    ],
                    vec![instruction(Instruction::Ruby(None), None)],
                ),
                "ルビ.人物初出 : 人物 scope=chapter nth=1 : ruby",
            ),
            (
                line(
                    "年号",
                    sequence(vec![
                        item(reference("digit"), Some((4, Some(4))), Some("n")),
                        plain(text("年")),
                    ]),
                    vec![],
                    vec![instruction(
                        Instruction::Class(vec!["tcy".into()]),
                        Some("n"),
                    )],
                ),
                r#"年号 : digit{4,4}$n "年" : class$n="tcy""#,
            ),
            (
                line(
                    "人物",
                    choice(vec![reference("人物"), reference("人物.賢者ミナ")]),
                    vec![],
                    vec![ContentItem::Inherit],
                ),
                "人物 : 人物 | 人物.賢者ミナ : 人物",
            ),
            (
                line(
                    "line_start_prohibited",
                    choice(vec![reference("line_start_prohibited")]),
                    vec![Condition::NotIn(group(choice(vec![
                        text("ー"),
                        text("ッ"),
                    ])))],
                    vec![],
                ),
                r#"line_start_prohibited : line_start_prohibited not-in=("ー" | "ッ") :"#,
            ),
            (line("索引.人物", None, vec![], vec![]), "索引.人物 : :"),
            (
                line(
                    "上書き.0001",
                    choice(vec![quote("", "岡本", "太郎")]),
                    vec![Condition::Suppress(name("ルビ.人物初出"))],
                    vec![],
                ),
                r#"上書き.0001 : <"" "岡本" "太郎"> suppress=ルビ.人物初出 :"#,
            ),
        ] {
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn include_becomes_this_line() {
        assert_eq!(include("人物.rules"), r#"@include "人物.rules""#);
        assert_eq!(include("a\"\\\n"), r#"@include "a\"\\\n""#);
    }

    #[test]
    fn an_empty_field_leaves_no_extra_space() {
        let content = || vec![instruction(Instruction::Tcy, None)];
        assert_eq!(matched(choice(vec![text("a")])), r#"a : "a" :"#);
        assert_eq!(line("a", None, vec![], content()), "a : : tcy");
        let conditions = vec![Condition::Boundary(Boundary::None)];
        assert_eq!(
            line("a", None, conditions, content()),
            "a : boundary=none : tcy"
        );
    }

    #[test]
    fn strings_escape_quotes_and_line_breaking_or_control_characters() {
        for (raw, written) in [
            ("", ""),
            ("\"\\", r#"\"\\"#),
            ("\n\r\t", r"\n\r\t"),
            ("\0\u{1}\u{1f}", r"\u{0}\u{1}\u{1f}"),
            ("\u{7f}\u{80}\u{85}\u{9f}", r"\u{7f}\u{80}\u{85}\u{9f}"),
            ("\u{2028}\u{2029}", r"\u{2028}\u{2029}"),
            (
                " ~\u{a0}\u{3000}/'|\u{2027}\u{202a}か\u{3099}😀",
                " ~\u{a0}\u{3000}/'|\u{2027}\u{202a}か\u{3099}😀",
            ),
        ] {
            assert_eq!(
                matched(choice(vec![text(raw)])),
                format!("a : \"{written}\" :"),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn parts_keep_their_order_and_parentheses() {
        let inner = group(sequence(vec![plain(text("b")), plain(text("a"))]));
        let pattern = Pattern {
            branches: vec![
                Sequence {
                    items: vec![
                        item(group(choice(vec![inner, text("c")])), Some((0, None)), None),
                        item(Atom::Regex(r#"[0-9]\/"\u{3042} "#.into()), None, Some("p")),
                    ],
                },
                Sequence {
                    items: vec![plain(group(choice(vec![text("a")])))],
                },
            ],
        };
        assert_eq!(
            matched(pattern),
            r#"a : (("b" "a") | "c"){0,} /[0-9]\/"\u{3042} /$p | ("a") :"#
        );
    }

    #[test]
    fn filters_quote_only_attribute_names_that_are_not_names() {
        let filter = vec![
            test("分類", Some("敵\"")),
            test("reading", None),
            test("data-x y", Some("")),
            test("か\u{3099}", None),
        ];
        let written = "[分類=\"敵\\\"\" reading \"data-x y\"=\"\" \"か\u{3099}\"]";
        assert_eq!(
            matched(sequence(vec![item(
                filtered("人物", filter.clone()),
                Some((1, Some(2))),
                Some("p"),
            )])),
            format!("a : 人物{written}{{1,2}}$p :")
        );
        assert_eq!(
            line("a", None, vec![Condition::Meta(filter)], vec![]),
            format!("a : meta={written} :")
        );
    }

    #[test]
    fn every_condition_is_a_key_and_a_value() {
        let part = || filtered("b", vec![test("c", None)]);
        for (condition, written) in [
            (Condition::Fold(Fold::LongVowel), "fold=long-vowel"),
            (Condition::Boundary(Boundary::None), "boundary=none"),
            (Condition::In(part()), "in=b[c]"),
            (Condition::NotIn(part()), "not-in=b[c]"),
            (Condition::Has(part()), "has=b[c]"),
            (Condition::NotHas(part()), "not-has=b[c]"),
            (Condition::Before(part()), "before=b[c]"),
            (Condition::NotBefore(part()), "not-before=b[c]"),
            (Condition::After(part()), "after=b[c]"),
            (Condition::NotAfter(part()), "not-after=b[c]"),
            (Condition::NotPrecededBy(part()), "not-preceded-by=b[c]"),
            (Condition::NotFollowedBy(part()), "not-followed-by=b[c]"),
            (Condition::Start(StartEdge::Bunsetsu), "start=bunsetsu"),
            (Condition::End(EndEdge::Sentence), "end=sentence"),
            (Condition::Length(range(Some(2), Some(4))), "length=2..4"),
            (Condition::Block("heading"), "block=heading"),
            (Condition::Level(2), "level=2"),
            (Condition::Anchor("第\"1".into()), r#"anchor="第\"1""#),
            (
                Condition::Meta(vec![test("k", Some("v"))]),
                r#"meta=[k="v"]"#,
            ),
            (Condition::Scope(Scope::Document), "scope=document"),
            (Condition::Nth(Nth::From(2)), "nth=2.."),
            (Condition::Count(range(Some(0), None)), "count=0.."),
            (Condition::Interval(range(None, Some(9))), "interval=..9"),
            (Condition::BlockNth(Nth::Last), "block-nth=last"),
            (Condition::Group(GroupKind::Term), "group=term"),
            (Condition::Expect(Expectation::Match), "expect=match"),
            (Condition::Force(name("b.c")), "force=b.c"),
            (Condition::Suppress(name("b.c")), "suppress=b.c"),
        ] {
            assert_eq!(
                line("a", None, vec![condition], vec![]),
                format!("a : {written} :")
            );
        }
    }

    #[test]
    fn conditions_keep_their_order() {
        let conditions = vec![
            Condition::Nth(Nth::Exactly(1)),
            Condition::Fold(Fold::Kana),
            Condition::Scope(Scope::Part),
            Condition::Fold(Fold::Case),
        ];
        assert_eq!(
            line("a", None, conditions, vec![]),
            "a : nth=1 fold=kana scope=part fold=case :"
        );
    }

    #[test]
    fn content_items_keep_their_order_values_and_labels() {
        let items = vec![
            ContentItem::Priority(-1),
            instruction(
                Instruction::Ruby(Some(vec!["ゆう".into(), "しゃ".into()])),
                Some("p"),
            ),
            ContentItem::Inherit,
            instruction(Instruction::Class(vec!["tcy".into(), "人名".into()]), None),
            ContentItem::Info {
                name: AttributeName::new("a b").unwrap(),
                value: "\t".into(),
                target: Some(name("q")),
            },
            info("説明", ""),
            instruction(Instruction::Index(Some("い\"".into())), None),
            instruction(Instruction::Abbr(Some("え".into())), Some("q")),
        ];
        assert_eq!(
            line("自分", None, vec![], items),
            r#"自分 : : priority=-1 ruby$p="ゆう|しゃ" 自分 class="tcy 人名" "a b"$q="\t" 説明="" index="い\"" abbr$q="え""#
        );
    }

    #[test]
    fn instructions_are_written_with_the_shared_names() {
        let instructions = [
            Instruction::Class(vec!["x".into()]),
            Instruction::Ruby(None),
            Instruction::Kenten,
            Instruction::Tcy,
            Instruction::Nobreak,
            Instruction::Index(None),
            Instruction::Abbr(None),
        ];
        for (value, shared) in instructions.into_iter().zip(INSTRUCTIONS) {
            let written = if shared == "class" { r#"="x""# } else { "" };
            assert_eq!(
                line("a", None, vec![], vec![instruction(value, Some("p"))]),
                format!("a : : {shared}$p{written}")
            );
        }
    }
}
