//! 定義の依存の順と循環の検出。

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use kotomaki_core::report::{Related, Report};

use super::{Entry, EntryId, EntryState, Target};
use crate::codes::REFERENCE_CYCLE;
use crate::model::NameRole;

/// まだ決まっていない番号。
const UNSET: usize = usize::MAX;

/// 有効な定義を、参照される側が先になる順に並べ、循環を報告し、評価できない印を参照する側へ伝える。
///
/// 循環は強連結成分として1つにまとめ、成分どうしを並べる。先に並べるものがなくなった成分のうち、
/// 最初の定義が重ねた順で最も前のものを次に置く。
pub(super) fn order(entries: &mut [Entry]) -> (Vec<EntryId>, Vec<Report>) {
    let used: Vec<Vec<usize>> = entries.iter().map(dependencies).collect();
    let mut users = vec![Vec::new(); entries.len()];
    for (at, used) in used.iter().enumerate() {
        for &used in used {
            users[used].push(at);
        }
    }
    let Components { first, members } = components(&used, &users);

    let mut waiting = vec![0_usize; entries.len()];
    for (at, used) in used.iter().enumerate() {
        waiting[first[at]] += used.iter().filter(|&&to| first[to] != first[at]).count();
    }
    let mut ready: BinaryHeap<_> = (0..entries.len())
        .filter(|&at| first[at] == at && waiting[at] == 0)
        .map(Reverse)
        .collect();

    let mut order = Vec::new();
    let mut reports = Vec::new();
    let mut routes = Routes::new(entries.len());
    while let Some(Reverse(component)) = ready.pop() {
        let members = &members[component];
        // 自分の名前は前の定義を指すので、1つの定義だけの循環はない。
        let cyclic = members.len() > 1;
        if cyclic {
            routes.find(component, &first, &used, &users);
            reports.extend(
                members
                    .iter()
                    .filter_map(|&at| report(entries, &routes.cycle(component, at))),
            );
        }
        for &at in members {
            if entries[at].state == EntryState::Effective {
                order.push(EntryId(at as u32));
            }
            if cyclic || used[at].iter().any(|&to| !entries[to].evaluable) {
                entries[at].evaluable = false;
            }
            for &user in &users[at] {
                let user = first[user];
                if user != component {
                    waiting[user] -= 1;
                    if waiting[user] == 0 {
                        ready.push(Reverse(user));
                    }
                }
            }
        }
    }
    (order, reports)
}

/// 先に評価する定義の番号。書かれた順に並べる。
fn dependencies(entry: &Entry) -> Vec<usize> {
    let used = entry.references.iter();
    used.filter(|used| used.role != NameRole::Existence)
        .filter_map(|used| match used.target {
            Target::Entry(EntryId(id)) => Some(id as usize),
            Target::Nothing | Target::BuiltinWithoutBody | Target::Undefined => None,
        })
        .collect()
}

/// 強連結成分。番号は、成分の中の最初の定義の番号とする。
struct Components {
    /// 定義ごとの、成分の番号。
    first: Vec<usize>,
    /// 成分の番号ごとの、重ねた順の定義。成分の番号でない位置では空。
    members: Vec<Vec<usize>>,
}

fn components(used: &[Vec<usize>], users: &[Vec<usize>]) -> Components {
    let mut first = vec![UNSET; used.len()];
    let mut members = vec![Vec::new(); used.len()];
    for start in finished_order(used).into_iter().rev() {
        if first[start] != UNSET {
            continue;
        }
        first[start] = start;
        let mut found = vec![start];
        let mut next = 0;
        while let Some(&at) = found.get(next) {
            next += 1;
            for &user in &users[at] {
                if first[user] == UNSET {
                    first[user] = start;
                    found.push(user);
                }
            }
        }
        found.sort_unstable();
        let number = found[0];
        for &at in &found {
            first[at] = number;
        }
        members[number] = found;
    }
    Components { first, members }
}

/// 参照を深さ優先でたどり、たどり終えた順に並べる。
fn finished_order(used: &[Vec<usize>]) -> Vec<usize> {
    let mut seen = vec![false; used.len()];
    let mut finished = Vec::with_capacity(used.len());
    for start in 0..used.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut path = vec![(start, used[start].iter())];
        while let Some((at, rest)) = path.last_mut() {
            if let Some(&to) = rest.find(|&&to| !seen[to]) {
                seen[to] = true;
                path.push((to, used[to].iter()));
            } else {
                finished.push(*at);
                path.pop();
            }
        }
    }
    finished
}

