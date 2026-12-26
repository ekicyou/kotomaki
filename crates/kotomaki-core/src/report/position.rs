//! 位置と範囲：バイトの位置から行と列を求める表。

use std::ops::Range;

use serde::Serialize;

const BOM: char = '\u{feff}';
/// 文字数を覚えておく間隔のバイト数。
const STEP: usize = 512;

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
    /// `STEP` バイトごとの、ファイルの先頭からの文字数。文字の途中に当たる所では、その文字の前まで。
    counts: Vec<usize>,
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
        let mut counts = vec![0];
        let mut before = 0;
        let mut start = 0;
        for at in (STEP..=text.len()).step_by(STEP) {
            let end = text.floor_char_boundary(at);
            before += text[start..end].chars().count();
            counts.push(before);
            start = end;
        }
        Self {
            text,
            line_starts,
            counts,
        }
    }

    /// バイトの位置の、行と列。改行の文字は、その前の行に属する。
    ///
    /// ファイルの長さを超える `offset` はファイルの終わり、文字の途中の `offset` はその文字の頭とする。
    pub fn position(&self, offset: usize) -> Position {
        let offset = self.text.floor_char_boundary(offset);
        let line = self.line_starts.partition_point(|start| *start <= offset);
        let line_start = self.line_starts[line - 1];
        let in_line = self.count_before(offset) - self.count_before(line_start);
        let after_bom = line_start == 0 && offset > 0 && self.text.starts_with(BOM);
        Position {
            offset,
            line,
            column: in_line - usize::from(after_bom) + 1,
        }
    }

    /// 文字の境界にある `offset` より前の文字数。
    fn count_before(&self, offset: usize) -> usize {
        let step = offset / STEP;
        let start = self.text.floor_char_boundary(step * STEP);
        self.counts[step] + self.text[start..offset].chars().count()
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
    use std::time::{Duration, Instant};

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

    /// 行の頭から1文字ずつ数えた位置。
    fn counted(text: &str, offset: usize) -> Position {
        let mut end = offset.min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut position = at(end, 1, 1);
        for (start, character) in text[..end].char_indices() {
            let next = text[start + character.len_utf8()..].chars().next();
            if character == '\n' || (character == '\r' && next != Some('\n')) {
                position.line += 1;
                position.column = 1;
            } else if start != 0 || character != BOM {
                position.column += 1;
            }
        }
        position
    }

    #[test]
    fn long_text_agrees_with_counting_from_the_start() {
        for (unit, before) in [
            ("a", ""),
            ("あ", "a"),
            ("𠮷", "ab"),
            ("aé語𠮷", "\u{feff}"),
            ("\u{feff}", "\u{feff}"),
            ("\r\n", "a"),
            ("\r", ""),
            ("語\n", "\u{feff}"),
            ("𠮷野 a\r\n\r", ""),
        ] {
            for shift in 0..4 {
                let body = unit.repeat(2 * STEP / unit.len() + 3);
                let text = format!("{before}{}{body}", "x".repeat(shift));
                let index = LineIndex::new(&text);
                let around_steps = (0..=2).flat_map(|step| {
                    let middle: usize = step * STEP;
                    middle.saturating_sub(12)..=middle + 12
                });
                let around_end = text.len() - 12..=text.len() + 12;
                for offset in around_steps.chain(around_end).chain([usize::MAX]) {
                    assert_eq!(
                        index.position(offset),
                        counted(&text, offset),
                        "{before:?} {shift} {unit:?} at {offset}"
                    );
                }
            }
        }
    }

    #[test]
    fn text_as_long_as_a_step_has_an_end() {
        for length in [STEP - 1, STEP, STEP + 1, 2 * STEP] {
            let text = "a".repeat(length);
            let end = LineIndex::new(&text).position(usize::MAX);
            assert_eq!(end, at(length, 1, length + 1));
        }
    }

    #[test]
    fn many_lookups_in_one_long_line_do_not_count_the_whole_line() {
        const CHARACTERS: usize = 2_000_000;
        const LIMIT: Duration = Duration::from_secs(10);
        let text = "語".repeat(CHARACTERS);
        let index = LineIndex::new(&text);
        let start = Instant::now();
        for nth in (0..CHARACTERS).step_by(4) {
            assert_eq!(index.position(nth * 3), at(nth * 3, 1, nth + 1));
            assert!(start.elapsed() < LIMIT, "{nth} 文字目までで時間切れ");
        }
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
