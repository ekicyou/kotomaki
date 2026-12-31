//! 注釈の定義の構文木と、名前の型。

mod condition;
mod content;
mod names;
mod pattern;

use unicode_normalization::is_nfc;

pub use condition::{
    Boundary, Condition, EndEdge, Expectation, Fold, GroupKind, Nth, NumberRange, Scope, StartEdge,
};
pub use content::{Content, ContentItem, Instruction};
pub use names::{BUILTIN_NAMES, RESERVED};
pub use pattern::{Atom, AttributeTest, Item, Pattern, Repeat, Sequence};

/// 名前：定義名とラベルに使う。書いたとおりの文字の並びで比べる。
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Name(String);

impl Name {
    /// 識別子の規則（UAX #31）に `.` を足した形で、NFC であることを確かめて作る。予約語は断らない。
    pub fn new(text: &str) -> Result<Self, NameError> {
        for (at, c) in text.char_indices() {
            if !unicode_ident::is_xid_continue(c) && c != '.' {
                return Err(NameError::InvalidCharacter { at });
            }
            if at == 0 && !unicode_ident::is_xid_start(c) && c != '_' {
                return Err(NameError::InvalidStart);
            }
        }
        if text.is_empty() {
            Err(NameError::Empty)
        } else if !is_nfc(text) {
            Err(NameError::NotNfc)
        } else {
            Ok(Self(text.to_owned()))
        }
    }

    /// 書いたとおりの文字列。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 名前や属性の名前に使えない理由。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NameError {
    /// 空である。
    Empty,
    /// 名前のどこにも使えない文字がある。
    InvalidCharacter {
        /// 最初の使えない文字の、バイトの位置。
        at: usize,
    },
    /// 先頭には使えない文字で始まる。2文字目からなら使える。
    InvalidStart,
    /// NFC でない。
    NotNfc,
}

/// 属性の名前。空でなければよく、名前の形でなくてもよい。
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct AttributeName(String);

impl AttributeName {
    /// 空でないことを確かめて作る。
    pub fn new(text: &str) -> Result<Self, NameError> {
        if text.is_empty() {
            return Err(NameError::Empty);
        }
        Ok(Self(text.to_owned()))
    }

    /// 書いたとおりの文字列。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// 定義：注釈ファイルの1行の中身。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Definition {
    /// 定義名。
    pub name: Name,
    /// マッチのパターン。`None` は、マッチの欄が空であること。
    pub pattern: Option<Pattern>,
    /// マッチの条件。
    pub conditions: Vec<Condition>,
    /// 注釈内容。
    pub content: Content,
}

impl Definition {
    /// マッチと注釈内容の両方が空で、この名前の定義を無効にするか。
    pub fn is_disabling(&self) -> bool {
        self.pattern.is_none() && self.conditions.is_empty() && self.content.items.is_empty()
    }

    /// 使っている定義名を、書いた順に返す。同じ名前も、使うたびに入る。
    pub fn references(&self) -> Vec<NameUse<'_>> {
        let mut uses = Vec::new();
        if let Some(pattern) = &self.pattern {
            pattern.visit_references(&mut |name| {
                uses.push(NameUse {
                    name,
                    role: NameRole::Part,
                });
            });
        }
        for condition in &self.conditions {
            if let Condition::Force(name) | Condition::Suppress(name) = condition {
                uses.push(NameUse {
                    name,
                    role: NameRole::Existence,
                });
            }
            if let Some(atom) = condition.atom() {
                atom.visit_references(&mut |name| {
                    uses.push(NameUse {
                        name,
                        role: NameRole::Condition,
                    });
                });
            }
        }
        for item in &self.content.items {
            if *item == ContentItem::Inherit {
                uses.push(NameUse {
                    name: &self.name,
                    role: NameRole::InheritContent,
                });
            }
        }
        uses
    }
}

/// 定義の中で使っている定義名と、その役割。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NameUse<'a> {
    /// 使っている定義名。
    pub name: &'a Name,
    /// 役割。
    pub role: NameRole,
}

/// 定義名の使われ方。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NameRole {
    /// パターンの部品としての参照。
    Part,
    /// 条件の値の部品としての参照。
    Condition,
    /// `force` と `suppress` の値。名前があるかだけを確かめ、依存には数えない。
    Existence,
    /// 注釈内容での、1つ前の定義からの引き継ぎ。
    InheritContent,
}

#[cfg(test)]
mod tests {
    use kotomaki_core::model::BlockKind;

    use super::*;

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn reference(text: &str) -> Atom {
        Atom::Reference {
            name: name(text),
            filter: Vec::new(),
        }
    }

    fn item(atom: Atom) -> Item {
        Item {
            atom,
            repeat: None,
            label: None,
        }
    }

    fn pattern(branches: Vec<Vec<Atom>>) -> Pattern {
        Pattern {
            branches: branches
                .into_iter()
                .map(|atoms| Sequence {
                    items: atoms.into_iter().map(item).collect(),
                })
                .collect(),
        }
    }