/// 成分の最初の定義を通る、参照の最短の道。
///
/// 定義ごとに循環を探し直すと、定義の数と参照の数の積だけ時間がかかるので、道を共有する。
struct Routes {
    /// 最初の定義へ向かう道の、次の定義。最初の定義では、成分の中を指す最初の参照。
    toward: Vec<usize>,
    /// 最初の定義から来る道の、1つ前の定義。
    from: Vec<usize>,
    /// `cycle` が作っている並びの中の位置。前の呼び出しの値が残っている。
    place: Vec<usize>,
}

impl Routes {
    fn new(len: usize) -> Self {
        Self {
            toward: vec![UNSET; len],
            from: vec![UNSET; len],
            place: vec![0; len],
        }
    }

    fn find(
        &mut self,
        component: usize,
        first: &[usize],
        used: &[Vec<usize>],
        users: &[Vec<usize>],
    ) {
        let inside = |to: &&usize| first[**to] == component;
        for (links, edges) in [(&mut self.from, used), (&mut self.toward, users)] {
            links[component] = component;
            let mut found = vec![component];
            let mut next = 0;
            while let Some(&at) = found.get(next) {
                next += 1;
                for &to in edges[at].iter().filter(inside) {
                    if links[to] == UNSET {
                        links[to] = at;
                        found.push(to);
                    }
                }
            }
        }
        if let Some(&to) = used[component].iter().find(inside) {
            self.toward[component] = to;
        }
    }

    /// `start` から始まり `start` に戻る循環。同じ定義を2度通らない。
    fn cycle(&mut self, component: usize, start: usize) -> Vec<usize> {
        let mut cycle = Vec::new();
        let mut at = start;
        loop {
            self.place[at] = cycle.len();
            cycle.push(at);
            let arrived = at == component && start != component;
            at = self.toward[at];
            if arrived || at == start {
                break;
            }
        }
        if start != component {
            let mut back = Vec::new();
            let mut at = self.from[start];
            while cycle.get(self.place[at]) != Some(&at) {
                back.push(at);
                at = self.from[at];
            }
            cycle.truncate(self.place[at] + 1);
            cycle.extend(back.into_iter().rev());
        }
        cycle
    }
}

