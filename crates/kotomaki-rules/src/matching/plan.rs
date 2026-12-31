//! 定義を評価する順と、未評価の定義を決める。

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::builtin::{PLACEHOLDER, native};
use crate::model::{
    Atom, Condition, Definition, EndEdge, Fold, Item, Name, NameRole, Sequence, StartEdge,
};
use crate::overlay::{DefinitionList, Entry, EntryId, EntryState, LayerKind, Target};

use super::pattern::oversized_regexes;

/// 未評価の定義。
#[derive(Clone, PartialEq, Debug)]
pub struct Unevaluated {
    /// 未評価の定義。
    pub entry: EntryId,
    /// もとの原因を持つ定義。自分のこともある。
    pub origin: EntryId,
    /// もとの原因。
    pub causes: Vec<Cause>,
}

/// 評価できない原因。
#[derive(Clone, PartialEq, Debug)]
pub enum Cause {
    /// まだ評価できない条件。`fold=variant`、`start=bunsetsu`、`scope` など。
    Condition(Condition),
    /// 引用＋文脈。
    Quote,
    /// 中身のない組み込みの名前への参照。
    BuiltinWithoutBody(Name),
    /// 文の区切りを使う定義の循環。
    SentenceCycle,
    /// 大きさの上限を超える正規表現。
    RegexTooLarge(String),
    /// 文の区切りに使う定義に、誤りがある。
    InvalidDefinition,
}

/// 定義の一覧から決めた、評価の順と未評価の定義。
#[derive(PartialEq, Debug)]
pub(super) struct Plan {
    /// 評価する定義。参照される側が先になる。参照のためだけに使う、定義し直される前の定義も含む。
    pub order: Vec<EntryId>,
    /// 未評価の定義。一覧の番号の順。
    pub unevaluated: Vec<Unevaluated>,
    /// 文の区切りに使う `sentence_end`。無効にされていれば `None`。
    pub sentence_end: Option<EntryId>,
    /// 文の区切りに使う `bracket`。無効にされていれば `None`。
    pub bracket: Option<EntryId>,
}

/// 有効な定義からマッチと条件の参照をたどり、評価の順と、未評価の定義を決める。
///
/// `Entry::evaluable` が偽の定義は、どちらにも入れない。
pub(super) fn plan(list: &DefinitionList) -> Plan {
    let sentence_parts = [SENTENCE_END, BRACKET].map(|name| (name, last_definition(list, name)));
    let mut nodes = collect(list, &sentence_parts);
    let mut users = vec![Vec::new(); nodes.len()];
    for (at, node) in nodes.iter().enumerate() {
        for &used in &node.uses {
            users[used].push(at);
        }
    }

    let mut waiting: Vec<_> = nodes.iter().map(|node| node.uses.len()).collect();
    let mut ready: BinaryHeap<_> = (0..nodes.len())
        .filter(|&at| nodes[at].collected && waiting[at] == 0)
        .map(Reverse)
        .collect();
    let mut order = Vec::new();
    let mut origins: Vec<Option<usize>> = vec![None; nodes.len()];
    while let Some(Reverse(at)) = ready.pop() {
        let node = &nodes[at];
        origins[at] = if node.causes.is_empty() {
            node.uses.iter().find_map(|&used| origins[used])
        } else {
            Some(at)
        };
        if origins[at].is_none() {
            order.push(EntryId(at as u32));
        }
        for &user in &users[at] {
            waiting[user] -= 1;
            if waiting[user] == 0 {
                ready.push(Reverse(user));
            }
        }
    }

    // 参照だけの循環は `evaluable` が偽なので、残る循環は、文の区切りを使う定義から `sentence_end` か `bracket` へ進む。
    // その定義は両方に依存するので、循環が2つあれば互いにたどれ、1つの循環とみなせる。
    for (_, target) in &sentence_parts {
        let Target::Entry(EntryId(part)) = *target else {
            continue;
        };
        let users = reachable(part as usize, nodes.len(), |at| &users[at]);
        if !users[part as usize] {
            continue;
        }
        let used = reachable(part as usize, nodes.len(), |at| &nodes[at].uses);
        let first = (0..nodes.len()).find(|&at| users[at] && used[at]);
        for at in (0..nodes.len()).filter(|&at| users[at]) {
            if used[at] {
                origins[at] = Some(at);
                nodes[at].causes.insert(0, Cause::SentenceCycle);
            } else {
                origins[at] = first;
            }
        }
        break;
    }

    let entries = list.entries.iter().zip(&origins).enumerate();
    let unevaluated = entries
        .filter(|(_, (entry, _))| entry.state == EntryState::Effective)
        .filter_map(|(at, (_, &origin))| {
            let origin = origin?;
            Some(Unevaluated {
                entry: EntryId(at as u32),
                origin: EntryId(origin as u32),
                causes: nodes[origin].causes.clone(),
            })
        })
        .collect();
    let [sentence_end, bracket] = sentence_parts.map(|(_, target)| match target {
        Target::Entry(at) => Some(at),
        Target::Nothing | Target::BuiltinWithoutBody | Target::Undefined => None,
    });
    Plan {
        order,
        unevaluated,
        sentence_end,
        bracket,
    }
}

