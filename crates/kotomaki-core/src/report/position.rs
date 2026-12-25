//! 位置と範囲：バイトの位置から行と列を求める表。

use std::ops::Range;

use serde::Serialize;

const BOM: char = '\u{feff}';

/// ファイルの中の位置。`offset` は 0 から数えるバイト数、`line` と `column` は 1 から数える。
///
/// `column` は、行の中の Unicode スカラー値の番号。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Position {
    /// ファイルの先頭からの UTF-8 のバイト数。BOM と改行コードも数える。
    pub offset: usize,
    /// 行の番号。LF、CRLF、単独の CR を、それぞれ1つの改行と数える。
    pub line: usize,
    /// 列の番号。ファイルの先頭の BOM は数えない。
    pub column: usize,
}

/// ファイルの中の範囲。`end` の位置の文字は含まない。1つの位置を指すときは `start` と `end` が同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct TextRange {
    /// 範囲の開始。
    pub start: Position,
    /// 範囲の終了。
    pub end: Position,
}

/// ファイルの中身の、バイトの位置から行と列を求める表。
pub struct LineIndex<'a> {
    text: &'a str,
    line_starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    /// `text` は、BOM と改行コードを含む、ファイルの中身そのもの。
    pub fn new(text: &'a str) -> Self {
        let bytes = text.as_bytes();
        let breaks = bytes.iter().enumerate().filter(|&(at, byte)| match byte {
            b'\n' => true,
            b'\r' => bytes.get(at + 1) != Some(&b'\n'),
            _ => false,
        });
        let line_starts = std::iter::once(0)
            .chain(breaks.map(|(at, _)| at + 1))
            .collect();
        Self { text, line_starts }
    }

    /// バイトの位置の、行と列。改行の文字は、その前の行に属する。
    ///
    /// ファイルの長さを超える `offset` はファイルの終わり、文字の途中の `offset` はその文字の頭とする。
    pub fn position(&self, offset: usize) -> Position {
        let offset = self.text.floor_char_boundary(offset);
        let line = self.line_starts.partition_point(|start| *start <= offset);
        let line_start = self.line_starts[line - 1];
        let before = &self.text[line_start..offset];
        let before = if line_start == 0 {
            before.strip_prefix(BOM).unwrap_or(before)
        } else {
            before
        };
        Position {
            offset,
            line,
            column: before.chars().count() + 1,
        }
    }

    /// バイトの範囲の、開始と終了の行と列。
    pub fn range(&self, bytes: Range<usize>) -> TextRange {
        TextRange {
            start: self.position(bytes.start),
            end: self.position(bytes.end),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(offset: usize, line: usize, column: usize) -> Position {
        Position {
            offset,
            line,
            column,
        }
    }

    fn assert_positions(text: &str, expected: &[(usize, usize, usize)]) {
        let index = LineIndex::new(text);
        for &(offset, line, column) in expected {
            assert_eq!(
                index.position(offset),
                at(offset, line, column),
                "{text:?} at {offset}"
            );
        }
    }

    #[test]
    fn empty_text_has_one_position() {
        assert_positions("", &[(0, 1, 1)]);
    }

    #[test]
    fn lf_belongs_to_the_line_before() {
        assert_positions(
            "a\n\nb",
            &[(0, 1, 1), (1, 1, 2), (2, 2, 1), (3, 3, 1), (4, 3, 2)],
        );
    }

    #[test]
    fn crlf_is_one_line_break() {
        assert_positions(
            "a\r\nb",
            &[(0, 1, 1), (1, 1, 2), (2, 1, 3), (3, 2, 1), (4, 2, 2)],
        );
    }

    #[test]
    fn lone_cr_is_a_line_break() {
        assert_positions(
            "a\rb\r\r\nc",
            &[
                (1, 1, 2),
                (2, 2, 1),
                (3, 2, 2),
                (4, 3, 1),
                (5, 3, 2),
                (6, 4, 1),
            ],
        );
    }

    #[test]
    fn lf_then_cr_is_two_line_breaks() {
        assert_positions("\n\ra", &[(0, 1, 1), (1, 2, 1), (2, 3, 1)]);
    }

    #[test]
    fn other_separators_do_not_break_lines() {
        assert_positions("\u{2028}\u{85}\u{b}a", &[(3, 1, 2), (5, 1, 3), (6, 1, 4)]);
    }

    #[test]
    fn text_ending_with_a_line_break_ends_on_the_next_line() {
        for (text, end) in [
            ("a\n", at(2, 2, 1)),
            ("a\r\n", at(3, 2, 1)),
            ("a\r", at(2, 2, 1)),
        ] {
            assert_eq!(LineIndex::new(text).position(text.len()), end, "{text:?}");
        }
    }

    #[test]
    fn leading_bom_is_not_counted_in_columns() {
        assert_positions(
            "\u{feff}序章\nb",
            &[(0, 1, 1), (3, 1, 1), (6, 1, 2), (9, 1, 3), (10, 2, 1)],
        );
        assert_positions("\u{feff}", &[(0, 1, 1), (3, 1, 1)]);
        assert_positions("\u{feff}\na", &[(3, 1, 1), (4, 2, 1)]);
    }

    #[test]
    fn only_the_leading_bom_is_skipped() {
        assert_positions("\u{feff}\u{feff}a", &[(3, 1, 1), (6, 1, 2)]);
        assert_positions("a\n\u{feff}b", &[(2, 2, 1), (5, 2, 2)]);
    }

    #[test]
    fn columns_count_scalar_values() {
        assert_positions("𠮷野", &[(0, 1, 1), (4, 1, 2), (7, 1, 3)]);
        assert_positions("か\u{3099}a", &[(3, 1, 2), (6, 1, 3)]);
    }

    #[test]
    fn offset_past_the_end_is_the_end() {
        let index = LineIndex::new("a\n𠮷");
        for offset in [6, 7, usize::MAX] {
            assert_eq!(index.position(offset), at(6, 2, 2), "{offset}");
        }
    }

    #[test]
    fn offset_inside_a_character_is_its_start() {
        let index = LineIndex::new("\u{feff}a𠮷b");
        for offset in [1, 2] {
            assert_eq!(index.position(offset), at(0, 1, 1), "{offset}");
        }
        for offset in 4..8 {
            assert_eq!(index.position(offset), at(4, 1, 2), "{offset}");
        }
        assert_eq!(index.position(8), at(8, 1, 3));
    }

    #[test]
    fn range_converts_both_ends() {
        assert_eq!(
            LineIndex::new("𠮷a\r\nb").range(4..8),
            TextRange {
                start: at(4, 1, 2),
                end: at(8, 2, 2),
            }
        );
    }

    #[test]
    fn empty_range_has_the_same_start_and_end() {
        let index = LineIndex::new("a\n𠮷");
        for (offset, position) in [(2, at(2, 2, 1)), (6, at(6, 2, 2))] {
            assert_eq!(
                index.range(offset..offset),
                TextRange {
                    start: position,
                    end: position,
                }
            );
        }
    }

    #[test]
    fn serializes_with_field_names() {
        assert_eq!(
            serde_json::to_value(LineIndex::new("a\nb").range(0..2)).unwrap(),
            serde_json::json!({
                "start": { "offset": 0, "line": 1, "column": 1 },
                "end": { "offset": 2, "line": 2, "column": 1 },
            })
        );
    }
}