/// 循環の先頭の定義の報告。組み込みの定義には、指すファイルがないので作らない。
fn report(entries: &[Entry], cycle: &[usize]) -> Option<Report> {
    let start = &entries[*cycle.first()?];
    let file = start.origin.file.clone()?;
    let name = |entry: &Entry| entry.definition.definition.name.as_str().to_owned();
    let names: Vec<String> = cycle.iter().map(|&at| name(&entries[at])).collect();
    let message = format!(
        "「{0}」の参照が循環しています（{1} → {0}）。\
         循環する定義のどれか1つから、次の定義名を消してください",
        name(start),
        names.join(" → ")
    );
    let mut report = REFERENCE_CYCLE
        .report(file, message)
        .with_range(start.origin.fields.name);
    report.related = cycle
        .iter()
        .filter_map(|&at| {
            let entry = &entries[at];
            Some(Related {
                path: entry.origin.file.clone()?,
                message: format!("循環する定義「{}」", name(entry)),
                range: Some(entry.origin.fields.name),
            })
        })
        .collect();
    Some(report)
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use super::super::testing::{Files, over_builtin, reports, single};
    use super::super::{DefinitionList, LayerKind};

    const CYCLE: &str = "rules/reference-cycle";

    /// `order` の定義の、名前と行の番号。
    fn order(list: &DefinitionList) -> Vec<(&str, usize)> {
        let entries = list.order.iter().map(|id| &list.entries[id.0 as usize]);
        entries
            .map(|entry| (entry.definition.definition.name.as_str(), entry.origin.line))
            .collect()
    }

    fn evaluable(list: &DefinitionList) -> Vec<bool> {
        list.entries.iter().map(|entry| entry.evaluable).collect()
    }

    /// 循環の報告ごとの、行の番号と、`related` の行の番号。
    fn cycles(list: &DefinitionList) -> Vec<(usize, Vec<usize>)> {
        let cycles = list.reports.iter().map(|report| {
            assert_eq!(report.code.as_str(), CYCLE);
            let related = report.related.iter().map(|r| r.range.unwrap().start.line);
            (report.range.unwrap().start.line, related.collect())
        });
        cycles.collect()
    }

    #[test]
    fn the_first_definition_whose_references_are_placed_comes_next() {
        for (text, expected) in [
            ("a : \"a\" :\nb : \"b\" :\nc : \"c\" :", vec!["a", "b", "c"]),
            ("a : c :\nb : \"b\" :\nc : \"c\" :", vec!["b", "c", "a"]),
            (
                "a : d :\nb : \"b\" :\nc : a :\nd : \"d\" :\ne : \"e\" :",
                vec!["b", "d", "a", "c", "e"],
            ),
            (
                "a : \"a\" in=d :\nb : c c | d :\nc : \"c\" :\nd : c kanji :",
                vec!["c", "d", "a", "b"],
            ),
        ] {
            let list = single(text);
            let names: Vec<_> = order(&list).into_iter().map(|(name, _)| name).collect();
            assert_eq!(names, expected, "{text}");
            assert_eq!(list, single(text));
            assert_eq!(list.reports, []);
        }
    }

    #[test]
    fn only_effective_definitions_are_ordered_but_previous_ones_carry_references() {
        let list = single("a : c :\nb : \"b\" :\na : a | \"x\" : a\nb : :\nc : \"c\" :\nd : b :");
        assert_eq!(order(&list), [("c", 5), ("a", 3), ("d", 6)]);
        assert_eq!(list.reports, []);
        assert_eq!(evaluable(&list), [true; 6]);
    }

    #[test]
    fn each_definition_in_a_cycle_is_reported_with_the_names_in_reference_order() {
        let text = "a : b :\nb : \"b\" not-in=a :";
        let list = single(text);
        assert_eq!(
            reports(&list, "a.rules", text),
            [(CYCLE, "a", 0), (CYCLE, "b", 8)]
        );
        assert_eq!(cycles(&list), [(1, vec![1, 2]), (2, vec![2, 1])]);
        assert!(list.reports[0].message.contains("a → b → a"));
        assert!(list.reports[1].message.contains("b → a → b"));

        let list = single("a : c :\nb : a :\nc : b :");
        assert_eq!(
            cycles(&list),
            [(1, vec![1, 3, 2]), (2, vec![2, 1, 3]), (3, vec![3, 2, 1])]
        );
        assert!(list.reports[0].message.contains("a → c → b → a"));
        let related: Vec<_> = list.reports[0]
            .related
            .iter()
            .map(|r| (r.path.as_str(), r.message.as_str(), r.range))
            .collect();
        let name = |at: usize| Some(list.entries[at].origin.fields.name);
        assert_eq!(
            related,
            [
                ("a.rules", "循環する定義「a」", name(0)),
                ("a.rules", "循環する定義「c」", name(2)),
                ("a.rules", "循環する定義「b」", name(1)),
            ]
        );
        assert_eq!(evaluable(&list), [false; 3]);
    }

    #[test]
    fn cyclic_definitions_stay_in_the_order_between_what_they_use_and_their_users() {
        let list = single(
            "user : b :\na : b :\nother : \"o\" :\nb : a | part :\npart : \"p\" :\nlast : \"l\" :",
        );
        assert_eq!(
            order(&list),
            [
                ("other", 3),
                ("part", 5),
                ("a", 2),
                ("b", 4),
                ("user", 1),
                ("last", 6)
            ]
        );
        assert_eq!(cycles(&list), [(2, vec![2, 4]), (4, vec![4, 2])]);
        assert_eq!(evaluable(&list), [false, false, true, false, true, true]);
    }

    #[test]
    fn a_cycle_can_pass_through_a_redefined_definition() {
        let list = single("a : b :\nb : a :\na : a | \"x\" :");
        assert_eq!(
            cycles(&list),
            [(1, vec![1, 2, 3]), (2, vec![2, 3, 1]), (3, vec![3, 1, 2])]
        );
        assert_eq!(order(&list), [("b", 2), ("a", 3)]);

        let list = single("a : b :\nb : a :\na : \"x\" :");
        assert_eq!(list.reports, []);
        assert_eq!(order(&list), [("a", 3), ("b", 2)]);
        assert_eq!(evaluable(&list), [true; 3]);
    }

    #[test]
    fn every_report_shows_one_cycle_through_its_definition() {
        for (text, expected) in [
            (
                "a : b :\nb : c | a :\nc : b :",
                vec![(1, vec![1, 2]), (2, vec![2, 1]), (3, vec![3, 2])],
            ),
            (
                "a : b :\nb : c :\nc : d :\nd : a :",
                vec![
                    (1, vec![1, 2, 3, 4]),
                    (2, vec![2, 3, 4, 1]),
                    (3, vec![3, 4, 1, 2]),
                    (4, vec![4, 1, 2, 3]),
                ],
            ),
            (
                "a : b | c :\nb : a :\nc : a :",
                vec![(1, vec![1, 2]), (2, vec![2, 1]), (3, vec![3, 1])],
            ),
            (
                "a : b :\nb : c :\nc : a | d :\nd : e :\ne : c :",
                vec![
                    (1, vec![1, 2, 3]),
                    (2, vec![2, 3, 1]),
                    (3, vec![3, 1, 2]),
                    (4, vec![4, 5, 3]),
                    (5, vec![5, 3, 4]),
                ],
            ),
            (
                "a : b :\nb : a :\nc : d | a :\nd : c :",
                vec![
                    (1, vec![1, 2]),
                    (2, vec![2, 1]),
                    (3, vec![3, 4]),
                    (4, vec![4, 3]),
                ],
            ),
        ] {
            assert_eq!(cycles(&single(text)), expected, "{text}");
        }
    }

    #[test]
    fn own_names_and_forced_or_suppressed_names_make_no_cycle() {
        let list = single("a : \"a\" :\na : a in=a : a\na : a | \"b\" :");
        assert_eq!(list.reports, []);
        assert_eq!(order(&list), [("a", 3)]);

        let list = single(
            "a : <\"\" \"x\" \"\"> force=b :\nb : <\"\" \"y\" \"\"> suppress=a force=c :\nc : \"c\" :",
        );
        assert_eq!(list.reports, []);
        assert_eq!(order(&list), [("a", 1), ("b", 2), ("c", 3)]);
        assert_eq!(evaluable(&list), [true; 3]);
    }

    #[test]
    fn a_definition_that_uses_a_broken_one_cannot_be_evaluated() {
        let list = single(
            "far : near :\n\
             near : \"n\" in=broken :\n\
             broken : ない :\n\
             broken : broken | \"b\" :\n\
             fine : \"f\" :\n\
             beside : <\"\" \"x\" \"\"> force=broken :\n\
             own : own :\n\
             own : \"o\" :\n\
             user : own fine :",
        );
        assert_eq!(
            evaluable(&list),
            [false, false, false, false, true, true, false, true, true]
        );
        assert_eq!(list.reports.len(), 2);
    }

    #[test]
    fn a_cycle_through_the_builtin_layer_names_every_definition() {
        let text = "bracket : dialogue :";
        let list = over_builtin("dialogue : bracket :\nbracket : \"「\" :", text);
        assert_eq!(reports(&list, "a.rules", text), [(CYCLE, "bracket", 0)]);
        let report = &list.reports[0];
        assert!(report.message.contains("bracket → dialogue → bracket"));
        assert_eq!(report.related.len(), 1);
        assert_eq!(evaluable(&list), [false, true, false]);
    }

    /// 小さいスタックで重ねて、かかった時間と一緒に返す。
    fn overlaid_on_a_small_stack(text: String) -> (Duration, DefinitionList) {
        let overlaid = thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let files = Files::new([("a.rules", &text)]);
                let layer = files.layer(LayerKind::Folder, &[("a.rules", &[])]);
                let started = Instant::now();
                let list = files.overlay(vec![layer]);
                (started.elapsed(), list)
            });
        overlaid.unwrap().join().unwrap()
    }

    #[test]
    fn a_long_chain_of_references_does_not_recurse() {
        const LINES: usize = 10_000;
        let mut text: String = (1..LINES)
            .map(|at| format!("n{at} : n{} :\n", at + 1))
            .collect();
        text.push_str(&format!("n{LINES} : ない :"));
        let (elapsed, list) = overlaid_on_a_small_stack(text);
        assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
        let lines: Vec<_> = order(&list).into_iter().map(|(_, line)| line).collect();
        assert_eq!(lines, (1..=LINES).rev().collect::<Vec<_>>());
        assert_eq!(evaluable(&list), vec![false; LINES]);
        assert_eq!(list.reports.len(), 1);
    }

    #[test]
    fn many_short_cycles_through_one_definition_take_little_time() {
        const LINES: usize = 10_000;
        let mut text = "hub : \"h\"".to_owned();
        for at in 2..=LINES {
            text.push_str(&format!(" | n{at}"));
        }
        text.push_str(" :\n");
        for at in 2..=LINES {
            text.push_str(&format!("n{at} : hub :\n"));
        }
        let (elapsed, list) = overlaid_on_a_small_stack(text);
        assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
        let cycles = cycles(&list);
        assert_eq!(cycles.len(), LINES);
        assert_eq!(cycles[LINES - 1], (LINES, vec![LINES, 1]));
        assert_eq!(list.order.len(), LINES);
    }
}
