//! 照合に渡す文字列と、位置の対応を作る。

use std::collections::HashMap;
use std::ops::RangeInclusive;

use super::{Folds, UnitText};

/// 番号に使う、面16の私用領域。
const NUMBERS: RangeInclusive<char> = '\u{100000}'..='\u{10FFFD}';

/// 番号のない印付きの文字の前に置く文字。
pub(crate) const UNASSIGNED: char = '\u{10FFFF}';

/// 印付きの文字（合成できない結合文字の付いた文字と、面16の文字）に割り当てた、面16の番号の表。
#[derive(Default)]
pub(crate) struct MarkedChars {
    /// 鍵は、`fold` まで当てはめた先頭の文字と、結合文字の並びをつなげたもの。
    numbers: HashMap<String, char>,
}

impl MarkedChars {
    /// 定義に書かれた印付きの文字のうち、まだ番号のないものに番号を割り当てる。私用領域を使い切ると panic する。
    pub fn assign(&mut self, units: &UnitText<'_>, folds: Folds) {
        for at in 0..units.len() {
            if let Err(key) = plain_or_key(units, at, folds) {
                let used = self.numbers.len();
                self.numbers.entry(key).or_insert_with(|| {
                    // shortcut: 番号は 65,534 個まで。足りない注釈が出たら、2文字以上で表す。
                    NUMBERS
                        .clone()
                        .nth(used)
                        .expect("印付きの文字は 65,534 種類まで")
                });
            }
        }
    }

    /// 割り当てた番号と、`fold` を当てはめた先頭の文字の組。順は決まっていない。
    pub fn iter(&self) -> impl Iterator<Item = (char, char)> {
        self.numbers
            .iter()
            .map(|(key, &number)| (number, first_char(key)))
    }
}

/// 印のない1文字なら `fold` を当てはめた文字、印付きの文字なら `MarkedChars` の鍵。
fn plain_or_key(units: &UnitText<'_>, at: usize, folds: Folds) -> Result<char, String> {
    let base = folds.apply(units.base(at));
    let marks = units.marks(at);
    if marks.is_empty() && base < *NUMBERS.start() {
        Ok(base)
    } else {
        Err(format!("{base}{marks}"))
    }
}

fn first_char(key: &str) -> char {
    key.chars().next().expect("鍵は先頭の文字で始まる")
}

/// 照合に渡す文字列。`fold` の組み合わせごとに作る。定義に書かれた文字列も同じ形にして探す。
pub(crate) struct Stream {
    text: String,
    /// バイトの位置ごとの、1文字の番号。1文字の境でなければ `INSIDE`。
    units: Vec<u32>,
}

const INSIDE: u32 = u32::MAX;

impl Stream {
    /// 1文字の並びから、照合に渡す文字列を作る。
    pub fn new(units: &UnitText<'_>, folds: Folds, marked: &MarkedChars) -> Self {
        let mut text = String::new();
        let mut starts = Vec::new();
        for at in 0..units.len() {
            starts.resize(text.len(), INSIDE);
            starts.push(at as u32);
            match plain_or_key(units, at, folds) {
                Ok(plain) => text.push(plain),
                Err(key) => match marked.numbers.get(&key) {
                    Some(&number) => text.push(number),
                    None => text.extend([UNASSIGNED, first_char(&key)]),
                },
            }
        }
        starts.resize(text.len(), INSIDE);
        starts.push(units.len() as u32);
        Self {
            text,
            units: starts,
        }
    }

