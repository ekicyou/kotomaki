//! 固定の文字列の索引と走査。
// 探索の処理をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::collections::HashMap;

use aho_corasick::AhoCorasick;

use crate::normalize::{Folds, MarkedChars, Stream, UNASSIGNED, UnitText};

/// 固定の文字列の番号。`Literals::new` に渡した並びの番号である。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct TextId(pub u32);

/// 流れを選ぶ鍵。`Stream::new` に渡す `fold` の組み合わせと、語末の長音をまとめるか。
pub(crate) type StreamKey = (Folds, bool);

/// すべての定義の固定の文字列を、流れごとにまとめた索引。
pub(crate) struct Literals {
    indexes: HashMap<StreamKey, Index>,
    len: usize,
}

/// 1つの流れで探す文字列の索引。
struct Index {
    automaton: AhoCorasick,
    /// オートマトンの中の番号ごとの、文字列の番号。
    ids: Vec<TextId>,
}

impl Literals {
    /// 文字列と `fold` の組から索引を作る。印付きの文字には、先に `marked` で番号を割り当てておく。
    ///
    /// 空の文字列と、U+FFFC を含む文字列は、どこにも一致しない。
    pub fn new(texts: &[(String, Folds)], marked: &MarkedChars) -> Self {
        let mut patterns: HashMap<StreamKey, (Vec<String>, Vec<TextId>)> = HashMap::new();
        for (id, (text, folds)) in (0..).map(TextId).zip(texts) {
            if text.is_empty() || text.contains('\u{FFFC}') {
                continue;
            }
            let encoded = Stream::new(&UnitText::new(text), *folds, false, marked)
                .text()
                .to_owned();
            debug_assert!(!encoded.contains(UNASSIGNED), "{text:?} に番号がない");
            let (encodeds, ids) = patterns.entry((*folds, false)).or_default();
            encodeds.push(encoded);
            ids.push(id);
        }
        let indexes = patterns
            .into_iter()
            .map(|(key, (encodeds, ids))| {
                let automaton = AhoCorasick::new(encodeds)
                    .expect("文字列の長さの合計は、索引の番号の上限（約 21 億）より小さい");
                (key, Index { automaton, ids })
            })
            .collect();
        Self {
            indexes,
            len: texts.len(),
        }
    }

    /// 文字列の番号の順に、本文に現れる1文字の番号の範囲（始まりと終わり）をすべて返す。
    ///
    /// 範囲は始まりの昇順に並び、互いに重なることがある。`streams` には、使う `fold` の流れがすべて要る。
    pub fn scan(&self, streams: &HashMap<StreamKey, Stream>) -> Vec<Vec<(u32, u32)>> {
        let mut ranges = vec![Vec::new(); self.len];
        for (key, index) in &self.indexes {
            let stream = &streams[key];
            for found in index.automaton.find_overlapping_iter(stream.text()) {
                let start = stream.unit_at(found.start());
                let end = stream.unit_at(found.end());
                if let (Some(start), Some(end)) = (start, end) {
                    let id = index.ids[found.pattern().as_usize()];
                    ranges[id.0 as usize].push((start, end));
                }
            }
        }
        ranges
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXACT: Folds = Folds {
        case: false,
        kana: false,
    };
    const CASE: Folds = Folds {
        case: true,
        kana: false,
    };
    const KANA: Folds = Folds {
        case: false,
        kana: true,
    };
    const BOTH: Folds = Folds {
        case: true,
        kana: true,
    };

    fn scan(texts: &[(&str, Folds)], body: &str) -> Vec<Vec<(u32, u32)>> {
        let mut marked = MarkedChars::default();
        for &(text, folds) in texts {
            marked.assign(&UnitText::new(text), folds);
        }
        let texts: Vec<_> = texts.iter().map(|&(t, f)| (t.to_owned(), f)).collect();
        let units = UnitText::new(body);
        let streams = texts
            .iter()
            .map(|&(_, folds)| ((folds, false), Stream::new(&units, folds, false, &marked)))
            .collect();
        Literals::new(&texts, &marked).scan(&streams)
    }

    #[test]
    fn overlapping_texts_are_all_found() {
        assert_eq!(
            scan(
                &[("岡本", EXACT), ("岡本太郎", EXACT), ("太郎", EXACT)],
                "岡本と岡本太郎"
            ),
            [vec![(0, 2), (3, 5)], vec![(3, 7)], vec![(5, 7)]]
        );
    }

    #[test]
    fn a_text_overlapping_itself_is_listed_by_start() {
        assert_eq!(
            scan(&[("ああ", EXACT)], "ああああ"),
            [[(0, 2), (1, 3), (2, 4)]]
        );
    }

    #[test]
    fn same_text_twice_is_found_for_both() {
        assert_eq!(
            scan(&[("AI", EXACT), ("ＡＩ", EXACT)], "のAI"),
            [[(1, 3)], [(1, 3)]]
        );
    }

    #[test]
    fn width_and_split_voicing_do_not_matter() {
        assert_eq!(
            scan(
                &[("ＡI", EXACT), ("ｶﾞス", EXACT), ("か\u{3099}", EXACT)],
                "AＩｶﾞｽガスカ\u{3099}スが"
            ),
            [vec![(0, 2)], vec![(2, 4), (4, 6), (6, 8)], vec![(8, 9)]]
        );
    }

    #[test]
    fn each_text_uses_its_own_folds() {
        let body = "AbabガbがB";
        let found = scan(
            &[
                ("ab", EXACT),
                ("ab", CASE),
                ("がb", EXACT),
                ("がb", KANA),
                ("ガb", CASE),
                ("ガb", BOTH),
            ],
            body,
        );
        assert_eq!(
            found,
            [
                vec![(2, 4)],
                vec![(0, 2), (2, 4)],
                vec![],
                vec![(4, 6)],
                vec![(4, 6)],
                vec![(4, 6), (6, 8)],
            ]
        );
    }

    #[test]
    fn a_match_never_starts_inside_a_char() {
        assert_eq!(scan(&[("葛", EXACT)], "葛\u{E0100}葛"), [[(1, 2)]]);
        assert_eq!(
            scan(
                &[("葛\u{E0100}", EXACT)],
                "\u{100000}葛葛\u{E0101}葛\u{E0100}"
            ),
            [[(3, 4)]],
            "本文の面16の文字は、割り当てた番号と同じでも一致しない"
        );
    }

    #[test]
    fn a_text_with_the_object_mark_never_matches() {
        assert_eq!(
            scan(
                &[
                    ("\u{FFFC}", EXACT),
                    ("a\u{FFFC}b", EXACT),
                    ("a\u{FFFC}\u{301}", EXACT),
                    ("b", EXACT),
                ],
                "a\u{FFFC}ba\u{FFFC}\u{301}"
            ),
            [vec![], vec![], vec![], vec![(2, 3)]]
        );
    }

    #[test]
    fn an_empty_text_never_matches() {
        assert_eq!(
            scan(&[("", EXACT), ("a", EXACT)], "a"),
            [vec![], vec![(0, 1)]]
        );
    }

    #[test]
    fn no_texts_and_an_empty_body_give_no_ranges() {
        assert!(scan(&[], "a").is_empty());
        assert_eq!(scan(&[("a", EXACT)], ""), [[]]);
    }
}
