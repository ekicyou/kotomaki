//! 文字コードの判別と変換、元のファイルの位置。

use std::ops::Range;

use kotomaki_core::report::{Position, TextRange};

use super::jis;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// 元のファイルの文字の列。改行は、書き方によらず LF 1つにそろえる。
///
/// ファイルの先頭の BOM は `chars` に入れない。
#[derive(Debug)]
pub(super) struct Source {
    pub(super) chars: Vec<char>,
    /// 文字ごとの、元のファイルのバイトの位置と、ファイルの終わりの位置。
    /// 1つの文字が2つの符号になったときは、どちらもその文字の頭を指す。
    offsets: Vec<usize>,
    lines: Vec<Range<usize>>,
}

/// UTF-8 としても Shift_JIS としても読めないファイルの、最初に読めない文字の位置。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Undecodable {
    pub(super) at: Position,
}

/// 文字コードを見分けて、元のファイルを文字の列にする。NUL は読めない文字とする。
pub(super) fn decode(bytes: &[u8]) -> Result<Source, Undecodable> {
    let utf8 = read_utf8(bytes);
    if utf8.end() == bytes.len() {
        return Ok(utf8);
    }
    if bytes.starts_with(UTF8_BOM) {
        return Err(utf8.undecodable());
    }
    let shift_jis = read_shift_jis(bytes);
    if shift_jis.end() == bytes.len() {
        Ok(shift_jis)
    } else if shift_jis.end() > utf8.end() {
        Err(shift_jis.undecodable())
    } else {
        Err(utf8.undecodable())
    }
}

/// 最初の読めない文字の手前までを、UTF-8 として読む。
fn read_utf8(bytes: &[u8]) -> Source {
    let body = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let start = bytes.len() - body.len();
    let valid = body.utf8_chunks().next().map_or("", |chunk| chunk.valid());
    let text = valid.split('\0').next().unwrap_or_default();
    let characters = text.char_indices().map(|(at, c)| (start + at, c));
    Source::new(bytes, characters, start + text.len())
}

/// 最初の読めない文字の手前までを、Shift_JIS として読む。
fn read_shift_jis(bytes: &[u8]) -> Source {
    let mut characters = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&lead) = bytes.get(at) {
        match lead {
            0x01..=0x7F => {
                characters.push((at, char::from(lead)));
                at += 1;
            }
            0xA1..=0xDF => {
                let katakana = char::from_u32(0xFF61 + u32::from(lead - 0xA1));
                characters.extend(katakana.map(|c| (at, c)));
                at += 1;
            }
            _ => {
                let trail = bytes.get(at + 1).copied();
                let Some(text) = trail.and_then(|trail| double_byte(lead, trail)) else {
                    break;
                };
                characters.extend(text.chars().map(|c| (at, c)));
                at += 2;
            }
        }
    }
    Source::new(bytes, characters, at)
}

/// Shift_JIS の2バイトの文字を、面区点の第1面から引く。
fn double_byte(lead: u8, trail: u8) -> Option<&'static str> {
    let pair = match lead {
        0x81..=0x9F => lead - 0x81,
        0xE0..=0xEF => lead - 0xC1,
        _ => return None,
    };
    let cell = match trail {
        0x40..=0x7E => trail - 0x40,
        0x80..=0xFC => trail - 0x41,
        _ => return None,
    };
    let row = usize::from(pair) * 2 + usize::from(cell / 94);
    jis::lookup(1, row + 1, usize::from(cell % 94) + 1)
}

