//! 固定の文字列の索引と走査。

use std::collections::HashMap;

use aho_corasick::AhoCorasick;

use crate::normalize::{
    Folds, MarkedChars, Stream, UNASSIGNED, UnitText, ends_kana_run, is_final_long_vowel,
};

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
    /// オートマトンの中の番号ごとの、文字列の番号と、一致が語末で終わらなければならないか。
    ids: Vec<(TextId, bool)>,
}

impl Literals {
    /// 文字列と鍵の組から索引を作る。印付きの文字には、先に `marked` で番号を割り当てておく。
    ///
    /// 語末の長音をまとめる鍵の文字列は、そのままの形と、まとめた形の両方で探す。
    /// 空の文字列と、U+FFFC を含む文字列は、どこにも一致しない。
    pub fn new(texts: &[(String, StreamKey)], marked: &MarkedChars) -> Self {
        let mut patterns: HashMap<StreamKey, (Vec<String>, Vec<_>)> = HashMap::new();
        for (id, (text, (folds, long_vowel))) in (0..).map(TextId).zip(texts) {
            if text.is_empty() || text.contains('\u{FFFC}') {
                continue;
            }
            let units = UnitText::new(text);
            let mut add = |merged, at_word_end| {
                let encoded = Stream::new(&units, *folds, merged, marked)
                    .text()
                    .to_owned();
                debug_assert!(!encoded.contains(UNASSIGNED), "{text:?} に番号がない");
                let (encodeds, ids) = patterns.entry((*folds, merged)).or_default();
                encodeds.push(encoded);
                ids.push((id, at_word_end));
            };
            add(false, false);
            if *long_vowel {
                add(true, is_final_long_vowel(&units, units.len() - 1, *folds));
            }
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
    /// 範囲は始まり、終わりの昇順に並び、互いに重なることがある。`streams` には、`units` から作った流れが、
    /// 使う鍵ごとに要る。語末の長音をまとめる鍵には、同じ `fold` のまとめない流れも要る。
    pub fn scan(
        &self,
        units: &UnitText<'_>,
        streams: &HashMap<StreamKey, Stream>,
    ) -> Vec<Vec<(u32, u32)>> {
        let mut ranges = vec![Vec::new(); self.len];
        for (key, index) in &self.indexes {
            let stream = &streams[key];
            for found in index.automaton.find_overlapping_iter(stream.text()) {
                let start = stream.unit_at(found.start());
                let end = stream.unit_at(found.end());
                let (Some(start), Some(end)) = (start, end) else {
                    continue;
                };
                let (id, at_word_end) = index.ids[found.pattern().as_usize()];
                if !at_word_end || ends_kana_run(units, end as usize, key.0) {
                    ranges[id.0 as usize].push((start, end));
                }
            }
        }
        for ranges in &mut ranges {
            ranges.sort_unstable();
            ranges.dedup();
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
        let texts: Vec<_> = texts.iter().map(|&(t, f)| (t, (f, false))).collect();
        scan_keys(&texts, body)
    }

    fn scan_keys(texts: &[(&str, StreamKey)], body: &str) -> Vec<Vec<(u32, u32)>> {
        let mut marked = MarkedChars::default();
        for &(text, (folds, _)) in texts {
            marked.assign(&UnitText::new(text), folds);
        }
        let texts: Vec<_> = texts.iter().map(|&(t, key)| (t.to_owned(), key)).collect();
        let units = UnitText::new(body);
        let streams = texts
            .iter()
            .flat_map(|&(_, (folds, long_vowel))| [(folds, false), (folds, long_vowel)])
            .map(|key| (key, Stream::new(&units, key.0, key.1, &marked)))
            .collect();
        Literals::new(&texts, &marked).scan(&units, &streams)
    }

    /// 語末の長音の揺れを認めて探した範囲の、本文の文字列。
    fn long_vowel<'a>(text: &str, folds: Folds, body: &'a str) -> Vec<&'a str> {
        let units = UnitText::new(body);
        scan_keys(&[(text, (folds, true))], body)[0]
            .iter()
            .map(|&(start, end)| {
                let span = units.span(start..end);
                &body[span.start..span.end]
            })
            .collect()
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

    #[test]
    fn a_final_long_vowel_may_be_missing_on_either_side() {
        for (text, body, expected) in [
            ("サーバー管理", "サーバ管理", vec!["サーバ管理"]),
            ("サーバ管理", "サーバー管理", vec!["サーバー管理"]),
            ("サーバー管理", "サーバー管理", vec!["サーバー管理"]),
            ("サーバー", "サーバの", vec!["サーバ"]),
            ("サーバー", "サーバーの", vec!["サーバー"]),
            ("サーバ", "サーバー", vec!["サーバ", "サーバー"]),
            ("サーバー", "ｻｰﾊﾞとｻｰﾊﾞｰ", vec!["ｻｰﾊﾞ", "ｻｰﾊﾞｰ"]),
            ("ｻｰﾊﾞｰ", "サーバ", vec!["サーバ"]),
            (
                "ユーザーとサーバー",
                "ユーザとサーバー",
                vec!["ユーザとサーバー"],
            ),
        ] {
            assert_eq!(
                long_vowel(text, EXACT, body),
                expected,
                "{text} を {body} で探す"
            );
        }
    }

    #[test]
    fn a_missing_long_vowel_must_be_at_the_end_of_a_katakana_run() {
        for (text, body) in [
            ("サーバー", "サーバン"),
            ("サーバー", "サーバン\u{301}"),
            ("サーバー", "サバ"),
            ("サバ", "サーバー"),
            ("サーバー管理", "サーバン管理"),
            ("あー", "あ"),
            ("さーばー", "さーば"),
            ("ー", "サ"),
        ] {
            assert!(
                long_vowel(text, EXACT, body).is_empty(),
                "{text} を {body} で探す"
            );
        }
        assert_eq!(long_vowel("あー", EXACT, "あーあ"), ["あー"]);
    }

    #[test]
    fn the_text_as_written_is_found_inside_a_longer_katakana_run() {
        for body in ["サーバーン", "サーバーー"] {
            assert_eq!(long_vowel("サーバー", EXACT, body), ["サーバー"], "{body}");
        }
    }

    #[test]
    fn kana_fold_judges_the_end_by_hiragana_and_katakana() {
        for (text, body, expected) in [
            ("サーバー", "さーば、", vec!["さーば"]),
            ("さーばー", "サーバとさーばー", vec!["サーバ", "さーばー"]),
            ("サーバー", "サーバの", vec!["サーバ"]),
            ("サーバー", "サーバーの", vec!["サーバー"]),
            ("サーバーの", "サーバの", vec!["サーバの"]),
            ("サーバの", "サーバーの", vec!["サーバーの"]),
            ("サーバー", "サーバント", vec![]),
            ("サーバー", "さーばン", vec![]),
            ("さーばー", "サーバ", vec!["サーバ"]),
            ("サーバ", "さーばー。", vec!["さーば", "さーばー"]),
            ("サーバー", "さーばの", vec![]),
        ] {
            assert_eq!(
                long_vowel(text, KANA, body),
                expected,
                "{text} を {body} で探す"
            );
        }
    }

    #[test]
    fn a_merged_match_never_starts_at_the_long_vowel() {
        assert_eq!(
            scan_keys(&[("ー管理", (EXACT, true))], "サーバー管理"),
            [[(3, 6)]],
            "そのままの形だけが一致する"
        );
    }

    #[test]
    fn long_vowel_ranges_are_sorted_and_only_for_texts_that_ask() {
        assert_eq!(
            scan_keys(
                &[
                    ("サーバ", (EXACT, true)),
                    ("サーバー", (EXACT, false)),
                    ("ABサーバー", (CASE, true)),
                ],
                "サーバーabサーバ"
            ),
            [vec![(0, 3), (0, 4), (6, 9)], vec![(0, 4)], vec![(4, 9)]]
        );
    }
}