const SENTENCE_END: &str = "sentence_end";
const BRACKET: &str = "bracket";

/// 依存のグラフの中の定義。
#[derive(Clone, Default)]
struct Node {
    /// 評価する定義か、その部品か。偽なら、ほかの欄は空である。
    collected: bool,
    /// 先に評価する定義の番号。マッチ、条件、文の区切りの順。
    uses: Vec<usize>,
    /// この定義そのものにある原因。
    causes: Vec<Cause>,
}

/// 有効な定義と、そこからマッチと条件の参照でたどれる定義。番号は一覧と同じ。
fn collect(list: &DefinitionList, sentence_parts: &[(&str, Target)]) -> Vec<Node> {
    let mut nodes = vec![Node::default(); list.entries.len()];
    let is_root = |entry: &Entry| {
        entry.state == EntryState::Effective && entry.evaluable && !is_without_body(entry)
    };
    let mut pending: Vec<_> = (0..nodes.len())
        .filter(|&at| is_root(&list.entries[at]))
        .collect();
    while let Some(at) = pending.pop() {
        if !nodes[at].collected {
            nodes[at] = node(list, &list.entries[at], sentence_parts);
            pending.extend(&nodes[at].uses);
        }
    }
    nodes
}

fn node(list: &DefinitionList, entry: &Entry, sentence_parts: &[(&str, Target)]) -> Node {
    let definition = &entry.definition.definition;
    let conditions = definition.conditions.iter();
    let mut causes: Vec<_> = conditions
        .filter(|condition| !can_evaluate(condition))
        .map(|condition| Cause::Condition(condition.clone()))
        .collect();
    if is_quote(definition) {
        causes.push(Cause::Quote);
    }

    let explicit = entry.references.iter().filter_map(|used| match used.role {
        NameRole::Part | NameRole::Condition => Some((used.name.as_str(), used.target)),
        NameRole::Existence | NameRole::InheritContent => None,
    });
    let implicit = if uses_sentences(definition) {
        sentence_parts
    } else {
        &[]
    };
    let mut uses = Vec::new();
    let mut invalid = false;
    for (name, target) in explicit.chain(implicit.iter().copied()) {
        let without_body = match target {
            Target::Entry(EntryId(id)) => {
                let used = &list.entries[id as usize];
                let without_body = is_without_body(used);
                if !used.evaluable {
                    invalid = true;
                } else if !without_body {
                    uses.push(id as usize);
                }
                without_body
            }
            Target::BuiltinWithoutBody => true,
            Target::Nothing | Target::Undefined => false,
        };
        if without_body {
            let name = Name::new(name).expect("組み込みの定義の名前");
            let cause = Cause::BuiltinWithoutBody(name);
            if !causes.contains(&cause) {
                causes.push(cause);
            }
        }
    }

    let oversized = oversized_regexes(definition).into_iter();
    causes.extend(oversized.map(|source| Cause::RegexTooLarge(source.to_owned())));
    if invalid {
        causes.push(Cause::InvalidDefinition);
    }
    Node {
        collected: true,
        uses,
        causes,
    }
}