    fn group(branches: Vec<Vec<Atom>>) -> Atom {
        Atom::Group(Box::new(pattern(branches)))
    }

    fn definition(
        pattern: Option<Pattern>,
        conditions: Vec<Condition>,
        items: Vec<ContentItem>,
    ) -> Definition {
        Definition {
            name: name("自分"),
            pattern,
            conditions,
            content: Content { items },
        }
    }

    fn uses(definition: &Definition) -> Vec<(&str, NameRole)> {
        definition
            .references()
            .into_iter()
            .map(|used| (used.name.as_str(), used.role))
            .collect()
    }

    #[test]
    fn accepts_identifiers_with_dots() {
        for text in [
            "人物.勇者岡本",
            "ジョン・スミス",
            "_a",
            "_",
            "a1",
            "a.",
            "a..1",
            "が",
        ] {
            assert_eq!(name(text).as_str(), text);
        }
    }

    #[test]
    fn rejects_names_with_the_reason() {
        use NameError::{Empty, InvalidCharacter, InvalidStart, NotNfc};
        for (text, expected) in [
            ("", Empty),
            ("1a", InvalidStart),
            (".a", InvalidStart),
            ("・a", InvalidStart),
            ("\u{3099}a", InvalidStart),
            ("-a", InvalidCharacter { at: 0 }),
            ("a-b", InvalidCharacter { at: 1 }),
            ("①", InvalidCharacter { at: 0 }),
            ("第①章", InvalidCharacter { at: 3 }),
            ("1-", InvalidStart),
            ("a b", InvalidCharacter { at: 1 }),
            ("か\u{3099}", NotNfc),
            ("\u{212B}", NotNfc),
            ("か\u{3099}-", InvalidCharacter { at: 6 }),
        ] {
            assert_eq!(Name::new(text), Err(expected), "{text:?}");
        }
    }

    #[test]
    fn names_compare_as_written() {
        assert_ne!(name("Ａ"), name("A"));
        assert_ne!(name("a"), name("A"));
        assert_ne!(name("か"), name("カ"));
        assert_eq!(name("人物"), name("人物"));
    }

    #[test]
    fn reserved_words_are_valid_names() {
        for text in RESERVED {
            assert!(Name::new(text).is_ok(), "{text}");
        }
    }

    #[test]
    fn attribute_names_need_not_be_names_but_must_not_be_empty() {
        for text in ["読み", "a b", "1", "-", "か\u{3099}"] {
            assert_eq!(AttributeName::new(text).unwrap().as_str(), text);
        }
        assert_eq!(AttributeName::new(""), Err(NameError::Empty));
    }

    #[test]
    fn only_an_empty_match_and_content_disable_a_name() {
        let part = || Some(pattern(vec![vec![Atom::Text("a".into())]]));
        assert!(definition(None, vec![], vec![]).is_disabling());
        assert!(!definition(part(), vec![], vec![]).is_disabling());
        assert!(!definition(None, vec![], vec![ContentItem::Inherit]).is_disabling());
        let conditions = vec![Condition::Boundary(Boundary::None)];
        assert!(!definition(None, conditions, vec![]).is_disabling());
    }

    #[test]
    fn references_come_in_written_order_with_their_roles() {
        use NameRole::{Condition as InCondition, Existence, InheritContent, Part};
        let definition = definition(
            Some(pattern(vec![
                vec![
                    reference("a"),
                    group(vec![vec![reference("b")], vec![reference("c")]]),
                    Atom::Regex("x".into()),
                    reference("d"),
                ],
                vec![reference("a")],
            ])),
            vec![
                Condition::NotIn(group(vec![vec![reference("e")], vec![reference("f")]])),
                Condition::Suppress(name("g")),
                Condition::Has(reference("h")),
                Condition::Force(name("i")),
            ],
            vec![ContentItem::Priority(1), ContentItem::Inherit],
        );
        assert_eq!(
            uses(&definition),
            [
                ("a", Part),
                ("b", Part),
                ("c", Part),
                ("d", Part),
                ("a", Part),
                ("e", InCondition),
                ("f", InCondition),
                ("g", Existence),
                ("h", InCondition),
                ("i", Existence),
                ("自分", InheritContent),
            ]
        );
    }

    #[test]
    fn labels_filters_and_targets_are_not_references() {
        let label = name("n");
        let test = AttributeTest {
            name: AttributeName::new("分類").unwrap(),
            value: Some("敵".into()),
        };
        let labelled = Item {
            atom: Atom::Reference {
                name: name("人物"),
                filter: vec![test.clone()],
            },
            repeat: Some(Repeat { min: 1, max: None }),
            label: Some(label.clone()),
        };
        let definition = definition(
            Some(Pattern {
                branches: vec![Sequence {
                    items: vec![labelled],
                }],
            }),
            vec![Condition::Meta(vec![test])],
            vec![ContentItem::Instruction {
                instruction: Instruction::Ruby(None),
                target: Some(label),
            }],
        );
        assert_eq!(uses(&definition), [("人物", NameRole::Part)]);
    }

