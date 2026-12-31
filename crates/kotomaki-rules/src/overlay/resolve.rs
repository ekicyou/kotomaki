//! 定義の名前の解決と無効化。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use kotomaki_core::report::{Report, TextRange};

use super::{Entry, EntryId, EntryState, Resolved, Target};
use crate::codes::{LABEL_UNKNOWN, RuleCode, SELF_REFERENCE_WITHOUT_PREVIOUS, UNDEFINED_NAME};
use crate::model::{
    Atom, BUILTIN_NAMES, Content, ContentItem, Definition, Instruction, Name, NameRole, Pattern,
};
use crate::syntax::DefinitionLine;

/// 重ねた順の定義を前後につなぎ、状態と、使っている名前の指す先を決める。
///
/// `evaluable` は、その定義そのものに誤りがあるときだけ偽にする。`range` は、定義の番号と、
/// その定義のあるファイルの中のバイトの範囲から、行と列を求める。
pub(super) fn resolve(
    entries: &mut [Entry],
    has_builtin_layer: bool,
    range: impl Fn(usize, Range<usize>) -> TextRange,
) -> Vec<Report> {
    let lines: Vec<Arc<DefinitionLine>> = entries
        .iter()
        .map(|entry| Arc::clone(&entry.definition))
        .collect();
    let last = link(entries, &lines);
    let disabling: Vec<bool> = entries
        .iter()
        .map(|entry| entry.state == EntryState::Disabling)
        .collect();

    let mut attributes: HashMap<&Name, Attributes<'_>> = HashMap::new();
    let mut reports = Vec::new();
    for (at, (entry, line)) in entries.iter_mut().zip(&lines).enumerate() {
        let definition = &line.definition;
        let mut problem = |code: RuleCode, used: &Range<usize>, message: String| {
            entry.evaluable = false;
            if let Some(file) = &entry.origin.file {
                let start = entry.origin.fields.name.start.offset - line.fields.name.start;
                let used = range(at, start + used.start..start + used.end);
                reports.push(code.report(file.clone(), message).with_range(used));
            }
        };

        let mut without_previous = false;
        for (used, bytes) in definition.references().into_iter().zip(&line.uses) {
            let own = *used.name == definition.name;
            let found = if own {
                entry.previous
            } else {
                last.get(used.name).copied()
            };
            let name = used.name.as_str();
            let target = match found {
                Some(EntryId(id)) if disabling[id as usize] => Target::Nothing,
                Some(id) => Target::Entry(id),
                None if BUILTIN_NAMES.contains(&name) && !(own && has_builtin_layer) => {
                    Target::BuiltinWithoutBody
                }
                None => Target::Undefined,
            };
            if target == Target::Undefined && !own {
                problem(
                    UNDEFINED_NAME,
                    bytes,
                    format!(
                        "「{name}」という名前の定義がありません。綴りを確かめるか、\
                         `{name} : \"…\" :` のような定義を、同じ本文に効く注釈ファイルに書いてください"
                    ),
                );
            } else if target == Target::Undefined && !without_previous {
                without_previous = true;
                problem(
                    SELF_REFERENCE_WITHOUT_PREVIOUS,
                    bytes,
                    format!(
                        "「{name}」の1つ前の定義がありません。定義の中に書いた自分の定義名は、\
                         1つ前の同じ名前の定義を指します。この行より前に「{name}」を定義するか、\
                         この行から自分の定義名を消してください"
                    ),
                );
            }
            entry.references.push(Resolved {
                name: used.name.clone(),
                role: used.role,
                target,
            });
        }

        let attributes = attributes.entry(&definition.name).or_default();
        if !definition.content.inherits() {
            *attributes = Attributes::default();
        }
        attributes.write(&definition.content);
        let inherit = entry
            .references
            .iter()
            .position(|used| used.role == NameRole::InheritContent);
        if let Some(inherit) = inherit
            && let Some((label, attribute)) = attributes.missing_label(definition)
        {
            let label = label.as_str();
            problem(
                LABEL_UNKNOWN,
                &line.uses[inherit],
                format!(
                    "引き継いだ属性「{attribute}」が指すラベル「{label}」が、この行のマッチにありません。\
                     マッチの部品に `人物${label}` のように付けるか、属性「{attribute}」を\
                     この行に書き直してください"
                ),
            );
        }
    }
    reports
}