/// 名前の最後の定義。ほかの定義からの参照と同じ決め方をする。
fn last_definition(list: &DefinitionList, name: &str) -> Target {
    let named = |entry: &Entry| entry.definition.definition.name.as_str() == name;
    match list.entries.iter().rposition(named) {
        Some(at) if list.entries[at].state == EntryState::Disabling => Target::Nothing,
        Some(at) => Target::Entry(EntryId(at as u32)),
        None => Target::BuiltinWithoutBody,
    }
}

/// `start` から `edges` を1回以上たどって着く番号か。
fn reachable<'a>(start: usize, len: usize, edges: impl Fn(usize) -> &'a [usize]) -> Vec<bool> {
    let mut found = vec![false; len];
    let mut pending = vec![start];
    while let Some(at) = pending.pop() {
        for &to in edges(at) {
            if !found[to] {
                found[to] = true;
                pending.push(to);
            }
        }
    }
    found
}

/// 条件を1つのブロックの中で評価できるか。範囲を絞らない条件も真とする。
fn can_evaluate(condition: &Condition) -> bool {
    match condition {
        Condition::Fold(Fold::Case | Fold::Kana | Fold::LongVowel)
        | Condition::Boundary(_)
        | Condition::In(_)
        | Condition::NotIn(_)
        | Condition::Has(_)
        | Condition::NotHas(_)
        | Condition::Before(_)
        | Condition::NotBefore(_)
        | Condition::After(_)
        | Condition::NotAfter(_)
        | Condition::NotPrecededBy(_)
        | Condition::NotFollowedBy(_)
        | Condition::Start(StartEdge::Paragraph | StartEdge::Sentence)
        | Condition::End(EndEdge::Paragraph | EndEdge::Sentence)
        | Condition::Length(_)
        | Condition::Block(_)
        | Condition::Level(_)
        | Condition::Anchor(_)
        | Condition::Meta(_)
        | Condition::Group(_)
        | Condition::Expect(_) => true,
        // 引用＋文脈と組でだけ書けるので、原因は `Cause::Quote` が表す。
        Condition::Force(_) | Condition::Suppress(_) => true,
        Condition::Fold(Fold::Variant)
        | Condition::Start(StartEdge::Bunsetsu)
        | Condition::Scope(_)
        | Condition::Nth(_)
        | Condition::Count(_)
        | Condition::Interval(_)
        | Condition::BlockNth(_) => false,
    }
}

fn uses_sentences(definition: &Definition) -> bool {
    definition.conditions.iter().any(|condition| {
        matches!(
            condition,
            Condition::Start(StartEdge::Sentence) | Condition::End(EndEdge::Sentence)
        )
    })
}

/// マッチの全体が部品1つなら、その部品。
fn only_atom(definition: &Definition) -> Option<&Atom> {
    let [Sequence { items }] = definition.pattern.as_ref()?.branches.as_slice() else {
        return None;
    };
    match items.as_slice() {
        [
            Item {
                atom, repeat: None, ..
            },
        ] => Some(atom),
        _ => None,
    }
}

fn is_quote(definition: &Definition) -> bool {
    matches!(only_atom(definition), Some(Atom::Quote { .. }))
}

/// Rust の処理で評価する組み込みの定義か、まだ中身のない組み込みの定義か。
pub(super) fn is_placeholder(entry: &Entry) -> bool {
    entry.kind == LayerKind::Builtin
        && matches!(only_atom(&entry.definition.definition), Some(Atom::Regex(source)) if source == PLACEHOLDER)
}

fn is_without_body(entry: &Entry) -> bool {
    is_placeholder(entry) && native(entry.definition.definition.name.as_str()).is_none()
}

#[cfg(test)]
mod tests {
    use super::super::testing::{load, load_with_reports};
    use super::*;
    use crate::builtin::rule_file;
    use crate::model::{BUILTIN_NAMES, Fold, NumberRange, StartEdge};
    use crate::overlay::LayerKind;

    /// 定義名と行の番号。
    fn show(list: &DefinitionList, EntryId(at): EntryId) -> String {
        let entry = &list.entries[at as usize];
        let name = entry.definition.definition.name.as_str();
        match entry.kind {
            LayerKind::Builtin => name.to_owned(),
            LayerKind::Folder | LayerKind::Edition => format!("{name}@{}", entry.origin.line),
        }
    }

