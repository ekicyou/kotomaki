//! 注釈の対象の、前後の文字列を求める。

use std::collections::HashMap;
use std::ops::Range;

use kotomaki_rules::model::Atom;

/// 引用を本文の1か所に決めるための、文字ごとの位置の表。
pub(super) struct Contexts {
    chars: Vec<char>,
    starts: HashMap<char, Vec<usize>>,
}

impl Contexts {
    /// 段落と見出しを改行1つでつないだ本文から、表を作る。
    pub(super) fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let mut starts: HashMap<char, Vec<usize>> = HashMap::new();
        for (at, &c) in chars.iter().enumerate() {
            starts.entry(c).or_default().push(at);
        }
        Self { chars, starts }
    }

    /// 本文の1か所だけに当たる、引用＋文脈を作る。`exact` は文字の番号の範囲で、空でない。
    // shortcut: 同じ文字列に付く指定が数百以上続く本文では、個数のほぼ3乗の時間がかかる。そういう作品が現れたら比べ方を変える
    pub(super) fn quote(&self, exact: Range<usize>) -> Atom {
        let chars = &self.chars;
        let (mut start, mut end) = (exact.start, exact.end);
        let mut rivals: Vec<usize> = self.starts[&chars[start]]
            .iter()
            .copied()
            .filter(|&rival| {
                rival != exact.start && chars[rival..].starts_with(&chars[exact.clone()])
            })
            .collect();
        while !rivals.is_empty() && (start > 0 || end < chars.len()) {
            if end < chars.len() {
                let distance = end - exact.start;
                rivals.retain(|rival| chars.get(rival + distance) == Some(&chars[end]));
                end += 1;
            }
            if !rivals.is_empty() && start > 0 {
                start -= 1;
                let distance = exact.start - start;
                rivals.retain(|rival| {
                    rival.checked_sub(distance).map(|at| chars[at]) == Some(chars[start])
                });
            }
        }
        let text = |range: Range<usize>| chars[range].iter().collect();
        Atom::Quote {
            prefix: text(start..exact.start),
            exact: text(exact.clone()),
            suffix: text(exact.end..end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(text: &str, exact: Range<usize>) -> (String, String, String) {
        match Contexts::new(text).quote(exact) {
            Atom::Quote {
                prefix,
                exact,
                suffix,
            } => (prefix, exact, suffix),
            other => panic!("引用＋文脈ではない: {other:?}"),
        }
    }

    fn strings(prefix: &str, exact: &str, suffix: &str) -> (String, String, String) {
        (prefix.to_owned(), exact.to_owned(), suffix.to_owned())
    }

    fn occurrences(text: &str, needle: &str) -> Vec<usize> {
        let text: Vec<char> = text.chars().collect();
        let needle: Vec<char> = needle.chars().collect();
        text.windows(needle.len())
            .enumerate()
            .filter(|(_, window)| *window == needle)
            .map(|(at, _)| at)
            .collect()
    }

    fn quote_by_searching(text: &str, exact: Range<usize>) -> (String, String, String) {
        let chars: Vec<char> = text.chars().collect();
        let slice = |range: Range<usize>| chars[range].iter().collect::<String>();
        let (mut from, mut to) = (exact.start, exact.end);
        let mut after = true;
        while occurrences(text, &slice(from..to)).len() > 1 {
            if (after && to < chars.len()) || from == 0 {
                to += 1;
            } else {
                from -= 1;
            }
            after = !after;
        }
        (
            slice(from..exact.start),
            slice(exact.clone()),
            slice(exact.end..to),
        )
    }

    fn assert_every_range(text: &str) {
        let contexts = Contexts::new(text);
        let len = text.chars().count();
        for start in 0..len {
            for end in start + 1..=len {
                let Atom::Quote {
                    prefix,
                    exact,
                    suffix,
                } = contexts.quote(start..end)
                else {
                    panic!("引用＋文脈ではない");
                };
                assert_eq!(
                    occurrences(text, &format!("{prefix}{exact}{suffix}")),
                    [start - prefix.chars().count()],
                    "{text:?} {start}..{end}"
                );
                assert_eq!(
                    (prefix, exact, suffix),
                    quote_by_searching(text, start..end),
                    "{text:?} {start}..{end}"
                );
            }
        }
    }

    #[test]
    fn unique_text_needs_no_context() {
        assert_eq!(quote("吾輩は猫である", 3..4), strings("", "猫", ""));
        assert_eq!(quote("猫", 0..1), strings("", "猫", ""));
    }

    #[test]
    fn context_grows_after_then_before() {
        assert_eq!(quote("甲は乙、丙は丁", 1..2), strings("", "は", "乙"));
        assert_eq!(quote("甲は乙、丙は乙", 5..6), strings("丙", "は", "乙"));
        assert_eq!(quote("甲は乙、丙は乙。", 1..2), strings("甲", "は", "乙"));
    }

    #[test]
    fn context_grows_on_one_side_at_the_ends_of_the_text() {
        assert_eq!(
            quote("一、午後の授業\n一、午前", 0..1),
            strings("", "一", "、午後")
        );
        assert_eq!(quote("青い空と赤い空", 6..7), strings("赤い", "空", ""));
    }

    #[test]
    fn context_crosses_paragraphs_with_one_newline() {
        assert_eq!(
            quote("そうか\nそうか\n猫", 4..7),
            strings("\n", "そうか", "\n")
        );
        assert_eq!(quote("犬\nはい\nはい", 5..7), strings("い\n", "はい", ""));
        assert_every_range("はい。\nはい。\nはい。\nはい。\nはい。");
    }

    #[test]
    fn overlapping_occurrences_count_separately() {
        assert_eq!(quote("ああああ", 1..2), strings("あ", "あ", "ああ"));
        assert_every_range("ああああ");
        assert_every_range("いあいあいあ");
    }

    #[test]
    fn every_range_of_repetitive_texts_is_found_once() {
        let mut state = 1_u32;
        for _ in 0..200 {
            let mut next = |bound: u32| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (state >> 16) % bound
            };
            let text: String = (0..1 + next(16))
                .map(|_| ['あ', 'い', '𠮷', '\n'][next(4) as usize])
                .collect();
            let text = text.repeat(1 + next(3) as usize);
            assert_every_range(&text);
        }
    }

    #[test]
    fn hundreds_of_equal_paragraphs_are_told_apart() {
        let text = vec!["そうか、そうか。"; 200].join("\n");
        let contexts = Contexts::new(&text);
        for paragraph in (0..200).step_by(20) {
            let start = paragraph * 9;
            let Atom::Quote {
                prefix,
                exact,
                suffix,
            } = contexts.quote(start..start + 3)
            else {
                panic!("引用＋文脈ではない");
            };
            let needle = format!("{prefix}{exact}{suffix}");
            let found: Vec<usize> = text
                .char_indices()
                .enumerate()
                .filter(|(_, (byte, _))| text[*byte..].starts_with(&needle))
                .map(|(at, _)| at)
                .collect();
            assert_eq!(found, [start - prefix.chars().count()]);
        }
    }
}
