//! 和文の文字：和文かどうかの判定と、行をつなぐ規則。

/// 和文の文字の符号位置の範囲。小さい順に並べる。
///
/// Unicode の版で結果が変わらないように、表を自分で持つ。
const RANGES: [(char, char); 13] = [
    // 和文で使うダッシュとリーダー
    ('\u{2014}', '\u{2015}'),
    ('\u{2025}', '\u{2026}'),
    // CJK の部首
    ('\u{2E80}', '\u{2FDF}'),
    // CJK の記号と句読点、ひらがな、カタカナ
    ('\u{3000}', '\u{30FF}'),
    // カタカナの拡張
    ('\u{31F0}', '\u{31FF}'),
    // 囲み文字、CJK の互換文字
    ('\u{3200}', '\u{33FF}'),
    // 漢字
    ('\u{3400}', '\u{4DBF}'),
    ('\u{4E00}', '\u{9FFF}'),
    ('\u{F900}', '\u{FAFF}'),
    // CJK の互換形
    ('\u{FE30}', '\u{FE4F}'),
    // 全角の英数字と記号、半角カナ
    ('\u{FF00}', '\u{FFEF}'),
    // かなの補助と拡張
    ('\u{1B000}', '\u{1B16F}'),
    // 漢字
    ('\u{20000}', '\u{323AF}'),
];

/// 和文の文字かどうかを返す。
pub(super) fn is_japanese_char(c: char) -> bool {
    let after = RANGES.partition_point(|&(_, last)| last < c);
    RANGES.get(after).is_some_and(|&(first, _)| first <= c)
}

/// 異体字セレクタかどうかを返す。前の文字の字形を選ぶだけなので、和文かどうかは前の文字で決まる。
pub(super) fn is_variation_selector(c: char) -> bool {
    matches!(c, '\u{FE00}'..='\u{FE0F}' | '\u{E0100}'..='\u{E01EF}')
}

/// 改行でつなぐ2つの文字のあいだに、半角の空白を入れるかどうかを返す。
///
/// `None` は、そちら側に文字がないことを表す。
pub(super) fn needs_space(before: Option<char>, after: Option<char>) -> bool {
    matches!(
        (before, after),
        (Some(before), Some(after)) if !is_japanese_char(before) && !is_japanese_char(after)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CODE_PLACEHOLDER;

    #[test]
    fn matches_both_ends_of_every_range_and_stops_outside_them() {
        #[rustfmt::skip]
        let cases = [
            ('\u{2013}', false), ('\u{2014}', true), ('\u{2015}', true), ('\u{2016}', false),
            ('\u{2024}', false), ('\u{2025}', true), ('\u{2026}', true), ('\u{2027}', false),
            ('\u{2E7F}', false), ('\u{2E80}', true), ('\u{2FDF}', true), ('\u{2FE0}', false),
            ('\u{2FFF}', false), ('\u{3000}', true), ('\u{30FF}', true), ('\u{3100}', false),
            ('\u{31EF}', false), ('\u{31F0}', true), ('\u{31FF}', true),
            ('\u{3200}', true), ('\u{33FF}', true),
            ('\u{3400}', true), ('\u{4DBF}', true), ('\u{4DC0}', false),
            ('\u{4DFF}', false), ('\u{4E00}', true), ('\u{9FFF}', true), ('\u{A000}', false),
            ('\u{F8FF}', false), ('\u{F900}', true), ('\u{FAFF}', true), ('\u{FB00}', false),
            ('\u{FE2F}', false), ('\u{FE30}', true), ('\u{FE4F}', true), ('\u{FE50}', false),
            ('\u{FEFF}', false), ('\u{FF00}', true), ('\u{FFEF}', true), ('\u{FFF0}', false),
            ('\u{1AFFF}', false), ('\u{1B000}', true), ('\u{1B16F}', true), ('\u{1B170}', false),
            ('\u{1FFFF}', false), ('\u{20000}', true), ('\u{323AF}', true), ('\u{323B0}', false),
        ];
        for (c, expected) in cases {
            assert_eq!(is_japanese_char(c), expected, "U+{:04X}", u32::from(c));
        }
    }

    #[test]
    fn tells_japanese_text_from_latin_text() {
        for c in [
            'あ', 'ア', 'ｱ', '漢', '。', '、', '「', '！', 'Ａ', '\u{3000}', '…', '―',
        ] {
            assert!(is_japanese_char(c), "{c:?}");
        }
        for c in [
            'a',
            'Z',
            '0',
            ' ',
            '.',
            '!',
            '-',
            '–',
            '“',
            '한',
            CODE_PLACEHOLDER,
        ] {
            assert!(!is_japanese_char(c), "{c:?}");
        }
    }

    #[test]
    fn inserts_a_space_only_between_two_non_japanese_characters() {
        assert!(!needs_space(Some('あ'), Some('い')));
        assert!(!needs_space(Some('あ'), Some('a')));
        assert!(!needs_space(Some('a'), Some('あ')));
        assert!(needs_space(Some('a'), Some('b')));
        assert!(needs_space(Some('.'), Some('b')));
        assert!(!needs_space(Some('…'), Some('b')));
    }

    #[test]
    fn inserts_no_space_without_a_character_on_both_sides() {
        for c in ['a', 'あ'] {
            assert!(!needs_space(None, Some(c)));
            assert!(!needs_space(Some(c), None));
        }
        assert!(!needs_space(None, None));
    }

    #[test]
    fn treats_the_code_placeholder_as_non_japanese() {
        let code = Some(CODE_PLACEHOLDER);
        assert!(needs_space(code, Some('a')));
        assert!(needs_space(Some('a'), code));
        assert!(needs_space(code, code));
        assert!(!needs_space(code, Some('あ')));
        assert!(!needs_space(Some('あ'), code));
    }
}
