//! 文の区切りを求める。
// 1つのブロックの評価をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use crate::normalize::UnitText;

use super::conditions::ValueRanges;
use super::positions::PositionSet;
use super::search::Span;

/// 段落か文の、始まりと終わりとみなす位置。端の空白の前と後ろの、どちらの位置も含む。
pub(super) struct Edges {
    pub starts: PositionSet,
    pub ends: PositionSet,
}

impl Edges {
    /// 段落の始まりと終わり。
    pub fn paragraph(units: &UnitText<'_>) -> Self {
        Self::sentences(units, &[], &[])
    }

    /// 文の始まりと終わり。文を区切る `sentence_end` の並びの直前も、終わりとみなす。
    ///
    /// 有効な `sentence_end` と `bracket` の領域を渡す。順は問わない。無効にした定義では、空の並びを渡す。
    pub fn sentences(units: &UnitText<'_>, sentence_ends: &[Span], brackets: &[Span]) -> Self {
        let len = units.len() as u32;
        let brackets = ValueRanges::new(len, brackets.iter().copied());
        let cutting = sentence_ends.iter().copied();
        let runs = ValueRanges::new(len, cutting.filter(|&end| !brackets.any_around(end)));
        let in_run = |at: u32| runs.any_around((at, at + 1));
        let is_run_end = |at: u32| at > 0 && in_run(at - 1) && !in_run(at);

        let mut edges = Self {
            starts: PositionSet::new(len),
            ends: PositionSet::new(len),
        };
        let mut only_space = true;
        for at in 0..=len {
            only_space |= is_run_end(at);
            if only_space {
                edges.starts.insert(at);
            }
            only_space &= at < len && is_space(units, at);
        }
        only_space = true;
        for at in (0..=len).rev() {
            only_space &= at == len || is_space(units, at);
            only_space |= is_run_end(at);
            let is_run_start = in_run(at) && (at == 0 || !in_run(at - 1));
            if only_space || is_run_start {
                edges.ends.insert(at);
            }
        }
        edges
    }
}

/// `space` を定義し直しても、ここは変わらない。
fn is_space(units: &UnitText<'_>, at: u32) -> bool {
    matches!(units.plain(at as usize), Some(' ' | '　' | '\t' | '\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn assert_edges(edges: &Edges, starts: &[u32], ends: &[u32]) {
        let found = [&edges.starts, &edges.ends].map(|set| set.iter().collect::<Vec<_>>());
        assert_eq!(found, [starts, ends]);
    }

    #[test]
    fn a_text_without_a_terminator_is_one_sentence() {
        for text in ["　\t雨だ \n", "　\t。だ \n"] {
            let units = UnitText::new(text);
            assert_edges(&Edges::sentences(&units, &[], &[]), &[0, 1, 2], &[4, 5, 6]);
            assert_edges(&Edges::paragraph(&units), &[0, 1, 2], &[4, 5, 6]);
        }
    }

    #[test]
    fn a_text_without_units_starts_and_ends_at_its_only_position() {
        let units = UnitText::new("");
        assert_edges(&Edges::paragraph(&units), &[0], &[0]);
        assert_edges(&Edges::sentences(&units, &[(0, 0)], &[(0, 0)]), &[0], &[0]);
    }

    #[test]
    fn a_space_with_a_combining_mark_is_not_a_space() {
        let units = UnitText::new(" \u{301}雨");
        assert_edges(&Edges::paragraph(&units), &[0], &[2]);
    }

    #[test]
    fn terminators_that_touch_or_overlap_are_one_run() {
        let units = UnitText::new("雨！？…晴");
        let edges = |ends: &[Span]| Edges::sentences(&units, ends, &[]);
        assert_edges(&edges(&[(1, 2), (2, 3), (3, 4)]), &[0, 4], &[1, 4, 5]);
        assert_edges(&edges(&[(2, 4), (1, 3)]), &[0, 4], &[1, 4, 5]);
        assert_edges(&edges(&[(1, 4), (2, 3)]), &[0, 4], &[1, 4, 5]);
        assert_edges(&edges(&[(3, 4), (1, 2)]), &[0, 2, 4], &[1, 2, 3, 4, 5]);
    }

    #[test]
    fn only_a_terminator_wholly_inside_one_bracket_is_ignored() {
        let units = UnitText::new("一二三四五六");
        let edges = |brackets: &[Span]| Edges::sentences(&units, &[(2, 4)], brackets);
        for brackets in [&[(2, 4)][..], &[(4, 6), (0, 5)], &[(3, 4), (1, 4), (0, 2)]] {
            assert_edges(&edges(brackets), &[0], &[6]);
        }
        for brackets in [&[][..], &[(3, 6)], &[(0, 3), (3, 6)]] {
            assert_edges(&edges(brackets), &[0, 4], &[2, 4, 6]);
        }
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

        fn ranges(&mut self, len: u32) -> Vec<Span> {
            let ranges = (0..self.below(5)).map(|_| {
                let start = self.below(len + 1);
                (start, start + self.below((len - start).min(4) + 1))
            });
            ranges.collect()
        }
    }

    #[test]
    fn edges_agree_with_cutting_the_sorted_runs_one_by_one() {
        let mut random = Random(0x9E37_79B9_7F4A_7C15);
        for _ in 0..3000 {
            let len = random.below(12);
            let text: String = (0..len)
                .map(|_| ['雨', '　', '\n'][random.below(3) as usize])
                .collect();
            let (terminators, brackets) = (random.ranges(len), random.ranges(len));

            let mut kept = terminators.clone();
            kept.retain(|&(a, b)| a < b && !brackets.iter().any(|&(c, d)| c <= a && b <= d));
            kept.sort();
            let mut runs: Vec<Span> = Vec::new();
            for (start, end) in kept {
                match runs.last_mut() {
                    Some(run) if start <= run.1 => run.1 = run.1.max(end),
                    _ => runs.push((start, end)),
                }
            }
            let blank = |from: u32, to: u32| {
                let mut inside = text.chars().skip(from as usize).take((to - from) as usize);
                inside.all(|c| c != '雨')
            };
            let starts = (0..=len).filter(|&at| {
                let before = runs.iter().rev().find(|run| run.1 <= at);
                blank(before.map_or(0, |run| run.1), at)
            });
            let ends = (0..=len).filter(|&at| {
                let after = runs.iter().find(|run| at <= run.1);
                blank(at, after.map_or(len, |run| run.1)) || runs.iter().any(|run| run.0 == at)
            });
            let expected = [starts.collect::<Vec<_>>(), ends.collect()];

            let edges = Edges::sentences(&UnitText::new(&text), &terminators, &brackets);
            let found = [edges.starts, edges.ends].map(|set| set.iter().collect::<Vec<_>>());
            assert_eq!(found, expected, "{text:?} {terminators:?} {brackets:?}");
        }
    }
}