impl Source {
    /// `characters` は、`bytes` の中の位置の付いた文字。`end` は、読み終えた位置。
    fn new(bytes: &[u8], characters: impl IntoIterator<Item = (usize, char)>, end: usize) -> Self {
        let mut chars = Vec::new();
        let mut offsets = Vec::new();
        let mut lines = Vec::new();
        let mut line_start = 0;
        for (at, character) in characters {
            if character == '\n' && bytes[..at].ends_with(b"\r") {
                continue;
            }
            offsets.push(at);
            if matches!(character, '\n' | '\r') {
                lines.push(line_start..chars.len());
                chars.push('\n');
                line_start = chars.len();
            } else {
                chars.push(character);
            }
        }
        offsets.push(end);
        lines.push(line_start..chars.len());
        Self {
            chars,
            offsets,
            lines,
        }
    }

    /// 改行を含まない行ごとの、文字の番号の範囲。
    ///
    /// 改行で終わるファイルには最後に空の行があり、行を LF でつなぐと `chars` に戻る。
    pub(super) fn lines(&self) -> &[Range<usize>] {
        &self.lines
    }

    /// 文字の番号の範囲の、元のファイルでの位置。
    pub(super) fn range(&self, chars: Range<usize>) -> TextRange {
        TextRange {
            start: self.position(chars.start),
            end: self.position(chars.end),
        }
    }

    fn position(&self, index: usize) -> Position {
        let line = self.lines.partition_point(|line| line.start <= index);
        Position {
            offset: self.offsets[index],
            line,
            column: index - self.lines[line - 1].start + 1,
        }
    }

    /// 読み終えた、元のファイルのバイトの位置。
    fn end(&self) -> usize {
        self.offsets[self.chars.len()]
    }

