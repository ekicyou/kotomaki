//! 構文木を照合の木に変える。
// 照合の準備をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::slice;

use crate::model::{Atom, AttributeTest, Condition, Definition, Fold, Item, Name, Pattern, Repeat};
use crate::normalize::{Folds, MarkedChars, Stream, UnitText};
use crate::overlay::{DefinitionList, Entry, EntryId, LayerKind, Resolved, Target};

use super::literals::{Literals, StreamKey, TextId};
use super::positions::PositionSet;
use super::regex::{self, Regex};

/// 正規表現の番号。`Parts::regexes` の位置。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct RegexId(pub u32);

/// 参照の番号。`Translated::references` の位置で、ほかの定義では使えない。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct ReferenceId(pub u32);

/// 照合の木。
///
/// 余分な括弧はなく、`Sequence` と `Choice` の子は2つ以上、`Spans` の枝は1つ以上ある。
/// マッチの全体が繰り返しのない参照1つなら、ラベルを除いた木は、枝が1つの `Spans` か1回だけの `Class` になる。
#[derive(PartialEq, Debug)]
pub(super) enum Node {
    /// 固定の文字列か参照だけの選択。枝が1つのときも使う。
    Spans(Vec<Leaf>),
    /// 正規表現。空の範囲にも一致しうる。
    Regex(RegexId),
    /// 組み込みの文字クラスと、その繰り返し。`{1,1}` と書いたものは、これを `Repeat` で包み、繰り返しのないものと区別する。
    Class { class: EntryId, repeat: Repeat },
    /// 並び。
    Sequence(Vec<Node>),
    /// 選択。書いた順に並ぶ。
    Choice(Vec<Node>),
    /// 繰り返し。中に `Repeat` か `Regex` があれば `nested` が真になる。
    Repeat {
        node: Box<Node>,
        repeat: Repeat,
        nested: bool,
    },
    /// ラベルを付けた部品。`Repeat` の中と、条件の値の中には現れない。
    Labelled { label: Name, node: Box<Node> },
}

/// 始まりと終わりの組の一覧で扱う部品。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Leaf {
    Text(TextId),
    Reference(ReferenceId),
}

/// 照合の木の中の参照。
#[derive(PartialEq, Debug)]
pub(super) struct Reference {
    /// 領域に一致させる定義。`None` は何にも一致しない。
    pub target: Option<EntryId>,
    /// 属性の条件。
    pub filter: Vec<AttributeTest>,
}

/// 照合の木に変えた定義。
#[derive(PartialEq, Debug)]
pub(super) struct Translated {
    /// この定義の文字列と正規表現に当てはめる `fold`。
    pub folds: Folds,
    /// マッチ。
    pub pattern: Node,
    /// 条件の値。`Definition::conditions` と同じ順で、部品を値に持たない条件では `None`。
    pub values: Vec<Option<Node>>,
    /// マッチと条件の値の中の参照。
    pub references: Vec<Reference>,
}

/// すべての定義の木が使う文字列と正規表現を集める。
///
/// 印付きの文字の番号がそろうまで索引を作れないので、すべての定義を `translate` に渡してから `finish` を呼ぶ。
#[derive(Default)]
pub(super) struct Collector {
    texts: Vec<(String, StreamKey)>,
    /// `texts` の逆引き。同じ文字列が多いと、索引を作る時間がその数の2乗になるので、1つにまとめる。
    text_ids: HashMap<(String, StreamKey), TextId>,
    regexes: Vec<(String, Folds)>,
    marked: MarkedChars,
}

/// すべての定義の木が使う索引と、本文から作る流れの鍵。
pub(super) struct Parts {
    pub literals: Literals,
    pub regexes: Vec<Regex>,
    pub marked: MarkedChars,
    pub keys: HashSet<StreamKey>,
}

