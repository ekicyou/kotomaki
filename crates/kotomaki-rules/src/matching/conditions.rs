//! 位置・長さ・段落と文の条件。
// 1つのブロックの評価をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::cell::LazyCell;

use crate::model::{Condition, EndEdge, StartEdge};
use crate::normalize::UnitText;

use super::pattern::{Leaf, Node};
use super::positions::PositionSet;
use super::search::{Search, Span};
use super::sentences::Edges;

/// 本文の英数字の連なり。英数字の前後の条件を、一致の長さによらない時間で判定する。
pub(super) struct AlnumRuns {
    /// 本文の終わりまでの位置ごとの、そこから続く英数字の終わり。英数字でなければ、その位置。
    ends: Vec<u32>,
}

impl AlnumRuns {
    /// 本文の全角の英数字も、英数字とみなす。結合文字の付いた文字は、英数字とみなさない。
    pub fn new(units: &UnitText<'_>) -> Self {
        let mut ends: Vec<u32> = (0..=units.len() as u32).collect();
        for at in (0..units.len()).rev() {
            if units.plain(at).is_some_and(|c| c.is_ascii_alphanumeric()) {
                ends[at] = ends[at + 1];
            }
        }
        Self { ends }
    }

    /// 範囲の全体が英数字で、直前か直後の1文字も英数字か。
    fn cuts(&self, (start, end): Span) -> bool {
        let alnum = |at: u32| self.ends[at as usize] > at;
        end <= self.ends[start as usize] && (start > 0 && alnum(start - 1) || alnum(end))
    }
}

/// 英数字の前後の条件で落ちた一致を、`matches` から取り出して返す。
///
/// `alnum` は、定義に `boundary=none` があれば `None` にする。
pub(super) fn take_boundary_drops(
    matches: &mut Vec<Span>,
    search: &Search<'_>,
    pattern: &Node,
    alnum: Option<&AlnumRuns>,
) -> Vec<Span> {
    let is_dropped = boundary(search, pattern, alnum);
    matches.extract_if(.., |span| is_dropped(*span)).collect()
}

/// `node` が一致した範囲が、英数字の前後の条件で落ちるか。
fn boundary<'a>(
    search: &'a Search<'_>,
    node: &'a Node,
    alnum: Option<&'a AlnumRuns>,
) -> impl Fn(Span) -> bool + 'a {
    let same = LazyCell::new(|| search.same_ranges(node));
    move |span| alnum.is_some_and(|runs| runs.cuts(span)) && !same.has_unrepeated(span)
}

/// 部品、段落、文との位置の条件と `length` を満たす一致だけを残す。ほかの条件では、何も落とさない。
///
/// `value` は、`condition` に対応する `Translated::values` の要素である。`alnum` は `take_boundary_drops` と同じ。
/// `sentence` は、`condition` が `start=sentence` か `end=sentence` でなければ `None` でよい。
pub(super) fn retain(
    matches: &mut Vec<Span>,
    condition: &Condition,
    value: Option<&Node>,
    search: &Search<'_>,
    alnum: Option<&AlnumRuns>,
    paragraph: &Edges,
    sentence: Option<&Edges>,
) {
    let test: fn(&ValueRanges, Span) -> bool = match condition {
        Condition::In(_) => |values, span| values.any_around(span),
        Condition::NotIn(_) => |values, span| !values.any_around(span),
        Condition::Has(_) => |values, span| values.any_inside(span),
        Condition::NotHas(_) => |values, span| !values.any_inside(span),
        Condition::Before(_) => |values, (_, end)| values.any_from(end),
        Condition::NotBefore(_) => |values, (_, end)| !values.any_from(end),
        Condition::After(_) => |values, (start, _)| values.any_until(start),
        Condition::NotAfter(_) => |values, (start, _)| !values.any_until(start),
        Condition::NotPrecededBy(_) => |values, (start, _)| !values.ends.contains(start),
        Condition::NotFollowedBy(_) => |values, (_, end)| !values.starts.contains(end),
        Condition::Start(StartEdge::Paragraph) => {
            matches.retain(|&(start, _)| paragraph.starts.contains(start));
            return;
        }
        Condition::End(EndEdge::Paragraph) => {
            matches.retain(|&(_, end)| paragraph.ends.contains(end));
            return;
        }
        Condition::Start(StartEdge::Sentence) => {
            let sentence = sentence.expect("文の区切りを使う条件である");
            matches.retain(|&(start, _)| sentence.starts.contains(start));
            return;
        }
        Condition::End(EndEdge::Sentence) => {
            let sentence = sentence.expect("文の区切りを使う条件である");
            matches.retain(|&(_, end)| sentence.ends.contains(end));
            return;
        }
        Condition::Length(length) => {
            matches.retain(|&(start, end)| {
                length.min.is_none_or(|min| min <= end - start)
                    && length.max.is_none_or(|max| end - start <= max)
            });
            return;
        }
        Condition::Start(StartEdge::Bunsetsu)
        | Condition::Fold(_)
        | Condition::Boundary(_)
        | Condition::Block(_)
        | Condition::Level(_)
        | Condition::Anchor(_)
        | Condition::Meta(_)
        | Condition::Scope(_)
        | Condition::Nth(_)
        | Condition::Count(_)
        | Condition::Interval(_)
        | Condition::BlockNth(_)
        | Condition::Group(_)
        | Condition::Expect(_)
        | Condition::Force(_)
        | Condition::Suppress(_) => return,
    };
    if matches.is_empty() {
        return;
    }
    let value = value.expect("部品を値に持つ条件である");
    let values = ValueRanges::of(search, value, alnum);
    matches.retain(|&span| test(&values, span));
}

