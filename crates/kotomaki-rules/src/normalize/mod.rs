//! 1文字ごとの正規化をする。
#![allow(dead_code, unused_imports)]

mod stream;
mod units;

use unicode_normalization::char::decompose_compatible;

pub(crate) use stream::{MarkedChars, Stream, UNASSIGNED, continues_kana_run, is_final_long_vowel};
pub(crate) use units::UnitText;

/// 同じとみなす文字の違い。`long-vowel` は固定の文字列だけに効くので、流れを作るときに別に渡す。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub(crate) struct Folds {
    pub case: bool,
    pub kana: bool,
}

impl Folds {
    /// 正規化した文字に、`fold` の変換を当てはめる。
    pub fn apply(self, c: char) -> char {
        match c {
            'A'..='Z' if self.case => c.to_ascii_lowercase(),
            'ァ'..='ヶ' | 'ヽ' | 'ヾ' if self.kana => shift_down(c, 0x60),
            _ => c,
        }
    }
}

/// 全角の英数字を半角に、半角カナを全角カナにする。
pub(crate) fn normalize_char(c: char) -> char {
    match c {
        '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => shift_down(c, 0xFEE0),
        'ｦ'..='ﾝ' => {
            let mut full = c;
            decompose_compatible(c, |d| full = d);
            full
        }
        _ => c,
    }
}

fn shift_down(c: char, by: u32) -> char {
    char::from_u32(c as u32 - by).expect("引く数は、文字のある範囲どうしの差")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullwidth_alphanumerics_become_ascii() {
        let wide = ('０'..='９').chain('Ａ'..='Ｚ').chain('ａ'..='ｚ');
        let ascii = ('0'..='9').chain('A'..='Z').chain('a'..='z');
        assert!(wide.map(normalize_char).eq(ascii.clone()));
        assert!(ascii.clone().map(normalize_char).eq(ascii));
    }

    #[test]
    fn halfwidth_kana_become_fullwidth() {
        let full = "ヲァィゥェォャュョッーアイウエオカキクケコサシスセソ\
                    タチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン";
        let normalized: String = ('ｦ'..='ﾝ').map(normalize_char).collect();
        assert_eq!(normalized, full);
    }

    #[test]
    fn other_characters_are_kept_distinct() {
        for c in "①㍿｡､｢｣･ﾞﾟ。、「」・゛゜！!（(／：＠［｀｛～　 あア葛é\n\u{FFFC}Ⅳ".chars()
        {
            assert_eq!(normalize_char(c), c);
        }
    }

    #[test]
    fn default_folds_change_nothing() {
        for c in "AaアあヴヽーＡ".chars() {
            assert_eq!(Folds::default().apply(c), c);
        }
    }

    #[test]
    fn case_fold_lowers_ascii_letters_only() {
        let folds = Folds {
            case: true,
            kana: false,
        };
        let folded: String = "AZaz09ÉΑア".chars().map(|c| folds.apply(c)).collect();
        assert_eq!(folded, "azaz09ÉΑア");
    }

    #[test]
    fn kana_fold_maps_katakana_with_a_hiragana_counterpart() {
        let folds = Folds {
            case: false,
            kana: true,
        };
        let folded: String = "ァアンヴヵヶヽヾヷヸヹヺ・ーあAゞ"
            .chars()
            .map(|c| folds.apply(c))
            .collect();
        assert_eq!(folded, "ぁあんゔゕゖゝゞヷヸヹヺ・ーあAゞ");
    }

    #[test]
    fn both_folds_combine() {
        let folds = Folds {
            case: true,
            kana: true,
        };
        assert_eq!((folds.apply('A'), folds.apply('ア')), ('a', 'あ'));
    }
}