    fn order(list: &DefinitionList) -> Vec<String> {
        let order = plan(list).order;
        order.into_iter().map(|at| show(list, at)).collect()
    }

    /// 評価の順のうち、注釈ファイルに書いた定義。
    fn written(list: &DefinitionList) -> Vec<String> {
        let order = order(list).into_iter();
        order.filter(|name| name.contains('@')).collect()
    }

    /// 未評価の定義、もとの定義、原因。
    fn unevaluated(list: &DefinitionList) -> Vec<(String, String, Vec<Cause>)> {
        let found = plan(list).unevaluated.into_iter();
        found
            .map(|found| {
                let entry = show(list, found.entry);
                (entry, show(list, found.origin), found.causes)
            })
            .collect()
    }

    fn found(entry: &str, origin: &str, causes: &[Cause]) -> (String, String, Vec<Cause>) {
        (entry.to_owned(), origin.to_owned(), causes.to_vec())
    }

    fn condition(rules: &str) -> Cause {
        let (list, _) = load(&[&format!("x : \"x\" {rules} :")], "");
        let definition = &list.effective("x").unwrap().definition.definition;
        Cause::Condition(definition.conditions.last().unwrap().clone())
    }

    fn no_body(name: &str) -> Cause {
        Cause::BuiltinWithoutBody(Name::new(name).unwrap())
    }

    #[test]
    fn builtins_with_a_body_are_evaluated_and_those_without_are_in_neither_list() {
        let (list, _) = load(&[], "");
        let order = order(&list);
        assert_eq!(order.len(), 12);
        assert_eq!(order[..3], ["sentence_end", "bracket", "kanji"]);
        assert!(order.contains(&"body.block".to_owned()));
        assert_eq!(unevaluated(&list), []);
    }

    #[test]
    fn referenced_definitions_come_first_and_ties_follow_the_list() {
        let (list, _) = load(
            &["a : d :\nb : \"b\" in=c :\nc : a :\nd : \"d\" :\ne : \"e\" :"],
            "",
        );
        assert_eq!(written(&list), ["d@4", "a@1", "c@3", "b@2", "e@5"]);
        assert_eq!(unevaluated(&list), []);
    }

    #[test]
    fn shuffled_lines_give_the_same_chain_and_the_same_unevaluated_definitions() {
        let lines = [
            "a : \"a\" :",
            "b : a \"b\" :",
            "c : \"c\" in=b start=sentence :",
            "d : c | b :",
            "s : \"s\" scope=chapter :",
            "t : \"t\" not-in=s :",
            "u : t | d :",
        ];
        for shift in 0..lines.len() {
            for reverse in [false, true] {
                let mut lines = lines;
                lines.rotate_left(shift);
                if reverse {
                    lines.reverse();
                }
                let text = lines.join("\n");
                let (list, _) = load(&[&text], "");
                let name = |text: String| text.split('@').next().unwrap().to_owned();
                let order: Vec<_> = written(&list).into_iter().map(name).collect();
                assert_eq!(order, ["a", "b", "c", "d"], "{text}");
                let mut found: Vec<_> = unevaluated(&list)
                    .into_iter()
                    .map(|(entry, origin, causes)| (name(entry), name(origin), causes))
                    .collect();
                found.sort_by(|a, b| a.0.cmp(&b.0));
                let causes = [condition("scope=chapter")];
                let expected = ["s", "t", "u"].map(|entry| self::found(entry, "s", &causes));
                assert_eq!(found, expected, "{text}");
            }
        }
    }

    #[test]
    fn previous_definitions_are_evaluated_only_when_the_match_or_a_condition_refers_to_them() {
        let (list, _) = load(
            &["a : \"1\" : 種類=\"x\"\n\
               a : a | \"2\" :\n\
               a : \"3\" in=a :\n\
               b : \"4\" : 種類=\"y\"\n\
               b : \"5\" : b"],
            "",
        );
        assert_eq!(written(&list), ["a@1", "a@2", "a@3", "b@5"]);
        assert_eq!(unevaluated(&list), []);
    }

