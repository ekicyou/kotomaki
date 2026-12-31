//! 論理テキストを1文字の並びに分け、バイトの位置と対応させる。

use std::ops::Range;

use kotomaki_core::model::TextSpan;
use unicode_normalization::char::{compose, is_combining_mark};

use super::normalize_char;

/// 論理テキストを1文字ごとに分けたもの。結合文字と、合成できる半角の濁点は、前の文字とまとめて1文字とする。
pub(crate) struct UnitText<'a> {
    text: &'a str,
    /// 1文字ごとの始まりのバイト。最後に、文字列の長さを1つ足してある。
    starts: Vec<usize>,
    heads: Vec<Head>,
}

struct Head {
    base: char,
    marks_start: usize,
}

impl<'a> UnitText<'a> {
    /// 文字列を1文字の並びに分ける。
    pub fn new(text: &'a str) -> Self {
        let mut starts = Vec::new();
        let mut heads = Vec::new();
        let mut chars = text.char_indices().peekable();
        while let Some((start, first)) = chars.next() {
            let mut base = normalize_char(first);
            let voiced = chars
                .peek()
                .and_then(|&(_, next)| compose(base, voiced_mark(first, next)?));
            if let Some(voiced) = voiced {
                base = voiced;
                chars.next();
            }
            let marks_start = chars.peek().map_or(text.len(), |&(at, _)| at);
            while chars.next_if(|&(_, c)| is_combining_mark(c)).is_some() {}
            starts.push(start);
            heads.push(Head { base, marks_start });
        }
        starts.push(text.len());
        Self {
            text,
            starts,
            heads,
        }
    }

    /// 1文字の数。
    pub fn len(&self) -> usize {
        self.heads.len()
    }

    /// 1文字の範囲に対応するバイトの範囲。
    pub fn span(&self, range: Range<u32>) -> TextSpan {
        TextSpan {
            start: self.starts[range.start as usize],
            end: self.starts[range.end as usize],
        }
    }

    /// バイトの範囲を含む最も狭い、1文字の範囲。
    pub fn cover(&self, span: TextSpan) -> Range<u32> {
        let start = self.starts.partition_point(|&at| at <= span.start) - 1;
        let end = self.starts.partition_point(|&at| at < span.end);
        start as u32..end as u32
    }

    /// 正規化した先頭の文字。
    pub fn base(&self, at: usize) -> char {
        self.heads[at].base
    }

    /// 先頭の文字に合成できなかった結合文字の並び。
    pub fn marks(&self, at: usize) -> &'a str {
        &self.text[self.heads[at].marks_start..self.starts[at + 1]]
    }

    /// 結合文字のない1文字なら、正規化した文字。
    pub fn plain(&self, at: usize) -> Option<char> {
        self.marks(at).is_empty().then(|| self.base(at))
    }
}