impl Collector {
    /// 定義1つを照合の木に変える。`at` は、評価できる定義の番号にする。
    ///
    /// 引用＋文脈の定義と、マッチが空の定義は、変えずに `None` を返す。
    pub fn translate(&mut self, list: &DefinitionList, at: EntryId) -> Option<Translated> {
        let entry = &list.entries[at.0 as usize];
        let definition = &entry.definition.definition;
        let pattern = definition.pattern.as_ref()?;
        // 引用＋文脈は、マッチのただ1つの部品としてだけ書ける。
        if let Atom::Quote { .. } = pattern.branches[0].items[0].atom {
            return None;
        }
        let has = |fold| definition.conditions.contains(&Condition::Fold(fold));
        let folds = Folds {
            case: has(Fold::Case),
            kana: has(Fold::Kana),
        };
        let mut translation = Translation {
            list,
            collector: self,
            key: (folds, has(Fold::LongVowel)),
            used: entry.references.iter(),
            references: Vec::new(),
        };
        let pattern = translation.pattern(pattern);
        let conditions = definition.conditions.iter();
        let values = conditions
            .map(|condition| Some(translation.atom(condition.atom()?)))
            .collect();
        Some(Translated {
            folds,
            pattern,
            values,
            references: translation.references,
        })
    }

    /// 集めた文字列と正規表現の索引を作る。
    ///
    /// `oversized_regexes` が1つでも返した定義を `translate` に渡していれば panic する。
    pub fn finish(self) -> Parts {
        let Self {
            texts,
            regexes,
            marked,
            ..
        } = self;
        let text_keys = texts.iter().map(|&(_, key)| key);
        let plain_keys = text_keys
            .clone()
            .map(|(folds, _)| folds)
            .chain(regexes.iter().map(|&(_, folds)| folds))
            .map(|folds| (folds, false));
        let keys = text_keys.chain(plain_keys).collect();
        let regexes = regexes
            .iter()
            .map(|(source, folds)| Regex::new(source, *folds, &marked).expect("大きさの上限以下"))
            .collect();
        Parts {
            literals: Literals::new(&texts, &marked),
            regexes,
            marked,
            keys,
        }
    }
}

/// 1つの定義を変えている途中の状態。
struct Translation<'a> {
    list: &'a DefinitionList,
    collector: &'a mut Collector,
    key: StreamKey,
    /// まだ木に現れていない参照の指す先。
    used: slice::Iter<'a, Resolved>,
    references: Vec<Reference>,
}

const ONCE: Repeat = Repeat {
    min: 1,
    max: Some(1),
};

impl Translation<'_> {
    fn pattern(&mut self, pattern: &Pattern) -> Node {
        let mut branches = Vec::new();
        for sequence in &pattern.branches {
            let items = sequence.items.iter().map(|item| self.item(item)).collect();
            match (branches.last_mut(), one_or(items, Node::Sequence)) {
                (Some(Node::Spans(leaves)), Node::Spans(more)) => leaves.extend(more),
                (_, branch) => branches.push(branch),
            }
        }
        one_or(branches, Node::Choice)
    }

    fn item(&mut self, item: &Item) -> Node {
        let mut node = self.atom(&item.atom);
        if let Some(repeat) = item.repeat {
            node = match node {
                Node::Class {
                    class,
                    repeat: ONCE,
                } if repeat != ONCE => Node::Class { class, repeat },
                node => Node::Repeat {
                    nested: has_repeat_or_regex(&node),
                    node: Box::new(node),
                    repeat,
                },
            };
        }
        match &item.label {
            Some(label) => Node::Labelled {
                label: label.clone(),
                node: Box::new(node),
            },
            None => node,
        }
    }

    fn atom(&mut self, atom: &Atom) -> Node {
        let (folds, _) = self.key;
        match atom {
            Atom::Text(text) => {
                let Collector {
                    texts,
                    text_ids,
                    marked,
                    ..
                } = &mut *self.collector;
                let text = (text.clone(), self.key);
                let id = *text_ids.entry(text).or_insert_with_key(|text| {
                    marked.assign(&UnitText::new(&text.0), folds);
                    texts.push(text.clone());
                    TextId(texts.len() as u32 - 1)
                });
                Node::Spans(vec![Leaf::Text(id)])
            }
            Atom::Regex(source) => {
                let Collector {
                    regexes, marked, ..
                } = &mut *self.collector;
                regex::assign_marked(source, folds, marked);
                regexes.push((source.clone(), folds));
                Node::Regex(RegexId(regexes.len() as u32 - 1))
            }
            Atom::Reference { name, filter } => self.reference(name, filter),
            Atom::Group(pattern) => self.pattern(pattern),
            Atom::Quote { .. } => unreachable!("引用＋文脈の定義は変えない"),
        }
    }

    fn reference(&mut self, name: &Name, filter: &[AttributeTest]) -> Node {
        let used = self.used.next().expect("参照ごとに指す先がある");
        assert_eq!(used.name, *name, "参照の順が違う");
        let target = match used.target {
            Target::Entry(class) if is_class(&self.list.entries[class.0 as usize]) => {
                if filter.is_empty() {
                    return Node::Class {
                        class,
                        repeat: ONCE,
                    };
                }
                // 組み込みの文字クラスは情報を持たないので、どの属性の条件も満たさない。
                None
            }
            Target::Entry(target) => Some(target),
            Target::Nothing | Target::BuiltinWithoutBody | Target::Undefined => None,
        };
        self.references.push(Reference {
            target,
            filter: filter.to_vec(),
        });
        let id = ReferenceId(self.references.len() as u32 - 1);
        Node::Spans(vec![Leaf::Reference(id)])
    }
}