    #[test]
    fn disabled_names_are_not_evaluated_and_do_not_stop_their_users() {
        let (list, _) = load(
            &[
                "a : \"a\" :\na : :\nb : a | \"b\" :\nsentence_end : :\nbracket : :\nc : \"c\" start=sentence :",
            ],
            "",
        );
        assert_eq!(written(&list), ["b@3", "c@6"]);
        assert!(
            !order(&list)
                .iter()
                .any(|name| name == "sentence_end" || name == "bracket")
        );
        assert_eq!(unevaluated(&list), []);
    }

    #[test]
    fn each_condition_that_cannot_be_evaluated_yet_is_a_cause() {
        for rules in ["fold=variant", "start=bunsetsu", "scope=chapter"] {
            let (list, _) = load(&[&format!("x : \"x\" {rules} :")], "");
            assert_eq!(
                unevaluated(&list),
                [found("x@1", "x@1", &[condition(rules)])],
                "{rules}"
            );
            assert_eq!(written(&list), Vec::<String>::new(), "{rules}");
        }
        for rules in ["nth=1", "count=2..", "interval=..9", "block-nth=last"] {
            let rules = format!("scope=chapter {rules}");
            let (list, _) = load(&[&format!("x : \"x\" {rules} :")], "");
            let causes = [condition("scope=chapter"), condition(&rules)];
            assert_eq!(
                unevaluated(&list),
                [found("x@1", "x@1", &causes)],
                "{rules}"
            );
        }
    }

    #[test]
    fn every_other_condition_is_evaluated() {
        let (list, _) = load(
            &[
                "a : \"a\" fold=case fold=kana fold=long-vowel boundary=none length=1..2 group=term expect=match :\n\
               b : \"b\" in=a not-in=a has=a not-has=a before=a not-before=a after=a not-after=a :\n\
               c : \"c\" not-preceded-by=a not-followed-by=a start=paragraph end=paragraph :\n\
               d : \"d\" start=sentence end=sentence :\n\
               e : \"e\" block=heading level=1 anchor=\"i\" meta=[k=\"v\"] :",
            ],
            "",
        );
        assert_eq!(unevaluated(&list), []);
        assert_eq!(written(&list), ["a@1", "b@2", "c@3", "d@4", "e@5"]);
    }

