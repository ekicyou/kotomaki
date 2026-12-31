//! 1つのブロックの評価。

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::HashMap;

use kotomaki_core::model::{BlockRef, Document, TextSpan};

use crate::model::{Boundary, Condition, EndEdge, StartEdge};
use crate::normalize::{Stream, UnitText};
use crate::overlay::{EntryId, EntryState};

use super::conditions::{AlnumRuns, retain, take_boundary_drops};
use super::literals::StreamKey;
use super::pattern::{Leaf, Node, Reference, ReferenceId, Translated};
use super::positions::PositionSet;
use super::search::{Search, Span, Used};
use super::sentences::Edges;
use super::{
    BlockMatches, BoundaryDrop, LabelledPart, Matcher, Method, Region, RegionId, attributes, place,
};

/// 1つのブロックの評価の途中の状態。
pub(crate) struct BlockState<'a> {
    document: &'a Document,
    at: BlockRef,
    units: UnitText<'a>,
    streams: HashMap<StreamKey, Stream>,
    /// `Literals::scan` の結果。
    texts: Vec<Vec<Span>>,
    alnum: AlnumRuns,
    paragraph: Edges,
    /// 文の条件を使う定義に一致があったときに作る。
    sentence: Option<Edges>,
    /// 評価した文字クラスごとの、当たる1文字の番号。
    classes: HashMap<EntryId, PositionSet>,
    /// 定義ごとの領域。番号は一覧と同じ。
    found: Vec<Found>,
    /// `RegionId` の順の、すべての領域。
    regions: Vec<Region>,
    /// 領域にした、文字クラスの1文字。
    unit_regions: HashMap<(EntryId, u32), RegionId>,
    boundary_drops: Vec<BoundaryDrop>,
}

/// 1つの定義の領域。2つの並びは同じ順で、範囲の始まり、終わりの昇順に並ぶ。
#[derive(Default)]
struct Found {
    spans: Vec<Span>,
    ids: Vec<RegionId>,
}