fn one_or(mut nodes: Vec<Node>, many: fn(Vec<Node>) -> Node) -> Node {
    if nodes.len() == 1 {
        nodes.remove(0)
    } else {
        many(nodes)
    }
}

fn has_repeat_or_regex(node: &Node) -> bool {
    match node {
        Node::Repeat { .. } | Node::Regex(_) => true,
        Node::Sequence(nodes) | Node::Choice(nodes) => nodes.iter().any(has_repeat_or_regex),
        Node::Labelled { node, .. } => has_repeat_or_regex(node),
        Node::Spans(_) | Node::Class { .. } => false,
    }
}

/// マッチと条件の値に直接書いた、大きさの上限を超える正規表現。書いた順。
pub(super) fn oversized_regexes(definition: &Definition) -> Vec<&str> {
    let mut found = Vec::new();
    if let Some(pattern) = &definition.pattern {
        collect_oversized(pattern, &mut found);
    }
    for atom in definition.conditions.iter().filter_map(Condition::atom) {
        collect_oversized_atom(atom, &mut found);
    }
    found
}

fn collect_oversized<'a>(pattern: &'a Pattern, found: &mut Vec<&'a str>) {
    for item in pattern.branches.iter().flat_map(|branch| &branch.items) {
        collect_oversized_atom(&item.atom, found);
    }
}

fn collect_oversized_atom<'a>(atom: &'a Atom, found: &mut Vec<&'a str>) {
    match atom {
        Atom::Regex(source) if regex::is_oversized(source) => found.push(source),
        Atom::Group(pattern) => collect_oversized(pattern, found),
        Atom::Regex(_) | Atom::Text(_) | Atom::Reference { .. } | Atom::Quote { .. } => {}
    }
}

/// 組み込みの層の文字クラスか。定義し直したものは、普通の定義として扱う。
pub(super) fn is_class(entry: &Entry) -> bool {
    const CLASSES: [&str; 9] = [
        "kanji", "hiragana", "katakana", "alpha", "digit", "alnum", "punct", "space", "any",
    ];
    entry.kind == LayerKind::Builtin && CLASSES.contains(&entry.definition.definition.name.as_str())
}