    #[test]
    fn a_quotation_is_a_cause_and_names_in_its_effects_are_not_dependencies() {
        let (list, _) = load(
            &["a : \"a\" :\nq : <\"\" \"a\" \"b\"> suppress=a force=s :\ns : \"s\" scope=part :"],
            "",
        );
        let expected = [
            found("q@2", "q@2", &[Cause::Quote]),
            found("s@3", "s@3", &[condition("scope=part")]),
        ];
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["a@1"]);
    }

    #[test]
    fn a_reference_to_a_builtin_without_a_body_is_a_cause() {
        let (list, _) = load(
            &[
                "a : dialogue | body.attr | dialogue :\nb : \"b\" in=a :\nc : bracket | body.block :",
            ],
            "",
        );
        let causes = [no_body("dialogue"), no_body("body.attr")];
        let expected = ["a@1", "b@2"].map(|entry| found(entry, "a@1", &causes));
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["c@3"]);
    }

    #[test]
    fn a_redefined_builtin_has_a_body_unless_it_refers_to_the_one_without() {
        let (list, _) = load(
            &["dialogue : dialogue | \"x\" :\n\
               a : dialogue :\n\
               body.word : /[^\\s\\S]/ :\n\
               b : body.word :"],
            "",
        );
        let causes = [no_body("dialogue")];
        let expected = ["dialogue@1", "a@2"].map(|entry| found(entry, "dialogue@1", &causes));
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["body.word@3", "b@4"]);
    }

    #[test]
    fn a_list_without_the_builtin_layer_has_names_without_a_body() {
        let rules = "a : kanji :\nb : \"b\" end=sentence :\nc : \"c\" :";
        let (list, _, reports) = load_with_reports(None, &[rules], "");
        assert_eq!(reports, []);
        let expected = [
            found("a@1", "a@1", &[no_body("kanji")]),
            found("b@2", "b@2", &[no_body("sentence_end"), no_body("bracket")]),
        ];
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["c@3"]);
        assert_eq!(BUILTIN_NAMES.len() + 3, load(&[rules], "").0.entries.len());
    }

    #[test]
    fn an_oversized_regex_is_a_cause() {
        let (list, _) = load(
            &[
                "a : /(a{1,1000}){1,1000}/ :\nb : a :\nc : \"c\" in=/(b{1,1000}){1,1000}/ :\nd : /d{1,1000}/ :",
            ],
            "",
        );
        let a = [Cause::RegexTooLarge("(a{1,1000}){1,1000}".into())];
        let c = [Cause::RegexTooLarge("(b{1,1000}){1,1000}".into())];
        let expected = [
            found("a@1", "a@1", &a),
            found("b@2", "a@1", &a),
            found("c@3", "c@3", &c),
        ];
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["d@4"]);
    }

    #[test]
    fn invalid_definitions_are_skipped_and_stop_only_the_users_of_sentences() {
        for name in ["sentence_end", "bracket"] {
            let rules = format!(
                "{name} : 未定義 :\na : \"a\" start=sentence :\nb : a :\nc : {name} :\nd : \"d\" start=paragraph :"
            );
            let (list, _, reports) = load_with_reports(Some(rule_file()), &[&rules], "");
            assert_eq!(reports.len(), 1);
            let expected = [
                found("a@2", "a@2", &[Cause::InvalidDefinition]),
                found("b@3", "a@2", &[Cause::InvalidDefinition]),
            ];
            assert_eq!(unevaluated(&list), expected, "{name}");
            assert_eq!(written(&list), ["d@5"], "{name}");
        }
    }

    #[test]
    fn a_sentence_end_or_bracket_that_is_not_evaluated_stops_the_users_of_sentences() {
        for name in ["sentence_end", "bracket"] {
            let rules = format!(
                "a : \"a\" end=sentence :\n{name} : {name} scope=chapter :\nb : a :\nc : \"c\" end=paragraph :"
            );
            let (list, _) = load(&[&rules], "");
            let origin = format!("{name}@2");
            let causes = [condition("scope=chapter")];
            let expected = ["a@1", &origin, "b@3"].map(|entry| found(entry, &origin, &causes));
            assert_eq!(unevaluated(&list), expected, "{name}");
            assert_eq!(written(&list), ["c@4"], "{name}");
        }
    }

    #[test]
    fn a_previous_definition_can_be_the_origin_but_inheriting_from_it_is_no_problem() {
        let (list, _) = load(
            &["a : \"1\" scope=chapter : 種類=\"x\"\n\
               a : a | \"2\" :\n\
               b : \"3\" scope=chapter : 種類=\"x\"\n\
               b : \"4\" : b"],
            "",
        );
        let causes = [condition("scope=chapter")];
        assert_eq!(unevaluated(&list), [found("a@2", "a@1", &causes)]);
        assert_eq!(written(&list), ["b@4"]);
    }

    #[test]
    fn the_first_reference_that_is_not_evaluated_gives_the_origin() {
        let (list, _) = load(
            &[
                "a : ok | c | b :\nb : \"b\" scope=part :\nc : \"c\" fold=variant :\nok : \"o\" :\nd : b scope=scene :",
            ],
            "",
        );
        let c = [Cause::Condition(Condition::Fold(Fold::Variant))];
        let expected = [
            found("a@1", "c@3", &c),
            found("b@2", "b@2", &[condition("scope=part")]),
            found("c@3", "c@3", &c),
            found("d@5", "d@5", &[condition("scope=scene")]),
        ];
        assert_eq!(unevaluated(&list), expected);
    }

    #[test]
    fn all_causes_of_a_definition_are_listed_by_kind() {
        let (list, _) = load(
            &["x : /(a{1,1000}){1,1000}/ | dialogue interval=1.. start=bunsetsu scope=part :"],
            "",
        );
        let causes = [
            Cause::Condition(Condition::Interval(NumberRange {
                min: Some(1),
                max: None,
            })),
            Cause::Condition(Condition::Start(StartEdge::Bunsetsu)),
            condition("scope=part"),
            no_body("dialogue"),
            Cause::RegexTooLarge("(a{1,1000}){1,1000}".into()),
        ];
        assert_eq!(unevaluated(&list), [found("x@1", "x@1", &causes)]);
    }

    #[test]
    fn sentences_that_depend_on_themselves_are_a_cycle() {
        let (list, _) = load(
            &["a : \"a\" :\n\
               sentence_end : sentence_end start=sentence :\n\
               b : \"b\" end=sentence :\n\
               c : b :\n\
               d : bracket :"],
            "",
        );
        let cycle = [Cause::SentenceCycle];
        let expected = [
            found("sentence_end@2", "sentence_end@2", &cycle),
            found("b@3", "sentence_end@2", &cycle),
            found("c@4", "sentence_end@2", &cycle),
        ];
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["a@1", "d@5"]);
    }

    #[test]
    fn members_of_a_cycle_are_their_own_origin_and_users_get_its_first_definition() {
        // 循環：sentence_end@4 → 語@2 → sentence_end@4。`前@1` は循環の側から参照されるだけである。
        let (list, _) = load(
            &["前 : \"x\" :\n\
               語 : 前 end=sentence scope=chapter :\n\
               使 : 後 scope=part :\n\
               sentence_end : 語 :\n\
               後 : sentence_end :"],
            "",
        );
        let causes = [Cause::SentenceCycle, condition("scope=chapter")];
        let expected = [
            found("語@2", "語@2", &causes),
            found("使@3", "語@2", &causes),
            found("sentence_end@4", "sentence_end@4", &[Cause::SentenceCycle]),
            found("後@5", "語@2", &causes),
        ];
        assert_eq!(unevaluated(&list), expected);
        assert_eq!(written(&list), ["前@1"]);
    }

    #[test]
    fn a_cycle_can_go_through_a_previous_definition() {
        let (list, _) = load(
            &[
                "bracket : \"(\" start=sentence :\nbracket : bracket | \")\" :\na : \"a\" start=sentence :",
            ],
            "",
        );
        let cycle = [Cause::SentenceCycle];
        let expected = [
            found("bracket@2", "bracket@2", &cycle),
            found("a@3", "bracket@1", &cycle),
        ];
        assert_eq!(unevaluated(&list), expected);
    }

    #[test]
    fn one_cycle_through_both_kinds_of_sentence_parts_is_found_once() {
        let (list, _) = load(
            &["bracket : \"(\" start=sentence :\nsentence_end : \"。\" end=sentence :"],
            "",
        );
        let cycle = [Cause::SentenceCycle];
        let expected = ["bracket@1", "sentence_end@2"].map(|entry| found(entry, entry, &cycle));
        assert_eq!(unevaluated(&list), expected);
    }

    #[test]
    fn a_long_chain_of_references_is_ordered_without_recursion() {
        const LEN: usize = 5_000;
        let mut rules: Vec<_> = (1..LEN)
            .map(|at| format!("a{at} : a{} :", at - 1))
            .collect();
        rules.reverse();
        rules.push("a0 : \"a\" :".to_owned());
        let (list, _) = load(&[&rules.join("\n")], "");
        let order = written(&list);
        assert_eq!(order.len(), LEN);
        assert_eq!(order[0], format!("a0@{LEN}"));
        assert_eq!(order[LEN - 1], format!("a{}@1", LEN - 1));

        rules.push("a0 : a0 scope=chapter :".to_owned());
        let (list, _) = load(&[&rules.join("\n")], "");
        assert_eq!(unevaluated(&list).len(), LEN);
        assert_eq!(written(&list), [format!("a0@{LEN}")]);

        rules.push(format!("sentence_end : a{} start=sentence :", LEN - 1));
        let last = rules.len();
        rules[last - 2] = "a0 : a0 start=sentence :".to_owned();
        let (list, _) = load(&[&rules.join("\n")], "");
        assert!(plan(&list).unevaluated.iter().all(|found| {
            found.origin == found.entry && found.causes == [Cause::SentenceCycle]
        }));
        assert_eq!(unevaluated(&list).len(), LEN + 1);
    }
}