impl Matcher {
    /// ブロックの評価を始める。
    pub(crate) fn begin<'a>(&self, document: &'a Document, at: BlockRef) -> BlockState<'a> {
        let text = document.block(at).text.as_ref();
        let units = UnitText::new(text.map_or("", |text| text.as_str()));
        let streams = self.parts.keys.iter().map(|&key| {
            let (folds, long_vowel) = key;
            let stream = Stream::new(&units, folds, long_vowel, &self.parts.marked);
            (key, stream)
        });
        let streams = streams.collect();
        BlockState {
            document,
            at,
            texts: self.parts.literals.scan(&units, &streams),
            streams,
            alnum: AlnumRuns::new(&units),
            paragraph: Edges::paragraph(&units),
            units,
            sentence: None,
            classes: HashMap::new(),
            found: self.methods.iter().map(|_| Found::default()).collect(),
            regions: Vec::new(),
            unit_regions: HashMap::new(),
            boundary_drops: Vec::new(),
        }
    }

    /// 評価の順に並んだ定義を評価し、領域を状態に足す。
    ///
    /// 評価の順の並びは、前から順に渡せば、何回に分けて渡してもよい。
    pub(crate) fn run(&self, state: &mut BlockState<'_>, entries: &[EntryId]) {
        for &entry in entries {
            let at = entry.0 as usize;
            let conditions = &self.list.entries[at].definition.definition.conditions;
            let selects_blocks = self.selects_blocks[at];
            if !place::satisfies(conditions, state.document, state.at, selects_blocks) {
                continue;
            }
            let method = self.methods[at].as_ref();
            state.found[at] = match method.expect("評価の順にある定義には、評価の方法がある")
            {
                Method::Class(class) => {
                    let (units, streams) = (&state.units, &state.streams);
                    let set = self.parts.class_units(class, units, streams, &state.texts);
                    state.classes.insert(entry, set);
                    continue;
                }
                Method::Native(native) => {
                    let found = native(state.document, state.at, &state.units).into_iter();
                    let found = found.map(|found| {
                        let range = state.units.cover(found.range);
                        let span = (range.start, range.end);
                        let region = Region {
                            info: found.info,
                            ..bare_region(&state.units, entry, span)
                        };
                        (span, region)
                    });
                    let mut found: Vec<_> = found.collect();
                    found.sort_by_key(|&(span, _)| span);
                    let regions = &mut state.regions;
                    let found = found.into_iter();
                    let (spans, ids) = found.map(|(at, region)| (at, add(regions, region))).unzip();
                    Found { spans, ids }
                }
                Method::Search(translated) => self.search(state, entry, translated),
            };
        }
    }

    /// 状態を結果にまとめる。
    ///
    /// 領域と落ちた一致は、始まりの昇順、終わりの降順、定義の番号の順に並べる。部品としてだけ使われた領域は、
    /// 結果の一覧からたどれるものだけを、同じ順で一覧の後ろに置く。
    pub(crate) fn finish(&self, state: BlockState<'_>) -> BlockMatches {
        let regions = state.regions;
        let is_listed = |region: &Region| {
            let at = region.entry.0 as usize;
            self.list.entries[at].state == EntryState::Effective
                && !matches!(self.methods[at], Some(Method::Class(_)))
        };
        let mut reached: Vec<_> = regions.iter().map(is_listed).collect();
        let mut kept: Vec<_> = (0..regions.len()).filter(|&at| reached[at]).collect();
        let listed = kept.len();
        let mut next = 0;
        while let Some(&at) = kept.get(next) {
            next += 1;
            let labelled = regions[at].labels.iter().flat_map(|part| &part.regions);
            for id in labelled.chain(&regions[at].same_range) {
                let part = id.0 as usize;
                if !std::mem::replace(&mut reached[part], true) {
                    kept.push(part);
                }
            }
        }
        // 1つの定義に同じ範囲の領域が2つあるときは、評価した順に並べる。
        let position = |&at: &usize| (order(regions[at].entry, regions[at].range), at);
        kept[..listed].sort_by_key(position);
        kept[listed..].sort_by_key(position);

        let mut numbers = vec![RegionId(0); regions.len()];
        for (number, &at) in (0..).map(RegionId).zip(&kept) {
            numbers[at] = number;
        }
        let mut regions: Vec<_> = regions.into_iter().map(Some).collect();
        let kept = kept.into_iter().map(|at| {
            let region = regions[at].take();
            let mut region = region.expect("同じ領域を2回残さない");
            let labelled = region.labels.iter_mut().flat_map(|part| &mut part.regions);
            for id in labelled.chain(&mut region.same_range) {
                *id = numbers[id.0 as usize];
            }
            region.same_range.sort_unstable();
            region
        });
        let kept = kept.collect();

        let mut drops = state.boundary_drops;
        drops.sort_by_key(|drop| order(drop.entry, drop.range));
        BlockMatches::new(state.at, drops, kept, listed)
    }

    /// 照合の木に変えた定義を評価し、領域を状態に足す。
    fn search(&self, state: &mut BlockState<'_>, entry: EntryId, translated: &Translated) -> Found {
        let (references, ids): (Vec<_>, Vec<_>) = translated
            .references
            .iter()
            .map(|reference| self.referred(&state.found, &state.regions, reference))
            .unzip();
        let search = Search {
            len: state.units.len() as u32,
            regexes: &self.parts.regexes,
            streams: &state.streams,
            folds: translated.folds,
            texts: &state.texts,
            classes: &state.classes,
            references: &references,
        };
        let pattern = &translated.pattern;
        let mut matches = match only_reference(pattern) {
            Some(reference) => references[reference.0 as usize].to_vec(),
            None => search.matches(pattern),
        };
        if matches.is_empty() {
            return Found::default();
        }

        let entry_at = &self.list.entries[entry.0 as usize];
        let conditions = &entry_at.definition.definition.conditions;
        let boundary_none = conditions.contains(&Condition::Boundary(Boundary::None));
        let alnum = (!boundary_none).then_some(&state.alnum);
        let mut tests: Vec<_> = conditions.iter().zip(&translated.values).collect();
        // 値の範囲を求める条件は時間がかかるので、一致を減らした後に調べる。
        tests.sort_by_key(|(_, value)| value.is_some());
        for (condition, value) in tests {
            if matches.is_empty() {
                return Found::default();
            }
            let sentence = matches!(
                condition,
                Condition::Start(StartEdge::Sentence) | Condition::End(EndEdge::Sentence)
            );
            let sentence = sentence.then(|| {
                &*state.sentence.get_or_insert_with(|| {
                    let [ends, brackets] = [self.sentence_end, self.bracket]
                        .map(|used| used.map_or(&[][..], |at| &state.found[at.0 as usize].spans));
                    Edges::sentences(&state.units, ends, brackets)
                })
            });
            retain(
                &mut matches,
                condition,
                value.as_ref(),
                &search,
                alnum,
                &state.paragraph,
                sentence,
            );
        }
        let drops = take_boundary_drops(&mut matches, &search, pattern, alnum);
        if entry_at.state == EntryState::Effective {
            let drops = drops.into_iter().map(|(start, end)| BoundaryDrop {
                entry,
                range: state.units.span(start..end),
            });
            state.boundary_drops.extend(drops);
        }
        if matches.is_empty() {
            return Found::default();
        }

        let labels = search.labels(pattern, &matches);
        let same_ranges = search.same_ranges(pattern);
        let id = |reference: ReferenceId, at: usize| ids[reference.0 as usize][at];
        let mut found = Vec::with_capacity(matches.len());
        for (&span, labels) in matches.iter().zip(labels) {
            let labels = labels.into_iter().map(|label| {
                let used = label.used.into_iter().map(|used| match used {
                    Used::Region { reference, at } => id(reference, at),
                    Used::Unit { class, at } => {
                        let known = state.unit_regions.entry((class, at));
                        *known.or_insert_with(|| {
                            let unit = bare_region(&state.units, class, (at, at + 1));
                            add(&mut state.regions, unit)
                        })
                    }
                });
                LabelledPart {
                    label: label.label.clone(),
                    range: state.units.span(label.span.0..label.span.1),
                    regions: used.collect(),
                }
            });
            let labels = labels.collect();
            let same = same_ranges.regions(span).iter();
            let mut same_range: Vec<_> = same.map(|same| id(same.reference, same.at)).collect();
            same_range.sort_unstable();
            same_range.dedup();
            let region = Region {
                labels,
                same_range,
                ..bare_region(&state.units, entry, span)
            };
            found.push(add(&mut state.regions, region));
        }
        Found {
            spans: matches,
            ids: found,
        }
    }

    /// 参照に一致させる、属性の条件を満たす領域の範囲と番号。
    fn referred<'s>(
        &self,
        found: &'s [Found],
        regions: &[Region],
        reference: &Reference,
    ) -> (Cow<'s, [Span]>, Cow<'s, [RegionId]>) {
        let Some(target) = reference.target else {
            return Default::default();
        };
        let Found { spans, ids } = &found[target.0 as usize];
        if reference.filter.is_empty() {
            return (spans.into(), ids.into());
        }
        let lookup = |id: RegionId| &regions[id.0 as usize];
        let all = spans.iter().zip(ids);
        let kept = all.filter(|&(_, &id)| {
            attributes::satisfies(&self.list, lookup(id), &reference.filter, lookup)
        });
        let (spans, ids): (Vec<_>, Vec<_>) = kept.unzip();
        (spans.into(), ids.into())
    }
}