    fn undecodable(&self) -> Undecodable {
        Undecodable {
            at: self.position(self.chars.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use kotomaki_core::report::LineIndex;

    use super::*;

    /// `吾輩は\n\n〜−表ｱ\n`
    const TEXT: &str = "吾輩は\n\n\u{301C}\u{2212}表\u{FF71}\n";
    const SHIFT_JIS: &[u8] = b"\x8C\xE1\x94\x79\x82\xCD\n\n\x81\x60\x81\x7C\x95\x5C\xB1\n";

    fn at(offset: usize, line: usize, column: usize) -> Position {
        Position {
            offset,
            line,
            column,
        }
    }

    fn text(bytes: &[u8]) -> String {
        decode(bytes).unwrap().chars.iter().collect()
    }

    fn with_breaks(bytes: &[u8], line_break: &[u8]) -> Vec<u8> {
        bytes
            .split(|byte| *byte == b'\n')
            .collect::<Vec<_>>()
            .join(line_break)
    }

    #[test]
    fn encodings_and_line_breaks_give_the_same_characters() {
        let with_bom = [UTF8_BOM, TEXT.as_bytes()].concat();
        for bytes in [TEXT.as_bytes(), &with_bom, SHIFT_JIS] {
            for line_break in [&b"\n"[..], b"\r\n", b"\r"] {
                let source = decode(&with_breaks(bytes, line_break)).unwrap();
                assert_eq!(source.chars.iter().collect::<String>(), TEXT);
                assert_eq!(source.lines(), [0..3, 4..4, 5..9, 10..10]);
            }
        }
    }

    #[test]
    fn lines_joined_with_lf_are_the_whole_text() {
        for (bytes, expected) in [
            (&b""[..], vec![""]),
            (UTF8_BOM, vec![""]),
            (b"a", vec!["a"]),
            (b"a\n", vec!["a", ""]),
            (b"\r\r\n\n\ra", vec!["", "", "", "", "a"]),
        ] {
            let source = decode(bytes).unwrap();
            let lines: Vec<String> = source
                .lines()
                .iter()
                .map(|line| source.chars[line.clone()].iter().collect())
                .collect();
            assert_eq!(lines, expected, "{bytes:?}");
            assert_eq!(lines.join("\n"), text(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn shift_jis_characters() {
        for (bytes, expected) in [
            (&b"\\~\x01\x7F"[..], "\\~\u{1}\u{7F}"),
            (b"\xA1\xDF", "\u{FF61}\u{FF9F}"),
            (b"\x81\x40", "\u{3000}"),
            (b"\x81\x60\x81\x7C", "\u{301C}\u{2212}"),
            (b"\x81\x7E\x81\x80", "×÷"),
            (b"\x88\x9F", "亜"),
            (b"\x9F\xFC\xE0\x40", "滌漾"),
            (b"\x82\xF5", "\u{304B}\u{309A}"),
        ] {
            assert_eq!(text(bytes), expected, "{bytes:?}");
        }
    }

    #[test]
    fn positions_in_shift_jis_are_bytes_of_the_file() {
        let source = decode(&with_breaks(SHIFT_JIS, b"\r\n")).unwrap();
        for (chars, start, end) in [
            (1..3, at(2, 1, 2), at(6, 1, 4)),
            (3..4, at(6, 1, 4), at(8, 2, 1)),
            (4..4, at(8, 2, 1), at(8, 2, 1)),
            (7..9, at(14, 3, 3), at(17, 3, 5)),
            (10..10, at(19, 4, 1), at(19, 4, 1)),
        ] {
            assert_eq!(source.range(chars), TextRange { start, end });
        }
    }

    #[test]
    fn positions_in_utf8_agree_with_the_line_index() {
        let text = "\u{feff}𠮷野\r\n\ra\u{feff}か\u{309A}\n";
        let source = decode(text.as_bytes()).unwrap();
        let index = LineIndex::new(text);
        let starts = [3, 7, 10, 12, 13, 14, 17, 20, 23, 24];
        assert_eq!(source.chars.len() + 1, starts.len());
        for (nth, offset) in starts.into_iter().enumerate() {
            assert_eq!(source.range(nth..nth), index.range(offset..offset));
        }
    }

    #[test]
    fn a_character_of_two_codes_is_not_split_in_the_file() {
        let source = decode(b"\x88\x9F\x82\xF5\x88\x9F").unwrap();
        assert_eq!(
            source.range(1..3),
            TextRange {
                start: at(2, 1, 2),
                end: at(4, 1, 4),
            }
        );
        assert_eq!(source.range(2..2).start, at(2, 1, 3));
    }

    #[test]
    fn unreadable_position_is_where_the_further_reading_stopped() {
        for (bytes, expected) in [
            // Shift_JIS のほうが先まで読める。
            (&b"\x88\x9F\r\n\x88\x9F\xF0\x40"[..], at(6, 2, 2)),
            (b"\x88\x9F\xFF", at(2, 1, 2)),
            (b"\x88\x9F\x80", at(2, 1, 2)),
            (b"\x88\x9F\xA0", at(2, 1, 2)),
            (b"\x88\x9F\x88", at(2, 1, 2)),
            (b"\x88\x9F\x88\x3F", at(2, 1, 2)),
            (b"\x88\x9F\x88\x7F", at(2, 1, 2)),
            (b"\x88\x9F\x88\xFD", at(2, 1, 2)),
            (b"\x88\x9F\x82\xFC", at(2, 1, 2)),
            (b"\x88\x9F\0", at(2, 1, 2)),
            // UTF-8 のほうが先まで読める。
            ("あ\nあ\0".as_bytes(), at(7, 2, 2)),
            (b"a\0\x88\x9F", at(1, 1, 2)),
            (b"\0", at(0, 1, 1)),
        ] {
            assert_eq!(
                decode(bytes).unwrap_err(),
                Undecodable { at: expected },
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn a_file_with_a_bom_is_read_only_as_utf8() {
        for (rest, expected) in [
            (&b"a\x88\x9F"[..], at(4, 1, 2)),
            (b"\n\xE3\x81", at(4, 2, 1)),
            (b"\0", at(3, 1, 1)),
        ] {
            let bytes = [UTF8_BOM, rest].concat();
            assert_eq!(decode(&bytes).unwrap_err(), Undecodable { at: expected });
        }
    }
}
