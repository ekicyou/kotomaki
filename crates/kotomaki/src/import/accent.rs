//! アクセント分解の表と置き換え。

// 子音の後ろの `'` と `s` `t` の後ろの `,` は、アポストロフィーと読点に見分けが付かないので入れない。
#[rustfmt::skip]
const TABLE: &[(&str, char)] = &[
    ("a`", 'à'),
    ("a'", 'á'),
    ("a^", 'â'),
    ("a~", 'ã'),
    ("a:", 'ä'),
    ("a&", 'å'),
    ("a_", 'ā'),
    ("c,", 'ç'),
    ("c^", 'ĉ'),
    ("d/", 'đ'),
    ("e`", 'è'),
    ("e'", 'é'),
    ("e^", 'ê'),
    ("e:", 'ë'),
    ("e_", 'ē'),
    ("e~", 'ẽ'),
    ("g^", 'ĝ'),
    ("h^", 'ĥ'),
    ("h/", 'ħ'),
    ("i`", 'ì'),
    ("i'", 'í'),
    ("i^", 'î'),
    ("i:", 'ï'),
    ("i_", 'ī'),
    ("i/", 'ɨ'),
    ("i~", 'ĩ'),
    ("j^", 'ĵ'),
    ("l/", 'ł'),
    ("n`", 'ǹ'),
    ("n~", 'ñ'),
    ("o`", 'ò'),
    ("o'", 'ó'),
    ("o^", 'ô'),
    ("o~", 'õ'),
    ("o:", 'ö'),
    ("o/", 'ø'),
    ("o_", 'ō'),
    ("s^", 'ŝ'),
    ("u`", 'ù'),
    ("u'", 'ú'),
    ("u^", 'û'),
    ("u:", 'ü'),
    ("u_", 'ū'),
    ("u&", 'ů'),
    ("u~", 'ũ'),
    ("y'", 'ý'),
    ("y:", 'ÿ'),
    ("A`", 'À'),
    ("A'", 'Á'),
    ("A^", 'Â'),
    ("A~", 'Ã'),
    ("A:", 'Ä'),
    ("A&", 'Å'),
    ("A_", 'Ā'),
    ("C,", 'Ç'),
    ("C^", 'Ĉ'),
    ("D/", 'Đ'),
    ("E`", 'È'),
    ("E'", 'É'),
    ("E^", 'Ê'),
    ("E:", 'Ë'),
    ("E_", 'Ē'),
    ("E~", 'Ẽ'),
    ("G^", 'Ĝ'),
    ("H^", 'Ĥ'),
    ("I`", 'Ì'),
    ("I'", 'Í'),
    ("I^", 'Î'),
    ("I:", 'Ï'),
    ("I_", 'Ī'),
    ("I~", 'Ĩ'),
    ("J^", 'Ĵ'),
    ("L/", 'Ł'),
    ("N`", 'Ǹ'),
    ("N~", 'Ñ'),
    ("O`", 'Ò'),
    ("O'", 'Ó'),
    ("O^", 'Ô'),
    ("O~", 'Õ'),
    ("O:", 'Ö'),
    ("O/", 'Ø'),
    ("O_", 'Ō'),
    ("S^", 'Ŝ'),
    ("U`", 'Ù'),
    ("U'", 'Ú'),
    ("U^", 'Û'),
    ("U:", 'Ü'),
    ("U_", 'Ū'),
    ("U&", 'Ů'),
    ("U~", 'Ũ'),
    ("Y'", 'Ý'),
    ("s&", 'ß'),
    ("ae&", 'æ'),
    ("AE&", 'Æ'),
    ("oe&", 'œ'),
    ("OE&", 'Œ'),
];

/// 先頭がアクセント分解の書き方なら、置き換える文字と、読んだ文字の数を返す。
pub(crate) fn compose(chars: &[char]) -> Option<(char, usize)> {
    // 合字は3文字なので、先に長いほうを当てる。
    [3, 2].into_iter().find_map(|len| {
        let head = chars.get(..len)?;
        TABLE
            .iter()
            .find(|(key, _)| key.chars().eq(head.iter().copied()))
            .map(|&(_, letter)| (letter, len))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn composed(text: &str) -> Option<(char, usize)> {
        compose(&text.chars().collect::<Vec<_>>())
    }

    #[test]
    fn table_has_96_distinct_pairs() {
        let keys: HashSet<_> = TABLE.iter().map(|(key, _)| key).collect();
        let letters: HashSet<_> = TABLE.iter().map(|(_, letter)| letter).collect();
        assert_eq!((TABLE.len(), keys.len(), letters.len()), (96, 96, 96));
        assert!(TABLE.iter().all(|(key, _)| (2..=3).contains(&key.len())));
    }

    #[test]
    fn only_the_head_is_composed() {
        assert_eq!(composed("e'"), Some(('é', 2)));
        assert_eq!(composed("e'tude"), Some(('é', 2)));
        assert_eq!(composed("ae&"), Some(('æ', 3)));
        assert_eq!(composed("OE&uvre"), Some(('Œ', 3)));
        assert_eq!(composed("s&"), Some(('ß', 2)));
        assert_eq!(composed("s^"), Some(('ŝ', 2)));
        for text in ["", "e", "ae", "xe'", "don't"] {
            assert_eq!(composed(text), None, "{text:?}");
        }
    }

    #[test]
    fn apostrophes_and_commas_are_left_alone() {
        for letter in "clmnrszCLMNRSZ".chars() {
            assert_eq!(compose(&[letter, '\'']), None, "{letter}'");
        }
        for letter in "nstST".chars() {
            assert_eq!(compose(&[letter, ',']), None, "{letter},");
        }
    }
}