impl Parts {
    /// 本文の中の、文字クラスに当たる1文字の番号の集合。
    ///
    /// `class` は、`is_class` の定義を変えたものにする。`texts` は、同じ本文の `Literals::scan` の結果である。
    pub fn class_units(
        &self,
        class: &Translated,
        units: &UnitText<'_>,
        streams: &HashMap<StreamKey, Stream>,
        texts: &[Vec<(u32, u32)>],
    ) -> PositionSet {
        match &class.pattern {
            // どの一致も1文字なので、一致の始まりが、当たる1文字の番号になる。
            Node::Regex(id) => self.regexes[id.0 as usize].starts(&streams[&(class.folds, false)]),
            Node::Spans(leaves) => {
                let mut set = PositionSet::new(units.len() as u32);
                for leaf in leaves {
                    if let Leaf::Text(id) = leaf {
                        let ranges = &texts[id.0 as usize];
                        ranges.iter().for_each(|&(start, _)| set.insert(start));
                    }
                }
                set
            }
            other => unreachable!("文字クラスのマッチは、正規表現か文字列の選択だけ：{other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::{entry_id, load};
    use super::*;

    const CASE: Folds = Folds {
        case: true,
        kana: false,
    };
    const KANA: Folds = Folds {
        case: false,
        kana: true,
    };

    struct One {
        list: std::sync::Arc<DefinitionList>,
        collector: Collector,
        translated: Translated,
    }

    impl One {
        /// `rules` の `x` の有効な定義だけを変える。
        fn new(rules: &str) -> Self {
            let (list, _) = load(&[rules], "");
            let mut collector = Collector::default();
            let translated = collector.translate(&list, entry_id(&list, "x")).unwrap();
            Self {
                list,
                collector,
                translated,
            }
        }

        fn pattern(&self) -> String {
            self.show(&self.translated.pattern)
        }

        fn values(&self) -> Vec<Option<String>> {
            let values = self.translated.values.iter();
            values
                .map(|value| value.as_ref().map(|node| self.show(node)))
                .collect()
        }

        /// 木を1行で書く。`Spans` は `[]`、並びは `()`、選択は `<>`、入れ子の繰り返しは `{{}}` で囲む。
        fn show(&self, node: &Node) -> String {
            let all = |nodes: &[Node], by: &str| {
                let nodes: Vec<_> = nodes.iter().map(|node| self.show(node)).collect();
                nodes.join(by)
            };
            let times = |repeat: Repeat| {
                let max = repeat.max.map_or(String::new(), |max| max.to_string());
                format!("{{{},{max}}}", repeat.min)
            };
            match node {
                Node::Spans(leaves) => {
                    let leaves = leaves.iter().map(|leaf| match leaf {
                        Leaf::Text(id) => self.collector.texts[id.0 as usize].0.clone(),
                        Leaf::Reference(id) => self.target(*id),
                    });
                    format!("[{}]", leaves.collect::<Vec<_>>().join("|"))
                }
                Node::Regex(id) => format!("/{}/", self.collector.regexes[id.0 as usize].0),
                Node::Class { class, repeat } => {
                    let times = if *repeat == ONCE {
                        String::new()
                    } else {
                        times(*repeat)
                    };
                    format!("{}{times}", self.name(*class))
                }
                Node::Sequence(nodes) => format!("({})", all(nodes, " ")),
                Node::Choice(nodes) => format!("<{}>", all(nodes, "|")),
                Node::Repeat {
                    node,
                    repeat,
                    nested,
                } => {
                    let (node, times) = (self.show(node), times(*repeat));
                    if *nested {
                        format!("{node}{{{times}}}")
                    } else {
                        format!("{node}{times}")
                    }
                }
                Node::Labelled { label, node } => {
                    format!("{}${}", self.show(node), label.as_str())
                }
            }
        }

        fn target(&self, id: ReferenceId) -> String {
            let reference = &self.translated.references[id.0 as usize];
            let name = reference
                .target
                .map_or("@なし".to_owned(), |id| format!("@{}", self.name(id)));
            let filter = reference.filter.iter().map(|test| test.name.as_str());
            filter.fold(name, |name, test| format!("{name}[{test}]"))
        }

        /// 定義名と、書かれた行。組み込みの定義では名前だけ。
        fn name(&self, id: EntryId) -> String {
            let entry = &self.list.entries[id.0 as usize];
            let name = entry.definition.definition.name.as_str();
            match entry.kind {
                LayerKind::Builtin => name.to_owned(),
                _ => format!("{name}.{}", entry.origin.line),
            }
        }
    }

    #[track_caller]
    fn assert_pattern(pattern: &str, expected: &str) {
        let one = One::new(&format!("a : \"a\" :\nb : \"b\" :\nx : {pattern} :\n"));
        assert_eq!(one.pattern(), expected, "{pattern}");
    }

    #[test]
    fn each_kind_of_part_has_its_node() {
        for (pattern, expected) in [
            (r#""岡本""#, "[岡本]"),
            ("/a+/", "/a+/"),
            ("a", "[@a.1]"),
            (r#"a[分類="敵"]"#, "[@a.1[分類]]"),
            ("kanji", "kanji"),
            ("kanji{1,}", "kanji{1,}"),
            ("any{0,3}", "any{0,3}"),
            (r#"a any{0,3} "様""#, "([@a.1] any{0,3} [様])"),
            (r#""岡本" | a | "魔王""#, "[岡本|@a.1|魔王]"),
            (r#"/a/ | "c" "d" | kanji"#, "</a/|([c] [d])|kanji>"),
            ("a{1,3}$p", "[@a.1]{1,3}$p"),
            (r#"("c" a){2,}"#, "([c] [@a.1]){2,}"),
            (r#"("c"$p | a) b$q"#, "(<[c]$p|[@a.1]> [@b.2]$q)"),
        ] {
            assert_pattern(pattern, expected);
        }
    }

    #[test]
    fn equal_texts_share_a_number_unless_their_keys_differ() {
        let rules = "a : \"様\" | \"殿\" :\nb : a \"様\" in=\"様\" :\nc : \"様\" fold=case :";
        let (list, _) = load(&[rules], "");
        let mut collector = Collector::default();
        for name in ["a", "b", "c"] {
            collector.translate(&list, entry_id(&list, name)).unwrap();
        }
        let texts = collector.texts.iter();
        let texts: Vec<_> = texts.map(|(text, key)| (text.as_str(), *key)).collect();
        let exact = (Folds::default(), false);
        assert_eq!(texts, [("様", exact), ("殿", exact), ("様", (CASE, false))]);
    }

    #[test]
    fn redundant_parentheses_are_removed() {
        for (pattern, expected) in [
            ("((a))", "[@a.1]"),
            ("((a)$p)", "[@a.1]$p"),
            ("(kanji){2,2}", "kanji{2,2}"),
            ("((a){1,2})", "[@a.1]{1,2}"),
            (r#"("c") ("d")"#, "([c] [d])"),
            (r#"("c" | a) | (("d"))"#, "[c|@a.1|d]"),
        ] {
            assert_pattern(pattern, expected);
        }
    }

    #[test]
    fn only_neighboring_branches_are_put_together() {
        assert_pattern(
            r#""c" | a | /x/ | b | ("d" | "e")"#,
            "<[c|@a.1]|/x/|[@b.2|d|e]>",
        );
        assert_pattern(r#""c" | a$p | "d""#, "<[c]|[@a.1]$p|[d]>");
        assert_pattern(r#""c" | a{1,1} | "d""#, "<[c]|[@a.1]{1,1}|[d]>");
    }

    #[test]
    fn a_part_repeated_exactly_once_differs_from_a_part_without_repetition() {
        assert_pattern("a{1,1}", "[@a.1]{1,1}");
        assert_pattern("digit{1,1}", "digit{1,1}");
        let one = One::new("x : digit{1,1} :");
        assert!(matches!(one.translated.pattern, Node::Repeat { .. }));
        let one = One::new("x : digit :");
        assert!(matches!(one.translated.pattern, Node::Class { .. }));
    }

    #[test]
    fn a_repetition_around_another_or_a_regex_is_marked() {
        for (pattern, expected) in [
            ("(a{1,2}){2,}", "[@a.1]{1,2}{{2,}}"),
            (
                r#"((a "b"{0,1}){1,} | "c"){3,3}"#,
                "<([@a.1] [b]{0,1}){{1,}}|[c]>{{3,3}}",
            ),
            ("(a{1,2} b) a{1,2}", "(([@a.1]{1,2} [@b.2]) [@a.1]{1,2})"),
            ("(/a+/){1,}", "/a+/{{1,}}"),
            ("(a /b/){1,}", "([@a.1] /b/){{1,}}"),
            // 文字クラスの終わりは、始まりがいくつあっても、本文の1回の走査で求まる。
            ("(kanji{1,} a){1,}", "(kanji{1,} [@a.1]){1,}"),
        ] {
            assert_pattern(pattern, expected);
        }
    }

    #[test]
    fn the_deepest_nesting_is_translated() {
        let nested = |suffix: &str| format!("{}a{}", "(".repeat(250), suffix.repeat(250));
        assert_pattern(&nested(")"), "[@a.1]");
        let expected = format!("[@a.1]{{1,2}}{}", "{{1,2}}".repeat(249));
        assert_pattern(&nested("){1,2}"), &expected);
    }

    #[test]
    fn references_in_match_conditions_and_inheritance_get_their_own_targets() {
        let one = One::new(
            "a : \"a\" :\n\
             b : \"b\" :\n\
             x : \"旧\" : 分類=\"人\"\n\
             消す : \"c\" :\n\
             消す : :\n\
             x : a$p (b[読み] | kanji{1,} 消す) x length=1.. in=(x | /c/ b) not-has=a \
             start=paragraph after=消す : x 読み=\"え\"\n",
        );
        assert_eq!(
            one.pattern(),
            "([@a.1]$p <[@b.2[読み]]|(kanji{1,} [@なし])> [@x.3])"
        );
        assert_eq!(
            one.values(),
            [
                None,
                Some("<[@x.3]|(/c/ [@b.2])>".to_owned()),
                Some("[@a.1]".to_owned()),
                None,
                Some("[@なし]".to_owned()),
            ]
        );
    }

    #[test]
    fn only_the_builtin_definition_is_a_class() {
        let one = One::new("digit : digit | \"〇\" :\nx : digit{4,4} kanji :\n");
        assert_eq!(one.pattern(), "([@digit.1]{4,4} kanji)");

        let (list, _) = load(&["digit : digit | \"〇\" :\n"], "");
        let id = entry_id(&list, "digit");
        assert!(!is_class(&list.entries[id.0 as usize]));
        let translated = Collector::default().translate(&list, id).unwrap();
        let Node::Choice(branches) = &translated.pattern else {
            panic!("{translated:?}");
        };
        let class = list.entries[id.0 as usize].previous.unwrap();
        let repeat = ONCE;
        assert_eq!(branches[0], Node::Class { class, repeat });
    }

    #[test]
    fn a_class_with_an_attribute_condition_matches_nothing() {
        assert_pattern("kanji[分類]", "[@なし[分類]]");
        assert_pattern("(kanji[分類]){2,3}", "[@なし[分類]]{2,3}");
    }

    #[test]
    fn folds_apply_to_own_parts_and_not_to_references() {
        let (list, _) = load(
            &["a : \"a\" /b/ :\n\
               x : \"c\" /d/ a fold=case fold=long-vowel in=(\"e\" /f/) :\n\
               y : /g/ fold=kana fold=long-vowel :\n"],
            "",
        );
        let mut collector = Collector::default();
        for (name, folds) in [("a", Folds::default()), ("x", CASE), ("y", KANA)] {
            let translated = collector.translate(&list, entry_id(&list, name)).unwrap();
            assert_eq!(translated.folds, folds, "{name}");
        }
        let texts = collector.texts.iter().map(|(text, key)| (&text[..], *key));
        assert_eq!(
            texts.collect::<Vec<_>>(),
            [
                ("a", (Folds::default(), false)),
                ("c", (CASE, true)),
                ("e", (CASE, true)),
            ]
        );
        let regexes = collector
            .regexes
            .iter()
            .map(|(text, key)| (&text[..], *key));
        assert_eq!(
            regexes.collect::<Vec<_>>(),
            [
                ("b", Folds::default()),
                ("d", CASE),
                ("f", CASE),
                ("g", KANA),
            ]
        );
        assert_eq!(
            collector.finish().keys,
            HashSet::from([
                (Folds::default(), false),
                (CASE, false),
                (CASE, true),
                (KANA, false),
            ])
        );
    }

    #[test]
    fn a_quote_is_left_untranslated() {
        let (list, _) = load(
            &["a : \"a\" :\nx : <\"前\" \"葛\" \"後\"> in=(\"b\" /c/ a) :\n"],
            "",
        );
        let mut collector = Collector::default();
        assert_eq!(collector.translate(&list, entry_id(&list, "x")), None);
        assert!(collector.texts.is_empty() && collector.regexes.is_empty());
    }

    #[test]
    fn a_marked_char_written_in_a_later_definition_does_not_break_earlier_ones() {
        let body = "葛葛\u{E0100}葛\u{E0101}e\u{301}";
        let (list, _) = load(
            &["x : \"葛\" | \"葛\u{E0100}\" :\n\
               y : /葛\u{E0101}/ in=\"E\u{301}\" fold=case :\n"],
            "",
        );
        let mut collector = Collector::default();
        for name in ["x", "y"] {
            collector.translate(&list, entry_id(&list, name)).unwrap();
        }
        let parts = collector.finish();
        let units = UnitText::new(body);
        let streams = streams(&parts, &units);
        assert_eq!(
            parts.literals.scan(&units, &streams),
            [[(0, 1)], [(1, 2)], [(3, 4)]]
        );
        let starts = parts.regexes[0].starts(&streams[&(CASE, false)]);
        assert_eq!(starts.iter().collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn oversized_regexes_are_listed_from_the_match_and_the_conditions() {
        let (list, _) = load(
            &[
                "x : /a{1,1000}/ (/b{1,1001}/ | \"c\"){1,2} length=1.. in=(/d/ (/e{500}f{501}/)) \
               not-in=/葛\u{E0100}{1001}/ :\n",
            ],
            "",
        );
        let entry = &list.entries[entry_id(&list, "x").0 as usize];
        assert_eq!(
            oversized_regexes(&entry.definition.definition),
            ["b{1,1001}", "e{500}f{501}", "葛\u{E0100}{1001}"]
        );
    }

    fn streams(parts: &Parts, units: &UnitText<'_>) -> HashMap<StreamKey, Stream> {
        let keys = parts.keys.iter();
        keys.map(|&(folds, long_vowel)| {
            let stream = Stream::new(units, folds, long_vowel, &parts.marked);
            ((folds, long_vowel), stream)
        })
        .collect()
    }

    /// 文字クラスごとの、本文の中で当たる1文字を並べたもの。
    fn classes(body: &str) -> Vec<(String, Vec<&str>)> {
        // 定義に書いた印付きの文字も、書いていないものと同じに扱う。
        let (list, _) = load(&["x : \"葛\u{E0100}1\u{20E3}\" :\n"], "");
        let mut collector = Collector::default();
        collector.translate(&list, entry_id(&list, "x")).unwrap();
        let classes: Vec<_> = list
            .entries
            .iter()
            .zip(0..)
            .filter(|(entry, _)| is_class(entry))
            .map(|(entry, at)| {
                let name = entry.definition.definition.name.as_str().to_owned();
                (name, collector.translate(&list, EntryId(at)).unwrap())
            })
            .collect();
        let parts = collector.finish();
        let units = UnitText::new(body);
        let streams = streams(&parts, &units);
        let texts = parts.literals.scan(&units, &streams);
        let hits = |class| {
            let set = parts.class_units(class, &units, &streams, &texts);
            let spans = set.iter().map(|at| units.span(at..at + 1));
            spans.map(|span| &body[span.start..span.end]).collect()
        };
        let hits = classes
            .iter()
            .map(|(name, class)| (name.clone(), hits(class)));
        hits.collect()
    }

    #[test]
    fn class_edges_follow_the_table() {
        let table: [(&str, &[&str], &[&str]); 9] = [
            (
                "kanji",
                &[
                    "一",
                    "龠",
                    "々",
                    "〇",
                    "〻",
                    "𠮷",
                    "葛\u{E0100}",
                    "葛\u{E0101}",
                ],
                &["〆", "ヶ", "①", "㍿", "あ\u{E0100}", "\u{E0100}"],
            ),
            (
                "hiragana",
                &["ぁ", "ゖ", "ゝ", "ゟ", "か\u{3099}", "あ\u{301}"],
                &["ー", "ア", "゛", "゠"],
            ),
            (
                "katakana",
                &[
                    "ァ",
                    "ヺ",
                    "ヽ",
                    "ヿ",
                    "ㇰ",
                    "ー",
                    "ｰ",
                    "ｦ",
                    "ﾝ",
                    "ｶﾞ",
                    "ア\u{301}",
                ],
                &["・", "･", "ﾞ", "゛", "あ", "ー\u{301}"],
            ),
            (
                "alpha",
                &["A", "Z", "a", "z", "Ａ", "Ｚ", "ａ", "ｚ"],
                &[
                    "@", "[", "`", "{", "＠", "［", "｀", "｛", "é", "a\u{301}", "Α", "1",
                ],
            ),
            (
                "digit",
                &["0", "9", "０", "９"],
                &[
                    "/",
                    ":",
                    "／",
                    "：",
                    "①",
                    "٣",
                    "一",
                    "1\u{20E3}",
                    "2\u{20E3}",
                ],
            ),
            (
                "alnum",
                &["0", "9", "A", "Z", "a", "z", "０", "９", "Ａ", "ｚ"],
                &["_", "あ", "①", "a\u{301}", "1\u{20E3}", "2\u{20E3}"],
            ),
            (
                "punct",
                &[
                    "!",
                    "?",
                    ".",
                    "。",
                    "｡",
                    "、",
                    "「",
                    "｢",
                    "・",
                    "･",
                    "…",
                    "—",
                    "～",
                    "_",
                    "。\u{301}",
                ],
                &["~", "+", "$", "＋", "☆", "ー", "～\u{301}", "a"],
            ),
            (
                "space",
                &[" ", "　", "\t", "\n"],
                &["\r", "\u{A0}", "\u{2003}", " \u{301}", "a"],
            ),
            (
                "any",
                &[
                    "a",
                    "\n",
                    " ",
                    "葛\u{E0100}",
                    "葛",
                    "\u{301}",
                    "\u{100000}",
                    "\u{10FFFF}",
                    "\u{FFFC}",
                ],
                &[],
            ),
        ];
        for (name, hits, misses) in table {
            for (body, expected) in hits
                .iter()
                .map(|c| (c, true))
                .chain(misses.iter().map(|c| (c, false)))
            {
                let found = classes(body);
                let (_, found) = found.iter().find(|(class, _)| class == name).unwrap();
                assert_eq!(!found.is_empty(), expected, "{name} {body:?}");
            }
        }
    }

    #[test]
    fn only_any_matches_the_object_symbol() {
        let body = "\u{FFFC}\u{FFFC}\u{301}";
        let hits = classes(body);
        assert_eq!(hits.len(), 9);
        for (name, hits) in hits {
            let expected: &[&str] = if name == "any" {
                &["\u{FFFC}", "\u{FFFC}\u{301}"]
            } else {
                &[]
            };
            assert_eq!(hits, expected, "{name}");
        }
    }

    #[test]
    fn a_class_set_has_every_unit_of_the_class_in_order() {
        let hits = classes("第１2章 岡本\u{FFFC}はＡI。\n");
        let expected: [(&str, &[&str]); 9] = [
            ("kanji", &["第", "章", "岡", "本"]),
            ("hiragana", &["は"]),
            ("katakana", &[]),
            ("alpha", &["Ａ", "I"]),
            ("digit", &["１", "2"]),
            ("alnum", &["１", "2", "Ａ", "I"]),
            ("punct", &["。"]),
            ("space", &[" ", "\n"]),
            (
                "any",
                &[
                    "第", "１", "2", "章", " ", "岡", "本", "\u{FFFC}", "は", "Ａ", "I", "。", "\n",
                ],
            ),
        ];
        let expected = expected.map(|(name, hits)| (name.to_owned(), hits.to_vec()));
        assert_eq!(hits, expected);
        assert!(classes("").iter().all(|(_, hits)| hits.is_empty()));
    }
}
