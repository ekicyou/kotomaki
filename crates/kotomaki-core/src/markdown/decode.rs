//! 文字コード：バイト列を UTF-8 として読み、先頭の BOM を本文から外す。

use crate::model::Utf8Failure;

const BOM: char = '\u{FEFF}';

/// UTF-8 として読めたファイル。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Decoded<'a> {
    /// BOM を含むファイルの全体。
    pub text: &'a str,
    /// BOM を除いた本文が始まるソースの位置。
    pub body_start: usize,
}

/// バイト列を UTF-8 として読む。読めないときは、読めなかった位置を返す。
pub(super) fn decode(bytes: &[u8]) -> Result<Decoded<'_>, Utf8Failure> {
    let text = str::from_utf8(bytes).map_err(|error| Utf8Failure {
        valid_up_to: error.valid_up_to(),
    })?;
    let body_start = if text.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    Ok(Decoded { text, body_start })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_bom_in_the_text_and_starts_the_body_after_it() {
        let decoded = decode("\u{FEFF}あ".as_bytes()).unwrap();
        assert_eq!(decoded.text, "\u{FEFF}あ");
        assert_eq!(decoded.body_start, 3);
        assert_eq!(&decoded.text[decoded.body_start..], "あ");
    }

    #[test]
    fn starts_the_body_at_the_head_without_a_leading_bom() {
        for text in ["", "あ", "あ\u{FEFF}"] {
            let decoded = decode(text.as_bytes()).unwrap();
            assert_eq!((decoded.text, decoded.body_start), (text, 0));
        }
    }

    #[test]
    fn excludes_only_the_first_bom() {
        let decoded = decode("\u{FEFF}\u{FEFF}あ".as_bytes()).unwrap();
        assert_eq!(decoded.body_start, 3);
    }

    #[test]
    fn reports_where_the_bytes_stop_being_utf8() {
        let cut = &"あい".as_bytes()[..5];
        assert_eq!(decode(cut), Err(Utf8Failure { valid_up_to: 3 }));
        assert_eq!(decode(b"ab\xFFcd"), Err(Utf8Failure { valid_up_to: 2 }));
        assert_eq!(decode(b"\xEF\xBB"), Err(Utf8Failure { valid_up_to: 0 }));
    }

    #[test]
    fn counts_the_bom_in_the_failure_position() {
        assert_eq!(
            decode(b"\xEF\xBB\xBFa\xE3\x81"),
            Err(Utf8Failure { valid_up_to: 4 })
        );
    }
}