    fn part_conditions(atom: Atom) -> [(&'static str, Condition); 10] {
        [
            ("in", Condition::In(atom.clone())),
            ("not-in", Condition::NotIn(atom.clone())),
            ("has", Condition::Has(atom.clone())),
            ("not-has", Condition::NotHas(atom.clone())),
            ("before", Condition::Before(atom.clone())),
            ("not-before", Condition::NotBefore(atom.clone())),
            ("after", Condition::After(atom.clone())),
            ("not-after", Condition::NotAfter(atom.clone())),
            ("not-preceded-by", Condition::NotPrecededBy(atom.clone())),
            ("not-followed-by", Condition::NotFollowedBy(atom)),
        ]
    }

    #[test]
    fn every_part_condition_yields_its_reference() {
        for (key, condition) in part_conditions(reference("a")) {
            let definition = definition(None, vec![condition], vec![]);
            assert_eq!(uses(&definition), [("a", NameRole::Condition)], "{key}");
        }
    }

    #[test]
    fn conditions_have_the_keys_written_in_files() {
        let range = NumberRange {
            min: Some(1),
            max: None,
        };
        let others = [
            ("fold", Condition::Fold(Fold::Kana)),
            ("boundary", Condition::Boundary(Boundary::None)),
            ("start", Condition::Start(StartEdge::Bunsetsu)),
            ("end", Condition::End(EndEdge::Sentence)),
            ("length", Condition::Length(range)),
            ("block", Condition::Block(BlockKind::NAMES[0])),
            ("level", Condition::Level(2)),
            ("anchor", Condition::Anchor("a".into())),
            ("meta", Condition::Meta(vec![])),
            ("scope", Condition::Scope(Scope::Chapter)),
            ("nth", Condition::Nth(Nth::Exactly(1))),
            ("count", Condition::Count(range)),
            ("interval", Condition::Interval(range)),
            ("block-nth", Condition::BlockNth(Nth::Last)),
            ("group", Condition::Group(GroupKind::Term)),
            ("expect", Condition::Expect(Expectation::Match)),
            ("force", Condition::Force(name("a"))),
            ("suppress", Condition::Suppress(name("a"))),
        ];
        for (key, condition) in others.into_iter().chain(part_conditions(reference("a"))) {
            assert_eq!(condition.key(), key);
        }
    }

    #[test]
    fn condition_values_have_these_words() {
        macro_rules! check {
            ($($kind:ident: $($word:literal)+;)+) => {$(
                let words: Vec<_> = $kind::WORDS.iter().map(|(word, _)| *word).collect();
                assert_eq!(words, [$($word),+]);
                for (word, value) in $kind::WORDS {
                    assert_eq!(value.as_str(), *word);
                }
            )+};
        }
        check! {
            Fold: "case" "kana" "long-vowel" "variant";
            Boundary: "none";
            StartEdge: "paragraph" "sentence" "bunsetsu";
            EndEdge: "paragraph" "sentence";
            Scope: "document" "part" "chapter" "section" "scene";
            GroupKind: "term";
            Expectation: "match";
        }
    }

    #[test]
    fn content_separates_instructions_info_and_priority() {
        let target = name("p");
        let attribute = AttributeName::new("分類").unwrap();
        let content = Content {
            items: vec![
                ContentItem::Info {
                    name: attribute.clone(),
                    value: "人物".into(),
                    target: Some(target.clone()),
                },
                ContentItem::Instruction {
                    instruction: Instruction::Ruby(None),
                    target: Some(target.clone()),
                },
                ContentItem::Priority(-3),
                ContentItem::Instruction {
                    instruction: Instruction::Tcy,
                    target: None,
                },
            ],
        };
        assert_eq!(
            content.instructions().collect::<Vec<_>>(),
            [
                (&Instruction::Ruby(None), Some(&target)),
                (&Instruction::Tcy, None)
            ]
        );
        assert_eq!(
            content.info().collect::<Vec<_>>(),
            [(&attribute, "人物", Some(&target))]
        );
        assert_eq!(content.priority(), -3);
        assert!(!content.inherits());
    }

    #[test]
    fn unwritten_priority_is_zero() {
        let content = Content {
            items: vec![ContentItem::Inherit],
        };
        assert_eq!(content.priority(), 0);
        assert!(content.inherits());
        assert_eq!(Content::default().priority(), 0);
    }

    fn nested(depth: usize, innermost: &str) -> Atom {
        (0..depth).fold(reference(innermost), |atom, _| group(vec![vec![atom]]))
    }

    #[test]
    fn deepest_nesting_can_be_compared_and_searched() {
        let build = |innermost| {
            definition(
                Some(pattern(vec![vec![nested(250, innermost)]])),
                vec![Condition::In(nested(250, innermost))],
                vec![],
            )
        };
        let deep = build("a");
        assert_eq!(deep, build("a"));
        assert_eq!(deep, deep.clone());
        assert_ne!(deep, build("b"));
        assert_eq!(
            uses(&deep),
            [("a", NameRole::Part), ("a", NameRole::Condition)]
        );
    }
}