/// 条件の値の範囲の要約。範囲の数によらず、本文の長さに比例する大きさになる。
pub(super) struct ValueRanges {
    /// 位置ごとの、そこか、それより前から始まる範囲の、最も遠い終わり。
    farthest: Vec<Option<u32>>,
    /// 位置ごとの、そこか、それより後ろから始まる範囲の、最も近い終わり。
    nearest: Vec<Option<u32>>,
    starts: PositionSet,
    ends: PositionSet,
}

impl ValueRanges {
    pub fn new(len: u32, ranges: impl Iterator<Item = Span>) -> Self {
        let mut found = Self {
            farthest: vec![None; len as usize + 1],
            nearest: vec![None; len as usize + 1],
            starts: PositionSet::new(len),
            ends: PositionSet::new(len),
        };
        for (start, end) in ranges {
            let farthest = &mut found.farthest[start as usize];
            *farthest = (*farthest).max(Some(end));
            let nearest = &mut found.nearest[start as usize];
            *nearest = Some(nearest.map_or(end, |nearest| nearest.min(end)));
            found.starts.insert(start);
            found.ends.insert(end);
        }
        for at in 1..=len as usize {
            found.farthest[at] = found.farthest[at].max(found.farthest[at - 1]);
        }
        for at in (0..len as usize).rev() {
            let near = [found.nearest[at], found.nearest[at + 1]];
            found.nearest[at] = near.into_iter().flatten().min();
        }
        found
    }

    fn of(search: &Search<'_>, value: &Node, alnum: Option<&AlnumRuns>) -> Self {
        // 参照の領域だけは、空の範囲も数える。
        if let Node::Spans(leaves) = value
            && let [Leaf::Reference(reference)] = leaves[..]
        {
            let regions = &search.references[reference.0 as usize];
            return Self::new(search.len, regions.iter().copied());
        }
        let is_dropped = boundary(search, value, alnum);
        let ranges = search.all_ranges(value);
        let ranges = ranges.flat_map(|(start, ends)| ends.into_iter().map(move |end| (start, end)));
        Self::new(search.len, ranges.filter(|&span| !is_dropped(span)))
    }

    /// 範囲を含む値の範囲があるか。
    pub fn any_around(&self, (start, end): Span) -> bool {
        self.farthest[start as usize] >= Some(end)
    }

    /// 範囲に含まれる値の範囲があるか。
    fn any_inside(&self, (start, end): Span) -> bool {
        self.nearest[start as usize].is_some_and(|nearest| nearest <= end)
    }

    /// `at` か、それより後ろから始まる値の範囲があるか。
    fn any_from(&self, at: u32) -> bool {
        self.nearest[at as usize].is_some()
    }