/// マッチの全体が、繰り返しのない参照1つなら、その参照。組み込みの文字クラスへの参照は含まない。
fn only_reference(mut pattern: &Node) -> Option<ReferenceId> {
    while let Node::Labelled { node, .. } = pattern {
        pattern = node;
    }
    match pattern {
        Node::Spans(leaves) => match leaves[..] {
            [Leaf::Reference(reference)] => Some(reference),
            _ => None,
        },
        _ => None,
    }
}

/// ラベル、部品、情報のない領域。
fn bare_region(units: &UnitText<'_>, entry: EntryId, (start, end): Span) -> Region {
    Region {
        entry,
        range: units.span(start..end),
        labels: Vec::new(),
        same_range: Vec::new(),
        info: Vec::new(),
    }
}

/// 結果に並べる順。
fn order(entry: EntryId, range: TextSpan) -> (usize, Reverse<usize>, EntryId) {
    (range.start, Reverse(range.end), entry)
}

fn add(regions: &mut Vec<Region>, region: Region) -> RegionId {
    regions.push(region);
    RegionId(regions.len() as u32 - 1)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::AttributeValue;
    use super::super::testing::{entry_id, load};
    use super::*;
    use crate::overlay::DefinitionList;

    /// 本文のすべてのブロックの結果。
    struct Evaluated {
        list: Arc<DefinitionList>,
        document: Document,
        blocks: Vec<BlockMatches>,
    }

    impl Evaluated {
        fn new(layers: &[&str], markdown: &str) -> Self {
            let (list, document) = load(layers, markdown);
            let matcher = Matcher::new(Arc::clone(&list));
            let blocks = document.blocks();
            let blocks = blocks
                .map(|at| matcher.match_block(&document, at))
                .collect();
            Self {
                list,
                document,
                blocks,
            }
        }

        fn text(&self, matches: &BlockMatches, range: TextSpan) -> &str {
            let text = self.document.block(matches.block).text.as_ref();
            &text.map_or("", |text| text.as_str())[range.start..range.end]
        }

        fn name(&self, id: EntryId) -> &str {
            let entry = &self.list.entries[id.0 as usize];
            entry.definition.definition.name.as_str()
        }

        /// `name` の有効な定義の領域。
        fn regions(&self, name: &str) -> Vec<(&BlockMatches, &Region)> {
            let id = entry_id(&self.list, name);
            let regions = self.blocks.iter().flat_map(|matches| {
                let regions = matches.regions().iter();
                regions.map(move |region| (matches, region))
            });
            regions.filter(|(_, region)| region.entry == id).collect()
        }

        /// `name` の有効な定義の領域の文字列。
        fn hits(&self, name: &str) -> Vec<&str> {
            let regions = self.regions(name).into_iter();
            regions
                .map(|(matches, region)| self.text(matches, region.range))
                .collect()
        }

        /// 落ちた一致の、定義の名前と文字列。
        fn drops(&self) -> Vec<(&str, &str)> {
            let drops = self.blocks.iter().flat_map(|matches| {
                let drops = matches.boundary_drops.iter();
                drops.map(move |drop| (self.name(drop.entry), self.text(matches, drop.range)))
            });
            drops.collect()
        }

        /// 領域と、そこからたどれる領域。定義の番号によらない形にする。
        fn show(&self, matches: &BlockMatches, region: &Region) -> String {
            let all = |ids: &[RegionId]| {
                let mut shown: Vec<_> = ids
                    .iter()
                    .map(|&id| self.show(matches, matches.region(id)))
                    .collect();
                shown.sort();
                shown.join(" ")
            };
            let labels = region.labels.iter().map(|part| {
                let text = self.text(matches, part.range);
                format!("${}={text}<{}>", part.label.as_str(), all(&part.regions))
            });
            let attributes = attributes::attributes(&self.list, region);
            let attributes = attributes.map(|attribute| match attribute.value {
                AttributeValue::Info { name, value } => format!("{}:{value}", name.as_str()),
                AttributeValue::Instruction(instruction) => format!("{instruction:?}"),
            });
            format!(
                "{}@{}..{} {} [{}] ({})",
                self.name(region.entry),
                region.range.start,
                region.range.end,
                labels.collect::<String>(),
                attributes.collect::<Vec<_>>().join(" "),
                all(&region.same_range),
            )
        }

        /// ブロックごとの、すべての領域と落ちた一致。
        fn show_all(&self) -> Vec<(Vec<String>, Vec<String>)> {
            let blocks = self.blocks.iter().map(|matches| {
                let regions = matches.regions().iter();
                let mut regions: Vec<_> =
                    regions.map(|region| self.show(matches, region)).collect();
                regions.sort();
                let drops = matches.boundary_drops.iter();
                let mut drops: Vec<_> = drops
                    .map(|drop| format!("{}@{:?}", self.name(drop.entry), drop.range))
                    .collect();
                drops.sort();
                (regions, drops)
            });
            blocks.collect()
        }
    }

    #[track_caller]
    fn assert_hits(rules: &str, markdown: &str, expected: &[&str]) {
        let found = Evaluated::new(&[rules], markdown);
        assert_eq!(found.hits("x"), expected, "{rules} {markdown:?}");
    }

    #[test]
    fn a_single_reference_keeps_nested_regions_and_drops_only_what_the_conditions_exclude() {
        let rules = "表題 : /『[^』]*』/ :\nbracket : bracket not-in=表題 :\n";
        let found = Evaluated::new(&[rules], "「あ（い「う」）」と『「表」題』");
        assert_eq!(
            found.hits("bracket"),
            ["「あ（い「う」）」", "（い「う」）", "「う」"]
        );
        for (matches, region) in found.regions("bracket") {
            let [original] = region.same_range[..] else {
                panic!("{region:?}");
            };
            let original = matches.region(original);
            let previous = found.list.entries[region.entry.0 as usize].previous;
            assert_eq!(Some(original.entry), previous);
            assert_eq!(original.range, region.range);
            assert_eq!(original.info.len(), 1);
            assert_eq!(region.info, []);
        }
    }

    #[test]
    fn a_single_reference_with_a_filter_a_group_or_a_label_still_takes_every_region() {
        let body = "「あ『い「う」』」";
        assert_hits("x : bracket[kind=\"「」\"] :", body, &[body, "「う」"]);
        assert_hits("x : ((bracket)) :", body, &[body, "『い「う」』", "「う」"]);

        let rules = "x : bracket[kind=\"「」\"]$b : 種類$b=\"声\"\n";
        let found = Evaluated::new(&[rules], body);
        assert_eq!(found.hits("x"), [body, "「う」"]);
        for (matches, region) in found.regions("x") {
            let [label] = &region.labels[..] else {
                panic!("{region:?}");
            };
            assert_eq!(label.range, region.range);
            assert_eq!(label.regions, region.same_range);
            assert_eq!(matches.region(label.regions[0]).range, region.range);
        }
    }

    #[test]
    fn a_repeated_reference_or_a_choice_takes_the_leftmost_longest_regions() {
        let body = "「あ『い』」『う』";
        assert_hits("x : bracket{1,1} :", body, &["「あ『い』」", "『う』"]);
        assert_hits("x : bracket | \"い\" :", body, &["「あ『い』」", "『う』"]);
        assert_hits("x : bracket bracket :", body, &[body]);
    }

    #[test]
    fn a_single_reference_to_a_char_class_takes_every_char() {
        let found = Evaluated::new(&["x : digit :\n"], "A１2番");
        assert_eq!(found.hits("x"), ["１", "2"]);
        assert_eq!(found.drops(), []);
        assert!(
            found
                .regions("x")
                .iter()
                .all(|(_, x)| x.same_range.is_empty())
        );
        assert_hits("x : digit[分類] :", "A12番", &[]);
    }

    #[test]
    fn a_match_excluded_by_a_condition_is_not_searched_again() {
        let rules = "x : kanji{1,} length=2..4 :";
        assert_hits(rules, "漢字漢字漢字", &[]);
        assert_hits(rules, "漢字漢字漢字と漢字と漢", &["漢字"]);
        // 落ちた `ああ` の終わりから探すので、2文字目からの `ああ` は見つからない。
        assert_hits("x : \"ああ\" not-preceded-by=\"「\" :", "「あああ", &[]);
    }

    #[test]
    fn matches_dropped_only_by_the_alphanumeric_boundary_are_returned() {
        let rules = concat!(
            "略語 : \"AI\" :\n",
            "段落頭 : \"AI\" start=paragraph :\n",
            "二桁 : digit{2,2} :\n",
            "残す : \"AI\" boundary=none :\n",
        );
        let found = Evaluated::new(&[rules], "MAILとAIと123");
        assert_eq!(found.hits("略語"), ["AI"]);
        assert_eq!(found.hits("段落頭"), [""; 0]);
        assert_eq!(found.hits("残す"), ["AI", "AI"]);
        assert_eq!(found.hits("二桁"), [""; 0]);
        assert_eq!(found.drops(), [("略語", "AI"), ("二桁", "12")]);
    }

    #[test]
    fn a_match_dropped_by_the_alphanumeric_boundary_uses_its_text() {
        let found = Evaluated::new(&["x : \"AA\" :\n"], "AAA");
        assert_eq!(found.drops(), [("x", "AA")]);
    }

    #[test]
    fn a_redefinition_refers_to_the_previous_regions() {
        let layers = [
            "人物 : \"岡本\" | \"AI\" : 分類=\"人\"\n",
            "人物 : 人物 | \"保本\" : 分類=\"敵\"\nx : 人物 \"様\" :\n",
        ];
        let found = Evaluated::new(&layers, "岡本様と保本様とMAIL");
        assert_eq!(found.hits("人物"), ["岡本", "保本"]);
        assert_eq!(found.hits("x"), ["岡本様", "保本様"]);
        // 定義し直される前の定義の、落ちた一致は返さない。
        assert_eq!(found.drops(), []);
        let same: Vec<_> = found.regions("人物");
        let same: Vec<_> = same.iter().map(|(_, x)| x.same_range.len()).collect();
        assert_eq!(same, [1, 0]);
    }

    #[test]
    fn a_char_class_can_be_redefined_and_used_in_a_repeat() {
        let rules = "digit : digit | \"〇\" :\nx : digit{4,4} :\n";
        let found = Evaluated::new(&[rules], "2024と二〇〇〇〇年");
        assert_eq!(found.hits("x"), ["2024", "〇〇〇〇"]);
        assert_eq!(found.hits("digit").len(), 8);
    }

    #[test]
    fn a_reference_to_a_disabled_definition_matches_nothing() {
        let layers = [
            concat!(
                "敵 : \"魔王\" :\n",
                "x : 敵 | \"岡本\" :\n",
                "後 : 敵 \"様\" :\n",
                "外 : \"魔王\" not-in=敵 :\n",
                "内 : \"魔王\" in=敵 :\n",
            ),
            "敵 : :\n",
        ];
        let found = Evaluated::new(&layers, "魔王様と岡本");
        assert_eq!(found.hits("x"), ["岡本"]);
        assert_eq!(found.hits("後"), [""; 0]);
        assert_eq!(found.hits("外"), ["魔王"]);
        assert_eq!(found.hits("内"), [""; 0]);
    }

    #[test]
    fn a_match_can_cross_inline_markup_but_not_a_paragraph() {
        let markdown = "[岡本](https://example.com/)太郎と**岡**本\n\n岡\n\n本\n";
        let found = Evaluated::new(&["x : \"岡本太郎\" | \"岡本\" :\n"], markdown);
        assert_eq!(found.hits("x"), ["岡本太郎", "岡本"]);
        let (matches, region) = found.regions("x")[0];
        assert_eq!((region.range.start, region.range.end), (0, 12));
        assert_eq!(found.document.locate(matches.block, region.range).len(), 2);
    }

    #[test]
    fn ranges_are_returned_in_the_positions_of_the_original_text() {
        let found = Evaluated::new(&["x : \"ガ1\" :\n"], "あｶﾞ１か\u{3099}");
        let [(_, region)] = found.regions("x")[..] else {
            panic!("1つだけ一致する");
        };
        assert_eq!((region.range.start, region.range.end), (3, 12));
    }

    #[test]
    fn overlapping_matches_of_different_definitions_are_independent() {
        let rules = "姓 : \"岡本\" :\n名 : \"本太郎\" :\n全 : \"岡本太郎\" :\n";
        let found = Evaluated::new(&[rules], "岡本太郎");
        let hits = ["姓", "名", "全"].map(|name| found.hits(name));
        assert_eq!(hits, [["岡本"], ["本太郎"], ["岡本太郎"]]);
    }

    #[test]
    fn an_attribute_filter_looks_into_the_parts_with_the_same_range() {
        let rules = concat!(
            "勇者 : \"岡本\" : 分類=\"味方\"\n",
            "魔王 : \"保本\" : 分類=\"敵\"\n",
            "人物 : 勇者 | 魔王 :\n",
            "x : 人物[分類=\"敵\"] \"様\" :\n",
            "敵の横 : \"様\" not-preceded-by=人物[分類=\"敵\"] :\n",
        );
        let found = Evaluated::new(&[rules], "岡本様、保本様");
        assert_eq!(found.hits("x"), ["保本様"]);
        assert_eq!(found.hits("敵の横"), ["様"]);
        assert_eq!(found.regions("敵の横")[0].1.range.start, 6);
    }

    #[test]
    fn labels_and_same_ranges_reach_the_regions_of_the_filtered_reference() {
        let rules = concat!(
            "勇者 : \"岡本\" : 分類=\"味方\"\n",
            "魔王 : \"保本\" | \"魔王\" : 分類=\"敵\"\n",
            "人物 : 勇者 | 魔王 :\n",
            "x : (人物[分類=\"敵\"] | 魔王 | \"魔王\"){1,}$p :\n",
        );
        let found = Evaluated::new(&[rules], "岡本保本魔王と魔王");
        assert_eq!(found.hits("x"), ["保本魔王", "魔王"]);
        let used = found.regions("x").into_iter().map(|(matches, region)| {
            let part = &region.labels[0];
            assert_eq!(part.range, region.range);
            let named = |ids: &[RegionId]| -> Vec<_> {
                let regions = ids.iter().map(|&id| matches.region(id));
                regions
                    .map(|used| (found.name(used.entry), found.text(matches, used.range)))
                    .collect()
            };
            assert!(region.same_range.is_sorted());
            (named(&part.regions), named(&region.same_range))
        });
        assert_eq!(
            used.collect::<Vec<_>>(),
            [
                (vec![("人物", "保本"), ("人物", "魔王")], vec![]),
                (
                    vec![("人物", "魔王")],
                    vec![("魔王", "魔王"), ("人物", "魔王")]
                ),
            ]
        );
    }

    #[test]
    fn the_same_region_used_by_two_references_is_listed_once() {
        let rules = "人 : \"岡本\" :\nx : 人 | 人 \"様\"{0,1} | 人{1,} :\n";
        let found = Evaluated::new(&[rules], "岡本");
        assert_eq!(found.regions("x")[0].1.same_range.len(), 1);
    }

    #[test]
    fn chars_of_a_class_become_shared_regions_only_when_labelled() {
        let rules = "x : kanji{1,}$k :\ny : kanji$a kanji$b :\nz : kanji{2,2} | kanji :\n";
        let found = Evaluated::new(&[rules], "岡本");
        let labels = |name| {
            let (_, region) = found.regions(name)[0];
            let labels = region.labels.iter();
            labels
                .flat_map(|part| part.regions.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("x").len(), 2);
        assert_eq!(labels("x"), labels("y"));
        let chars = labels("x").into_iter().map(|id| found.blocks[0].region(id));
        let chars = chars.map(|unit| (found.name(unit.entry), unit.range.start));
        assert_eq!(chars.collect::<Vec<_>>(), [("kanji", 0), ("kanji", 3)]);
        assert_eq!(found.regions("kanji").len(), 0);

        let unlabelled = Evaluated::new(&["x : kanji :\n"], "岡本");
        assert_eq!(unlabelled.regions("kanji").len(), 0);
        assert!(
            unlabelled
                .regions("x")
                .iter()
                .all(|(_, x)| x.same_range.is_empty())
        );
    }

    #[test]
    fn a_label_without_a_range_is_left_out() {
        let rules = "x : \"岡本\"$a (\"様\"{0,1})$b (\"と\" | 人$c) :\n人 : \"殿\" :\n";
        let found = Evaluated::new(&[rules], "岡本と");
        let (_, region) = found.regions("x")[0];
        let labels = region.labels.iter().map(|part| part.label.as_str());
        assert_eq!(labels.collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn sentences_follow_the_effective_sentence_end_and_bracket() {
        let body = "「行く。岡本」と。岡本…岡本";
        let start = |rules: &str| {
            let rules = format!("x : \"岡本\" start=sentence :\n{rules}");
            let found = Evaluated::new(&[&rules], body);
            let regions = found.regions("x").into_iter();
            let starts = regions.map(|(_, x)| body[..x.range.start].chars().count());
            starts.collect::<Vec<_>>()
        };
        assert_eq!(start(""), [9]);
        assert_eq!(start("sentence_end : sentence_end | \"…\" :\n"), [9, 12]);
        assert_eq!(start("sentence_end : :\n"), [0; 0]);
        assert_eq!(start("bracket : :\n"), [4, 9]);
        assert_eq!(start("bracket : bracket has=\"無\" :\n"), [4, 9]);
    }

    #[test]
    fn a_block_without_text_has_an_empty_body_block_region() {
        let rules = concat!(
            "場面 : body.block block=scene-break start=paragraph end=sentence length=0..0 :\n",
            "x : 場面 | \"岡本\" :\n",
            "段落 : body.block has=\"岡本\" :\n",
            "文字 : any{0,} :\n",
        );
        let found = Evaluated::new(&[rules], "　岡本\n\n---\n\n保本\n");
        assert_eq!(found.hits("場面"), [""]);
        assert_eq!(found.hits("x"), ["岡本", ""]);
        assert_eq!(found.hits("段落"), ["　岡本"]);
        assert_eq!(found.hits("文字"), ["　岡本", "保本"]);
        assert_eq!(found.hits("body.block").len(), found.blocks.len());
        let (matches, region) = found.regions("x")[1];
        assert_eq!(
            found.name(matches.region(region.same_range[0]).entry),
            "場面"
        );
    }

    #[test]
    fn a_place_condition_excludes_the_whole_block() {
        let rules = "x : \"岡本\" block=heading level=1 :\ny : \"岡本\" not-in=x :\n";
        let found = Evaluated::new(&[rules], "# 岡本\n\n岡本\n");
        assert_eq!((found.hits("x").len(), found.hits("y").len()), (1, 1));
        assert_ne!(found.regions("x")[0].0.block, found.regions("y")[0].0.block);
    }

    #[test]
    fn grouping_and_expectation_do_not_narrow_the_matches() {
        assert_hits(
            "x : \"岡本\" group=term expect=match :",
            "岡本と岡本",
            &["岡本", "岡本"],
        );
    }

    const LINES: [&str; 8] = [
        "人物 : 勇者 | \"保本\" : 分類=\"人\"",
        "勇者 : \"岡本\" | \"AI\" : 職=\"剣\"",
        "敬称 : \"様\" | \"殿\" :",
        "呼び : 人物[分類=\"人\"]$n any{0,1} 敬称$k not-in=bracket length=2..4 : 種=\"呼\"",
        "文頭 : 人物 start=sentence not-followed-by=敬称 has=\"本\" :",
        "sentence_end : sentence_end | \"…\" :",
        "漢 : kanji{1,}$c length=2.. in=文 :",
        "文 : /[^。]+/ :",
    ];
    const BODY: &str = "岡本様…岡本はAI殿と「保本様」へ。MAIL\n\n---\n\n保本 殿。岡本太郎";

    #[test]
    fn the_order_of_lines_and_conditions_does_not_change_the_result() {
        let mut lines = LINES.map(str::to_owned);
        let expected = Evaluated::new(&[&lines.join("\n")], BODY);
        assert_eq!(expected.hits("呼び"), ["岡本様", "AI殿", "保本 殿"]);
        assert_eq!(expected.hits("文頭"), ["岡本", "保本", "岡本"]);
        assert_eq!(expected.drops(), [("勇者", "AI")]);
        let expected = expected.show_all();
        for (from, to) in [
            ("not-in=bracket length=2..4", "length=2..4 not-in=bracket"),
            (
                "start=sentence not-followed-by=敬称 has=\"本\"",
                "has=\"本\" not-followed-by=敬称 start=sentence",
            ),
            ("length=2.. in=文", "in=文 length=2.."),
        ] {
            lines = lines.map(|line| line.replacen(from, to, 1));
            for _ in 0..lines.len() {
                lines.rotate_left(1);
                assert_eq!(
                    Evaluated::new(&[&lines.join("\n")], BODY).show_all(),
                    expected
                );
            }
            lines.reverse();
        }
    }

    #[test]
    fn running_the_definitions_in_two_calls_gives_the_same_result() {
        let (list, document) = load(&[&LINES.join("\n")], BODY);
        let matcher = Matcher::new(list);
        for at in document.blocks() {
            let split_at = |count| {
                let (first, rest) = matcher.order.split_at(count);
                let mut state = matcher.begin(&document, at);
                matcher.run(&mut state, first);
                matcher.run(&mut state, rest);
                matcher.finish(state)
            };
            let whole = split_at(0);
            for count in 1..=matcher.order.len() {
                assert_eq!(split_at(count), whole);
            }
        }
    }
}