/// `first` の直後の `next` が濁点か半濁点なら、合成に使う結合文字。
fn voiced_mark(first: char, next: char) -> Option<char> {
    match next {
        '\u{3099}' | '\u{309A}' => Some(next),
        'ﾞ' if matches!(first, 'ｦ'..='ﾝ') => Some('\u{3099}'),
        'ﾟ' if matches!(first, 'ｦ'..='ﾝ') => Some('\u{309A}'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1文字ごとの、元の文字列、正規化した先頭の文字、残った結合文字。
    fn split(text: &str) -> Vec<(&str, char, &str)> {
        let units = UnitText::new(text);
        let mut end = 0;
        let split = (0..units.len())
            .map(|at| {
                let span = units.span(at as u32..at as u32 + 1);
                assert_eq!(span.start, end, "{text:?}");
                assert!(span.end > span.start, "{text:?}");
                end = span.end;
                let marks = units.marks(at);
                assert_eq!(
                    units.plain(at),
                    marks.is_empty().then_some(units.base(at)),
                    "{text:?}"
                );
                (&text[span.start..span.end], units.base(at), marks)
            })
            .collect();
        assert_eq!(end, text.len(), "{text:?}");
        split
    }

    #[test]
    fn table_edges_are_single_units() {
        assert_eq!(
            split("０９ｦﾝｰ｡･"),
            [
                ("０", '0', ""),
                ("９", '9', ""),
                ("ｦ", 'ヲ', ""),
                ("ﾝ", 'ン', ""),
                ("ｰ", 'ー', ""),
                ("｡", '｡', ""),
                ("･", '･', ""),
            ]
        );
    }

    #[test]
    fn halfwidth_voiced_marks_join_only_when_composable() {
        assert_eq!(
            split("ｶﾞﾊﾟｳﾞｦﾞ"),
            [
                ("ｶﾞ", 'ガ', ""),
                ("ﾊﾟ", 'パ', ""),
                ("ｳﾞ", 'ヴ', ""),
                ("ｦﾞ", 'ヺ', ""),
            ]
        );
        assert_eq!(split("ｱﾞ"), [("ｱ", 'ア', ""), ("ﾞ", 'ﾞ', "")]);
        assert_eq!(split("ｶﾟ"), [("ｶ", 'カ', ""), ("ﾟ", 'ﾟ', "")]);
        assert_eq!(split("カﾞ"), [("カ", 'カ', ""), ("ﾞ", 'ﾞ', "")]);
        assert_eq!(split("ﾞ"), [("ﾞ", 'ﾞ', "")]);
    }

    #[test]
    fn combining_voiced_marks_compose_with_kana() {
        assert_eq!(split("か\u{3099}"), [("か\u{3099}", 'が', "")]);
        assert_eq!(split("ハ\u{309A}"), [("ハ\u{309A}", 'パ', "")]);
        assert_eq!(split("ｶ\u{3099}"), [("ｶ\u{3099}", 'ガ', "")]);
        assert_eq!(
            split("あ\u{3099}"),
            [("あ\u{3099}", 'あ', "\u{3099}")],
            "合成した文字がない"
        );
    }

    #[test]
    fn other_combining_marks_are_remembered() {
        assert_eq!(
            split("葛\u{E0100}葛e\u{301}é"),
            [
                ("葛\u{E0100}", '葛', "\u{E0100}"),
                ("葛", '葛', ""),
                ("e\u{301}", 'e', "\u{301}"),
                ("é", 'é', ""),
            ]
        );
        assert_eq!(
            split("Ａ\u{301}\u{302}ｶﾞ\u{301}か\u{3099}\u{FE00}"),
            [
                ("Ａ\u{301}\u{302}", 'A', "\u{301}\u{302}"),
                ("ｶﾞ\u{301}", 'ガ', "\u{301}"),
                ("か\u{3099}\u{FE00}", 'が', "\u{FE00}"),
            ]
        );
    }

    #[test]
    fn text_starting_with_a_combining_mark_is_covered() {
        assert_eq!(
            split("\u{301}\u{302}a"),
            [("\u{301}\u{302}", '\u{301}', "\u{302}"), ("a", 'a', "")]
        );
    }

    #[test]
    fn circled_digits_ligatures_and_halfwidth_punctuation_stay_distinct() {
        assert_eq!(
            split("①㍿｡"),
            [("①", '①', ""), ("㍿", '㍿', ""), ("｡", '｡', "")]
        );
    }

    #[test]
    fn unit_ranges_map_to_bytes_and_back() {
        let text = "aｶﾞ葛\u{E0100}。";
        let units = UnitText::new(text);
        assert_eq!(units.len(), 4);
        for start in 0..=4 {
            for end in start..=4 {
                assert_eq!(units.cover(units.span(start..end)), start..end);
            }
        }
        let span = units.span(1..3);
        assert_eq!(&text[span.start..span.end], "ｶﾞ葛\u{E0100}");
    }

    #[test]
    fn partial_byte_ranges_widen_to_whole_units() {
        let units = UnitText::new("aｶﾞ葛\u{E0100}。");
        let cover = |start, end| units.cover(TextSpan { start, end });
        assert_eq!(cover(1, 4), 1..2, "濁点を除いた前半");
        assert_eq!(cover(4, 7), 1..2, "濁点だけ");
        assert_eq!(cover(4, 10), 1..3, "濁点から異体字セレクタの前まで");
        assert_eq!(cover(4, 4), 1..2, "1文字の途中の空の範囲");
        assert_eq!(cover(7, 7), 2..2, "1文字の境の空の範囲");
    }

    #[test]
    fn empty_text_has_no_units() {
        let units = UnitText::new("");
        assert_eq!(units.len(), 0);
        assert_eq!(units.span(0..0), TextSpan { start: 0, end: 0 });
        assert_eq!(units.cover(TextSpan { start: 0, end: 0 }), 0..0);
    }
}