    /// `at` か、それより前で終わる値の範囲があるか。
    fn any_until(&self, at: u32) -> bool {
        self.nearest[0].is_some_and(|nearest| nearest <= at)
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::collections::HashMap;

    use super::super::pattern::{Collector, is_class};
    use super::super::plan::{is_placeholder, plan};
    use super::super::testing::{entry_id, load};
    use super::*;
    use crate::builtin::native;
    use crate::normalize::Stream;
    use crate::overlay::EntryId;

    /// `rules` の `x` の、残った一致と、英数字の前後の条件で落ちた一致の文字列。
    fn judge<'a>(rules: &str, body: &'a str) -> [Vec<&'a str>; 2] {
        let (list, document) = load(&[rules], "本文");
        let block = document.blocks().next().unwrap();
        let order = plan(&list).order;
        let mut collector = Collector::default();
        let translate = |&id: &EntryId| (id, collector.translate(&list, id).unwrap());
        let translated: Vec<_> = order.iter().map(translate).collect();
        let parts = collector.finish();
        let units = UnitText::new(body);
        let len = units.len() as u32;
        let streams = parts.keys.iter().map(|&key| {
            let stream = Stream::new(&units, key.0, key.1, &parts.marked);
            (key, stream)
        });
        let streams = streams.collect();
        let texts = parts.literals.scan(&units, &streams);
        let alnum = AlnumRuns::new(&units);
        let paragraph = Edges::paragraph(&units);
        let mut classes = HashMap::new();
        let mut regions: HashMap<EntryId, Vec<Span>> = HashMap::new();
        let mut drops = Vec::new();
        for (id, translated) in &translated {
            let entry = &list.entries[id.0 as usize];
            if is_class(entry) {
                let set = parts.class_units(translated, &units, &streams, &texts);
                classes.insert(*id, set);
                continue;
            }
            let references = translated.references.iter().map(|reference| {
                let target = reference.target.and_then(|target| regions.get(&target));
                Cow::Owned(target.cloned().unwrap_or_default())
            });
            let references: Vec<_> = references.collect();
            let search = Search {
                len,
                regexes: &parts.regexes,
                streams: &streams,
                folds: translated.folds,
                texts: &texts,
                classes: &classes,
                references: &references,
            };
            let mut matches = if is_placeholder(entry) {
                let native = native(entry.definition.definition.name.as_str()).unwrap();
                let found = native(&document, block, &units).into_iter();
                let mut found: Vec<Span> = found
                    .map(|found| units.cover(found.range))
                    .map(|range| (range.start, range.end))
                    .collect();
                found.sort();
                found
            } else {
                search.matches(&translated.pattern)
            };
            let conditions = &entry.definition.definition.conditions;
            let boundary_none = conditions
                .iter()
                .any(|condition| matches!(condition, Condition::Boundary(_)));
            let alnum = (!boundary_none).then_some(&alnum);
            let uses_sentences = conditions.iter().any(|condition| {
                matches!(
                    condition,
                    Condition::Start(StartEdge::Sentence) | Condition::End(EndEdge::Sentence)
                )
            });
            let sentence = uses_sentences.then(|| {
                let [ends, brackets] = ["sentence_end", "bracket"].map(|name| {
                    let entry = list.effective(name);
                    entry.map_or(&[][..], |_| &regions[&entry_id(&list, name)])
                });
                Edges::sentences(&units, ends, brackets)
            });
            for (condition, value) in conditions.iter().zip(&translated.values) {
                let value = value.as_ref();
                let sentence = sentence.as_ref();
                retain(
                    &mut matches,
                    condition,
                    value,
                    &search,
                    alnum,
                    &paragraph,
                    sentence,
                );
            }
            drops = take_boundary_drops(&mut matches, &search, &translated.pattern, alnum);
            regions.insert(*id, matches);
            if *id == entry_id(&list, "x") {
                break;
            }
        }
        [&regions[&entry_id(&list, "x")], &drops].map(|spans| {
            let spans = spans.iter().map(|&(start, end)| units.span(start..end));
            spans.map(|span| &body[span.start..span.end]).collect()
        })
    }

    #[track_caller]
    fn assert_kept(definition: &str, body: &str, expected: &[&str]) {
        let rules = format!(
            "人物 : \"岡本\" | \"岡\" :\n\
             略語 : \"AI\" boundary=none :\n\
             x : {definition} :\n"
        );
        let [kept, _] = judge(&rules, body);
        assert_eq!(kept, expected, "{definition} {body:?}");
    }

    #[track_caller]
    fn assert_dropped(rules: &str, body: &str, kept: &[&str], dropped: &[&str]) {
        assert_eq!(judge(rules, body), [kept, dropped], "{rules} {body:?}");
    }

