//! 予約語と、組み込みの定義の名前の一覧。

/// 予約語：定義名に使えない名前。
pub const RESERVED: [&str; 10] = [
    "when", "speaker", "class", "ruby", "kenten", "tcy", "nobreak", "index", "abbr", "priority",
];

/// 組み込みの定義の名前。
pub const BUILTIN_NAMES: &[&str] = &[
    "sentence_end",
    "bracket",
    "dialogue",
    "kanji",
    "hiragana",
    "katakana",
    "alpha",
    "digit",
    "alnum",
    "punct",
    "space",
    "any",
    "line_start_prohibited",
    "line_end_prohibited",
    "inseparable",
    "kinsoku.line_start",
    "kinsoku.line_end",
    "kinsoku.inseparable",
    "body.block",
    "body.attr",
    "body.word",
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use kotomaki_core::model::INSTRUCTIONS;

    use super::*;
    use crate::model::Name;

    #[test]
    fn reserved_names_are_two_future_keys_the_instructions_and_priority() {
        let mut expected = vec!["when", "speaker"];
        expected.extend(INSTRUCTIONS);
        expected.push("priority");
        assert_eq!(RESERVED.as_slice(), expected);
    }

    #[test]
    fn builtin_names_are_21_distinct_ascii_names_and_not_reserved() {
        let distinct: HashSet<_> = BUILTIN_NAMES.iter().collect();
        assert_eq!(distinct.len(), 21);
        assert_eq!(BUILTIN_NAMES.len(), 21);
        for name in BUILTIN_NAMES {
            assert!(name.is_ascii(), "{name}");
            assert!(Name::new(name).is_ok(), "{name}");
            assert!(!RESERVED.contains(name), "{name}");
        }
    }
}