/// 同じ名前の定義を前後につなぎ、状態を決めて、名前ごとの最後の定義を返す。
fn link<'a>(entries: &mut [Entry], lines: &'a [Arc<DefinitionLine>]) -> HashMap<&'a Name, EntryId> {
    let mut last = HashMap::new();
    for (at, line) in lines.iter().enumerate() {
        let previous = last.insert(&line.definition.name, EntryId(at as u32));
        entries[at].previous = previous;
        if line.definition.is_disabling() {
            entries[at].state = EntryState::Disabling;
        }
        if let Some(EntryId(id)) = previous
            && let state @ EntryState::Effective = &mut entries[id as usize].state
        {
            *state = EntryState::Redefined;
        }
    }
    last
}

/// 1つの名前の、引き継いだものを含む属性のうち、ラベルに付くもの。
///
/// 重ねた順に書き足していくので、定義し直しが続いても、前の定義をたどり直さない。
#[derive(Default)]
struct Attributes<'a> {
    labels: HashMap<&'a str, &'a Name>,
    by_label: BTreeMap<&'a Name, BTreeSet<&'a str>>,
}

impl<'a> Attributes<'a> {
    fn write(&mut self, content: &'a Content) {
        for item in &content.items {
            let (attribute, target) = match item {
                ContentItem::Instruction {
                    instruction,
                    target,
                } => (instruction_name(instruction), target),
                ContentItem::Info { name, target, .. } => (name.as_str(), target),
                ContentItem::Inherit | ContentItem::Priority(_) => continue,
            };
            if let Some(old) = self.labels.remove(attribute)
                && let Some(others) = self.by_label.get_mut(old)
            {
                others.remove(attribute);
                if others.is_empty() {
                    self.by_label.remove(old);
                }
            }
            if let Some(label) = target {
                self.labels.insert(attribute, label);
                self.by_label.entry(label).or_default().insert(attribute);
            }
        }
    }

    /// `definition` のマッチにない最初のラベルと、それを指す属性の名前。
    fn missing_label(&self, definition: &Definition) -> Option<(&'a Name, &'a str)> {
        if self.by_label.is_empty() {
            return None;
        }
        let mut written = HashSet::new();
        if let Some(pattern) = &definition.pattern {
            collect_labels(pattern, &mut written);
        }
        self.by_label
            .iter()
            .find(|(label, _)| !written.contains(*label))
            .and_then(|(label, attributes)| Some((*label, *attributes.first()?)))
    }
}

fn collect_labels<'a>(pattern: &'a Pattern, labels: &mut HashSet<&'a Name>) {
    for item in pattern.branches.iter().flat_map(|branch| &branch.items) {
        labels.extend(&item.label);
        if let Atom::Group(group) = &item.atom {
            collect_labels(group, labels);
        }
    }
}