    #[test]
    fn each_position_condition_and_its_negation_split_the_matches() {
        // 一致ごとに文字を変え、残った一致を見分けられるようにする。
        for (condition, value, body, yes, no) in [
            ("in", "/「[^」]*」/", "1「2」3", "2", "13"),
            ("in", "/[13]/", "1「2」3", "13", "2"),
            ("before", "\"「\"", "1「2」3", "1", "23"),
            ("after", "\"」\"", "1「2」3", "3", "12"),
            ("before", "/[2]/", "1「2」3", "1", "23"),
        ] {
            let split = |text: &'static str| -> Vec<&str> {
                text.split("").filter(|one| !one.is_empty()).collect()
            };
            let x = "/[1-3]/";
            assert_kept(&format!("{x} {condition}={value}"), body, &split(yes));
            assert_kept(&format!("{x} not-{condition}={value}"), body, &split(no));
        }
        for (value, yes, no) in [
            ("\"本\"", &["岡本"][..], &["森"][..]),
            ("\"岡本\"", &["岡本"], &["森"]),
            ("\"岡本と\"", &[], &["岡本", "森"]),
            ("/[本森]/", &["岡本", "森"], &[]),
        ] {
            let x = r#""岡本" | "森""#;
            assert_kept(&format!("{x} has={value}"), "岡本と森", yes);
            assert_kept(&format!("{x} not-has={value}"), "岡本と森", no);
        }
    }

    #[test]
    fn adjacent_parts_drop_the_match_only_when_they_touch_it() {
        let x = r#""岡本""#;
        assert_kept(&format!(r#"{x} not-followed-by="太郎""#), "岡本太郎", &[]);
        assert_kept(
            &format!(r#"{x} not-followed-by="太郎""#),
            "岡本と太郎",
            &["岡本"],
        );
        assert_kept(
            &format!(r#"{x} not-followed-by="本太""#),
            "岡本太",
            &["岡本"],
        );
        assert_kept(&format!(r#"{x} not-preceded-by="新""#), "新岡本", &[]);
        assert_kept(
            &format!(r#"{x} not-preceded-by="新""#),
            "新、岡本",
            &["岡本"],
        );
        assert_kept(
            &format!(r#"{x} not-preceded-by="太郎""#),
            "岡本太郎",
            &["岡本"],
        );
    }

    #[test]
    fn a_reference_gives_only_its_regions_and_a_written_part_gives_every_range() {
        // `人物` の領域は「岡本」だけで、その中の「岡」はない。
        assert_kept(r#""本" after=人物"#, "岡本", &[]);
        assert_kept(r#""本" after=(人物)"#, "岡本", &[]);
        assert_kept(r#""本" after=("岡本" | "岡")"#, "岡本", &["本"]);
        assert_kept(r#""い" after=/あ[いう]*/"#, "あい", &["い"]);
        assert_kept(r#""あ" has=("あ" "い"{0,1})"#, "あい", &["あ"]);
        assert_kept(r#""岡" "様"{0,1} has=("様"{0,1})"#, "岡と岡様", &["岡様"]);
    }

    #[test]
    fn an_empty_region_counts_only_through_a_reference() {
        assert_kept("body.block in=body.block", "", &[""]);
        assert_kept("body.block has=body.block", "", &[""]);
        assert_kept("body.block not-followed-by=body.block", "", &[]);
        assert_kept(r#"body.block in=(body.block | "a")"#, "", &[]);
        assert_kept(r#"body.block in="a""#, "", &[]);
        assert_kept(r#"body.block not-in="a""#, "", &[""]);
    }

    #[test]
    fn a_match_inside_a_longer_alnum_run_is_dropped() {
        for (definition, body, kept, dropped) in [
            (r#""AI""#, "MAIL AI", &["AI"][..], &["AI"][..]),
            (r#""AI""#, "AIと生成AI。", &["AI", "AI"], &[]),
            (r#""AI""#, "ＡＩ１", &[], &["ＡＩ"]),
            (r#""AI""#, "e\u{301}AIé", &["AI"], &[]),
            (r#""AI" boundary=none"#, "MAIL", &["AI"], &[]),
            (r#""岡A""#, "岡AB", &["岡A"], &[]),
            (r#""A" "I""#, "AI", &["AI"], &[]),
            ("digit{2,2}", "1234 12", &["12"], &["12", "34"]),
            ("digit{1,}", "A1", &[], &["1"]),
            ("digit{1,}", "A12", &[], &["12"]),
            ("digit{1,1}", "A1", &[], &["1"]),
            ("digit", "A12", &["1", "2"], &[]),
            ("digit | \"A\"", "A1", &["1"], &["A"]),
        ] {
            assert_dropped(&format!("x : {definition} :\n"), body, kept, dropped);
        }
    }

    #[test]
    fn a_region_of_an_unrepeated_reference_is_not_checked_again() {
        let ai = "略語 : \"AI\" boundary=none :\n";
        for (pattern, kept) in [
            ("略語", true),
            ("(略語)$p", true),
            ("略語 | \"AI\"", true),
            ("\"AI\" | 略語", true),
            ("略語 \"x\"{0,1}", true),
            ("略語{1,1}", false),
            ("略語{1,}", false),
        ] {
            let [yes, no] = if kept {
                [&["AI"][..], &[]]
            } else {
                [&[], &["AI"][..]]
            };
            assert_dropped(&format!("{ai}x : {pattern} :\n"), "MAIL", yes, no);
        }
        assert_dropped(
            "digit : digit | \"〇\" :\nx : digit{4,4} :\n",
            "2024年",
            &["2024"],
            &[],
        );
    }

    #[test]
    fn the_alnum_check_and_fold_apply_to_written_values_but_not_to_references() {
        for (condition, body, kept) in [
            (r#"after="AI""#, "MAIL様", false),
            (r#"after="AI""#, "AI様", true),
            (r#"after="AI" boundary=none"#, "MAIL様", true),
            ("not-after=\"AI\"", "MAIL様", true),
            ("after=/[A-Z]{2,2}/", "MAIL様", false),
            ("after=(digit{1,})", "A12様", false),
            ("after=(digit{1,})", "12様", true),
            ("after=digit", "A12様", true),
            ("after=略語", "MAIL様", true),
            ("after=(略語)", "MAIL様", true),
            (r#"after=(略語 | "x")"#, "MAIL様", true),
            ("after=(略語{1,1})", "MAIL様", false),
            (r#"after="ai""#, "AI様", false),
            (r#"after="ai" fold=case"#, "AI様", true),
        ] {
            let expected = if kept { &["様"][..] } else { &[] };
            assert_kept(&format!("\"様\" {condition}"), body, expected);
        }
    }

    #[test]
    fn length_counts_units() {
        assert_kept("kanji{1,} length=2..4", "漢字漢字漢字", &[]);
        assert_kept(
            "kanji{1,} length=2..4",
            "漢、漢字、漢字漢字",
            &["漢字", "漢字漢字"],
        );
        assert_kept(
            "/[^、]+/ length=2..2",
            "e\u{301}x、ｶﾞ、葛\u{E0100}",
            &["e\u{301}x"],
        );
        assert_kept("kanji{1,} length=2..", "漢、漢字", &["漢字"]);
        assert_kept("kanji{1,} length=..1", "漢、漢字", &["漢"]);
    }

    #[test]
    fn paragraph_edges_skip_the_space_around_the_text() {
        for (condition, body, expected) in [
            ("start=paragraph", "雨。雨", &["雨"][..]),
            ("start=paragraph", "　\t \n雨。雨", &["雨"]),
            ("start=paragraph", "「雨」", &[]),
            ("end=paragraph", "雪。雨 \n", &["雨"]),
            ("end=paragraph", "雪。雨。", &[]),
        ] {
            assert_kept(&format!("\"雨\" | \"雪\" {condition}"), body, expected);
        }
        assert_kept("/　*雨/ start=paragraph", "　　雨", &["　　雨"]);
        assert_kept("/雨。　*/ end=paragraph", "雨。　", &["雨。　"]);
        assert_kept("space start=paragraph", "　 雨　", &["　", " "]);
    }

    #[test]
    fn a_terminator_ends_a_sentence_and_belongs_to_it() {
        let x = "\"岡本\" | \"犯人\" | \"。\"";
        let body = "犯人は岡本。　犯人は岡本";
        assert_kept(&format!("{x} start=sentence"), body, &["犯人", "犯人"]);
        assert_kept(&format!("{x} end=sentence"), body, &["岡本", "。", "岡本"]);
        assert_kept(
            &format!("{x} end=sentence"),
            "犯人は岡本。",
            &["岡本", "。"],
        );
        assert_kept(&format!("{x} end=paragraph"), "犯人は岡本。", &["。"]);
        // 文をまたぐ一致は、始まりと終わりを別々に調べる。
        let across = "/本。　犯/";
        assert_kept(&format!("{across} start=sentence"), body, &[]);
        assert_kept(&format!("{across} end=sentence"), body, &[]);
        assert_kept("/犯.*/ start=sentence end=sentence", body, &[body]);
    }

    #[test]
    fn a_run_of_terminators_cuts_once() {
        let body = "嘘！？本当";
        assert_kept("any start=sentence", body, &["嘘", "本"]);
        assert_kept("any end=sentence", body, &["嘘", "？", "当"]);
        assert_kept("\"嘘！\" end=sentence", body, &[]);
        assert_kept("any start=sentence", "嘘！　？", &["嘘", "　", "？"]);
    }

    #[test]
    fn a_terminator_in_a_bracket_does_not_cut() {
        let body = "「明日は雨だ。」と彼は言った。";
        assert_kept("/[明と]/ start=sentence", body, &[]);
        assert_kept("bracket start=sentence", body, &["「明日は雨だ。」"]);
        assert_kept("/[だた。」]/ end=sentence", body, &["た", "。"]);
        assert_kept("/.+/ start=sentence end=sentence", body, &[body]);
    }

    #[test]
    fn sentences_follow_the_redefined_parts() {
        for (rules, body, expected) in [
            ("bracket : :", "「雨。」雪。", &["「", "」"][..]),
            ("sentence_end : :", "雨。雪。", &["雨"]),
            ("sentence_end : \"♪\" :", "雨。雪♪風", &["雨", "風"]),
            (
                "bracket : /＜[^＞]*＞/ :",
                "＜雨。＞「雪。」",
                &["＜", "」"],
            ),
            ("space : \"_\" :", "　雨。_雪", &["　", "雨", "_"]),
        ] {
            let rules = format!("{rules}\nx : any start=sentence :\n");
            assert_eq!(judge(&rules, body)[0], expected, "{rules} {body:?}");
        }
    }

    #[test]
    fn a_whole_block_is_at_both_edges_with_or_without_text() {
        for edge in ["paragraph", "sentence"] {
            for body in ["", "　字下げ。続き　"] {
                let definition = format!("body.block start={edge} end={edge}");
                assert_kept(&definition, body, &[body]);
            }
        }
    }

    #[test]
    fn conditions_about_other_things_keep_every_match() {
        assert_kept(r#""あ" block=paragraph fold=kana"#, "いあ", &["あ"]);
    }

    /// 種を固定した xorshift の乱数。
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: u32) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % u64::from(limit)) as u32
        }
    }

    #[test]
    fn the_summary_agrees_with_judging_every_range() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        for round in 0..400 {
            let len = random.below(if round % 8 == 0 { 140 } else { 12 });
            let count = random.below(6);
            let ranges = (0..count).map(|_| {
                let start = random.below(len + 1);
                (start, start + random.below(len + 1 - start))
            });
            let ranges: Vec<Span> = ranges.collect();
            let values = ValueRanges::new(len, ranges.iter().copied());
            let any = |test: &dyn Fn(Span) -> bool| ranges.iter().any(|&range| test(range));
            for start in 0..=len {
                for end in start..=len {
                    let span = (start, end);
                    let summary = [
                        values.any_around(span),
                        values.any_inside(span),
                        values.any_from(end),
                        values.any_until(start),
                        values.ends.contains(start),
                        values.starts.contains(end),
                    ];
                    let listed = [
                        any(&|(a, b)| a <= start && end <= b),
                        any(&|(a, b)| start <= a && b <= end),
                        any(&|(a, _)| end <= a),
                        any(&|(_, b)| b <= start),
                        any(&|(_, b)| b == start),
                        any(&|(a, _)| a == end),
                    ];
                    assert_eq!(summary, listed, "{len} {ranges:?} {span:?}");
                }
            }
        }
    }

    #[test]
    fn alnum_runs_agree_with_looking_at_every_unit() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        let pieces = ["A", "ｚ", "0", "９", "é", "e\u{301}", "あ", "-", "_"];
        for _ in 0..300 {
            let units = (0..random.below(9)).map(|_| {
                // 英数字が続く所を多くする。
                let at = random.below(18) as usize;
                pieces[if at < pieces.len() { at } else { at % 4 }]
            });
            let units: Vec<&str> = units.collect();
            let body = units.concat();
            let runs = AlnumRuns::new(&UnitText::new(&body));
            let alnum = |at: usize| units.get(at).is_some_and(|unit| pieces[..4].contains(unit));
            for start in 0..units.len() {
                for end in start + 1..=units.len() {
                    let expected =
                        (start..end).all(alnum) && (start > 0 && alnum(start - 1) || alnum(end));
                    let span = (start as u32, end as u32);
                    assert_eq!(runs.cuts(span), expected, "{body:?} {span:?}");
                }
            }
        }
    }
}