    /// 照合に渡す文字列。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `text` のバイトの位置から始まる1文字の番号。末尾では1文字の数、1文字の途中では `None`。
    pub fn unit_at(&self, byte: usize) -> Option<u32> {
        Some(self.units[byte]).filter(|&unit| unit != INSIDE)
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

    fn assigned(sources: &[&str], folds: Folds) -> MarkedChars {
        let mut marked = MarkedChars::default();
        for source in sources {
            marked.assign(&UnitText::new(source), folds);
        }
        marked
    }

    fn encode(text: &str, folds: Folds, marked: &MarkedChars) -> String {
        Stream::new(&UnitText::new(text), folds, marked).text
    }

    /// 流れのすべてのバイトの位置の、1文字の番号。
    fn positions(stream: &Stream) -> Vec<Option<u32>> {
        (0..=stream.text().len())
            .map(|byte| stream.unit_at(byte))
            .collect()
    }

    #[test]
    fn each_fold_combination_makes_its_own_text() {
        let marked = MarkedChars::default();
        let encode = |folds| encode("ＡbｱいｶﾞーヴÉ", folds, &marked);
        assert_eq!(encode(EXACT), "AbアいガーヴÉ");
        assert_eq!(encode(CASE), "abアいガーヴÉ");
        assert_eq!(encode(KANA), "AbあいがーゔÉ");
        assert_eq!(encode(BOTH), "abあいがーゔÉ");
    }

    #[test]
    fn assigned_marked_char_is_one_char() {
        let marked = assigned(&["葛\u{E0100}"], EXACT);
        assert_eq!(
            encode("葛\u{E0100}葛", EXACT, &marked),
            "\u{100000}葛",
            "印のない文字とは別になる"
        );
        assert_eq!(
            encode("葛\u{E0101}", EXACT, &marked),
            "\u{10FFFF}葛",
            "結合文字が違えば、番号のない文字になる"
        );
    }

    #[test]
    fn unassigned_marked_char_is_two_chars() {
        let marked = MarkedChars::default();
        assert_eq!(encode("葛\u{E0100}", EXACT, &marked), "\u{10FFFF}葛");
        assert_eq!(encode("Ａ\u{301}\u{302}", CASE, &marked), "\u{10FFFF}a");
    }

    #[test]
    fn numbers_are_shared_by_equal_chars_and_follow_the_order() {
        let marked = assigned(
            &["xe\u{301}葛\u{E0100}", "葛\u{E0100}ｅ\u{301}か\u{301}"],
            EXACT,
        );
        assert_eq!(
            encode("e\u{301}葛\u{E0100}か\u{301}é", EXACT, &marked),
            "\u{100000}\u{100001}\u{100002}é"
        );
    }

    #[test]
    fn assigned_numbers_are_listed_with_their_bases() {
        let marked = assigned(&["Ａ\u{301}ガ\u{301}\u{100005}a\u{301}"], BOTH);
        let mut listed: Vec<_> = marked.iter().collect();
        listed.sort_unstable();
        assert_eq!(
            listed,
            [
                ('\u{100000}', 'a'),
                ('\u{100001}', 'が'),
                ('\u{100002}', '\u{100005}'),
            ]
        );
    }

    #[test]
    fn folds_apply_to_the_base_of_a_marked_char() {
        let text = "Ａ\u{301}a\u{301}ｶﾞ\u{301}が\u{301}";
        let encode = |folds| encode(text, folds, &assigned(&[text], folds));
        assert_eq!(encode(EXACT), "\u{100000}\u{100001}\u{100002}\u{100003}");
        assert_eq!(encode(CASE), "\u{100000}\u{100000}\u{100001}\u{100002}");
        assert_eq!(encode(KANA), "\u{100000}\u{100001}\u{100002}\u{100002}");
        assert_eq!(encode(BOTH), "\u{100000}\u{100000}\u{100001}\u{100001}");
    }

    #[test]
    fn plane_16_text_never_equals_an_assigned_number() {
        let marked = assigned(&["葛\u{E0100}"], EXACT);
        let units = UnitText::new("\u{100000}\u{10FFFF}");
        let stream = Stream::new(&units, EXACT, &marked);
        assert_eq!(stream.text(), "\u{10FFFF}\u{100000}\u{10FFFF}\u{10FFFF}");
        let boundaries: Vec<_> = stream
            .text()
            .char_indices()
            .map(|(byte, _)| stream.unit_at(byte))
            .collect();
        assert_eq!(boundaries, [Some(0), None, Some(1), None]);
    }

    #[test]
    fn plane_16_char_written_in_a_definition_gets_a_number() {
        let marked = assigned(&["葛\u{E0100}\u{100000}"], EXACT);
        assert_eq!(
            encode("\u{100000}葛\u{E0100}", EXACT, &marked),
            "\u{100001}\u{100000}"
        );
    }

    #[test]
    fn bytes_map_to_units_only_at_unit_starts() {
        let marked = assigned(&["e\u{301}"], EXACT);
        let units = UnitText::new("aｶﾞe\u{301}葛\u{E0100}");
        let stream = Stream::new(&units, EXACT, &marked);
        assert_eq!(stream.text(), "aガ\u{100000}\u{10FFFF}葛");
        let mut expected = vec![None; 1 + 3 + 4 + 4 + 3 + 1];
        for (unit, byte) in [0, 1, 4, 8, 15].into_iter().enumerate() {
            expected[byte] = Some(unit as u32);
        }
        assert_eq!(positions(&stream), expected);
    }

    #[test]
    fn empty_text_has_only_the_end() {
        let stream = Stream::new(&UnitText::new(""), EXACT, &MarkedChars::default());
        assert_eq!(stream.text(), "");
        assert_eq!(positions(&stream), [Some(0)]);
    }
}