fn instruction_name(instruction: &Instruction) -> &'static str {
    match instruction {
        Instruction::Class(_) => "class",
        Instruction::Ruby(_) => "ruby",
        Instruction::Kenten => "kenten",
        Instruction::Tcy => "tcy",
        Instruction::Nobreak => "nobreak",
        Instruction::Index(_) => "index",
        Instruction::Abbr(_) => "abbr",
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::super::testing::{Files, over_builtin, reports, single};
    use super::super::{DefinitionList, EntryId, EntryState, LayerKind, Target};
    use crate::model::NameRole;

    use EntryState::{Disabling, Effective, Redefined};
    use Target::{BuiltinWithoutBody, Nothing, Undefined};

    const UNDEFINED: &str = "rules/undefined-name";
    const NO_PREVIOUS: &str = "rules/self-reference-without-previous";
    const LABEL: &str = "rules/label-unknown";

    fn to(at: u32) -> Target {
        Target::Entry(EntryId(at))
    }

    fn states(list: &DefinitionList) -> Vec<EntryState> {
        list.entries.iter().map(|entry| entry.state).collect()
    }

    fn targets(list: &DefinitionList) -> Vec<Vec<Target>> {
        let entries = list.entries.iter();
        let targets = entries.map(|entry| entry.references.iter().map(|used| used.target));
        targets.map(Iterator::collect).collect()
    }

    fn evaluable(list: &DefinitionList) -> Vec<bool> {
        list.entries.iter().map(|entry| entry.evaluable).collect()
    }

    #[test]
    fn own_name_is_the_previous_definition_and_others_are_the_last() {
        let list = single(
            "用語 : 人物 in=人物 :\n\
             人物 : \"a\" : 分類=\"人\"\n\
             人物 : 人物 | \"b\" not-in=人物 : 人物\n\
             人物 : 人物 :",
        );
        assert_eq!(list.reports, []);
        assert_eq!(states(&list), [Effective, Redefined, Redefined, Effective]);
        assert_eq!(
            targets(&list),
            [
                vec![to(3), to(3)],
                vec![],
                vec![to(1), to(1), to(1)],
                vec![to(2)]
            ]
        );
        let previous: Vec<_> = list.entries.iter().map(|entry| entry.previous).collect();
        assert_eq!(previous, [None, None, Some(EntryId(1)), Some(EntryId(2))]);
        let used: Vec<_> = list.entries[2]
            .references
            .iter()
            .map(|used| (used.name.as_str(), used.role))
            .collect();
        assert_eq!(
            used,
            [
                ("人物", NameRole::Part),
                ("人物", NameRole::Condition),
                ("人物", NameRole::InheritContent)
            ]
        );
        assert_eq!(evaluable(&list), [true; 4]);
    }

    #[test]
    fn a_disabled_name_matches_nothing_until_it_is_defined_again() {
        let list = single("a : \"a\" :\nb : a :\na : :");
        assert_eq!(states(&list), [Redefined, Effective, Disabling]);
        assert_eq!(targets(&list)[1], [Nothing]);
        assert_eq!(list.effective("a"), None);
        assert_eq!(list.effective("b"), Some(&list.entries[1]));
        assert_eq!(list.effective("ない"), None);
        assert_eq!(list.reports, []);

        let list = single("a : \"a\" :\nb : a :\na : :\na : a | \"c\" : a\n");
        assert_eq!(states(&list), [Redefined, Effective, Disabling, Effective]);
        assert_eq!(targets(&list)[1], [to(3)]);
        assert_eq!(targets(&list)[3], [Nothing, Nothing]);
        assert_eq!(list.entries[3].previous, Some(EntryId(2)));
        assert_eq!(list.effective("a"), Some(&list.entries[3]));
        assert_eq!(list.reports, []);
        assert_eq!(evaluable(&list), [true; 4]);
    }

    #[test]
    fn own_name_without_a_previous_definition_is_reported_once_per_line() {
        let text = "b : \"b\" : b\na : \"x\" | a in=a : a\na : a :";
        let list = single(text);
        let at = text.find("a in").unwrap();
        assert_eq!(
            reports(&list, "a.rules", text),
            [(NO_PREVIOUS, "b", 10), (NO_PREVIOUS, "a", at)]
        );
        assert!(list.reports[1].message.contains("「a」"));
        assert_eq!(
            targets(&list),
            [vec![Undefined], vec![Undefined; 3], vec![to(1)]]
        );
        assert!(!list.entries[0].evaluable && !list.entries[1].evaluable);
        assert_eq!(states(&list), [Effective, Redefined, Effective]);
    }

    #[test]
    fn builtin_names_resolve_without_a_body() {
        let list = single(
            "a : kanji not-in=digit :\n\
             line_start_prohibited : line_start_prohibited not-in=\"ー\" : line_start_prohibited\n\
             b : line_start_prohibited :\n\
             space : :\n\
             c : space :",
        );
        assert_eq!(list.reports, []);
        assert_eq!(
            targets(&list),
            [
                vec![BuiltinWithoutBody; 2],
                vec![BuiltinWithoutBody; 2],
                vec![to(1)],
                vec![],
                vec![Nothing]
            ]
        );
        assert_eq!(evaluable(&list), [true; 5]);
    }

    #[test]
    fn a_given_builtin_layer_supplies_the_previous_definitions() {
        let text = "kanji : kanji | \"々\" :\ndigit : digit :\na : digit | alpha :";
        let list = over_builtin("kanji : /[一-龠]/ :\nalnum : kanji :", text);
        assert_eq!(
            targets(&list),
            [
                vec![],
                vec![to(2)],
                vec![to(0)],
                vec![Undefined],
                vec![to(3), BuiltinWithoutBody]
            ]
        );
        let at = text.find("digit :\na").unwrap();
        assert_eq!(
            reports(&list, "a.rules", text),
            [(NO_PREVIOUS, "digit", at)]
        );
    }

    #[test]
    fn a_problem_in_the_builtin_layer_marks_the_definition_without_a_report() {
        let list = over_builtin("kanji : ない :", "a : \"a\" :");
        assert_eq!(evaluable(&list), [false, true]);
        assert_eq!(list.reports, []);
    }

    #[test]
    fn undefined_names_are_reported_at_each_use_even_in_redefined_definitions() {
        let text =
            "\u{feff}# 注\r\n岡本 : \"あ\" | ない.甲 in=(ない.乙 | ない.甲) :\r\n岡本 : \"い\" :";
        let list = single(text);
        let found = reports(&list, "a.rules", text);
        let first = text.find("ない.甲").unwrap();
        let second = text.find("ない.乙").unwrap();
        let third = text.rfind("ない.甲").unwrap();
        assert_eq!(
            found,
            [
                (UNDEFINED, "ない.甲", first),
                (UNDEFINED, "ない.乙", second),
                (UNDEFINED, "ない.甲", third)
            ]
        );
        assert!(list.reports[1].message.contains("「ない.乙」"));
        assert_eq!(targets(&list), [vec![Undefined; 3], vec![]]);
        assert_eq!(evaluable(&list), [false, true]);
    }

    #[test]
    fn a_report_points_into_the_included_file() {
        let included = "# 注\nb : ない :";
        let files = Files::new([
            ("a.rules", "@include \"b.rules\"\na : \"あいう\" | b :"),
            ("b.rules", included),
        ]);
        let list = files.overlay(vec![files.layer(
            LayerKind::Folder,
            &[("a.rules", &[]), ("b.rules", &[("a.rules", 1)])],
        )]);
        let at = included.find("ない").unwrap();
        assert_eq!(
            reports(&list, "b.rules", included),
            [(UNDEFINED, "ない", at)]
        );
    }

    #[test]
    fn a_name_defined_only_in_a_lower_layer_is_visible_from_above() {
        let files = Files::new([("a.rules", "a : b :"), ("b.rules", "b : \"b\" :")]);
        let list = files.overlay(vec![
            files.layer(LayerKind::Folder, &[("a.rules", &[])]),
            files.layer(LayerKind::Edition, &[("b.rules", &[])]),
        ]);
        assert_eq!(targets(&list), [vec![to(1)], vec![]]);
        assert_eq!(list.reports, []);
    }

    #[test]
    fn forced_and_suppressed_names_must_exist() {
        let text = "a : \"a\" :\n\
                    c : \"c\" :\n\
                    c : :\n\
                    x : <\"\" \"岡本\" \"\"> force=a suppress=c suppress=kanji suppress=ない :";
        let list = single(text);
        assert_eq!(
            targets(&list)[3],
            [to(0), Nothing, BuiltinWithoutBody, Undefined]
        );
        let at = text.find("ない").unwrap();
        assert_eq!(reports(&list, "a.rules", text), [(UNDEFINED, "ない", at)]);
        assert!(!list.entries[3].evaluable);
    }

    /// 引き継いだラベルの報告の、行の番号と、範囲が指す文字列。
    fn label_problems(text: &str) -> Vec<(usize, &str)> {
        let list = single(text);
        let lines = list.reports.iter().map(|r| r.range.unwrap().start.line);
        let found = lines.zip(reports(&list, "a.rules", text));
        let found: Vec<_> = found
            .map(|(line, (code, pointed, at))| {
                assert_eq!(code, LABEL);
                assert!(at >= list.entries[line - 1].origin.fields.content.start.offset);
                (line, pointed)
            })
            .collect();
        for (index, entry) in list.entries.iter().enumerate() {
            let reported = found.iter().any(|(line, _)| *line == index + 1);
            let uses_broken = entry.references.iter().any(|used| {
                matches!(used.target, Target::Entry(EntryId(id)) if !list.entries[id as usize].evaluable)
            });
            assert_eq!(entry.evaluable, !reported && !uses_broken, "{text}");
        }
        found
    }

    #[test]
    fn inherited_attributes_need_their_labels_in_the_new_match() {
        let first = "a : \"a\"$n \"b\" : ruby$n 分類=\"人\"\n";
        for (rest, expected) in [
            ("a : a : 読み=\"x\" a", vec![(2, "a")]),
            ("a : a | \"c\"$m : a", vec![(2, "a")]),
            ("a : \"x\" | (\"y\" (\"z\"$n)) : a", vec![]),
            ("a : a : ruby a", vec![]),
            ("a : a : a ruby=\"よみ\"", vec![]),
            ("a : a : ruby", vec![]),
            ("a : a :\na : a : a", vec![]),
            ("a : :\na : \"x\" : a", vec![]),
            ("a : \"x\"$n : a\na : a : a", vec![(3, "a")]),
            ("a : a : a\na : \"x\"$n : a", vec![(2, "a")]),
            ("a : a : a\na : a : a", vec![(2, "a"), (3, "a")]),
            ("a : \"x\"$m : a ruby$m\na : \"x\"$n : a", vec![(3, "a")]),
            ("a : \"x\"$m : a ruby$m\na : \"x\"$m : a", vec![]),
            ("a : a : a ruby\na : a : a", vec![]),
        ] {
            assert_eq!(
                label_problems(&format!("{first}{rest}")),
                expected,
                "{rest}"
            );
        }
    }

    #[test]
    fn a_missing_label_is_named_with_its_attribute() {
        let list = single("a : \"a\"$n : \"読 み\"$n=\"x\"\na : \"b\" : a");
        let message = &list.reports[0].message;
        assert!(message.contains("「n」") && message.contains("「読 み」"));
    }

    #[test]
    fn a_long_chain_of_redefinitions_is_resolved_in_linear_time() {
        const LINES: usize = 50_000;
        let mut text = "a : \"a\"$p : ruby$p\n".to_owned();
        for at in 1..LINES {
            text.push_str(&format!("a : a | \"{at}\"$p : a i{at}$p=\"x\"\n"));
        }
        let resolved = thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let files = Files::new([("a.rules", &text)]);
                let layer = files.layer(LayerKind::Folder, &[("a.rules", &[])]);
                let started = Instant::now();
                let list = files.overlay(vec![layer]);
                (started.elapsed(), list)
            });
        let (elapsed, list) = resolved.unwrap().join().unwrap();
        assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
        assert_eq!(list.reports, []);
        assert_eq!(list.entries.len(), LINES);
        let last = LINES as u32 - 1;
        assert_eq!(targets(&list)[LINES - 1], [to(last - 1); 2]);
        assert_eq!(list.effective("a"), Some(&list.entries[LINES - 1]));
    }
}
