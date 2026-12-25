//! 論理テキスト：ブロックの文字と、ソースの位置との対応を持つ区間の表。

use std::cmp::Reverse;

use super::{Inline, SourceSpan, TextSpan};

/// インラインコードを置き換える記号。
pub const CODE_PLACEHOLDER: char = '\u{FFFC}';

/// 1つのブロックの論理テキスト。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalText {
    pub(crate) text: String,
    pub(crate) segments: Vec<Segment>,
    pub(crate) inlines: Vec<Inline>,
    pub(crate) origin: usize,
}

impl LogicalText {
    /// 文字列と位置の表から論理テキストを作り、インライン要素を並べ直す。origin は中身を書く場所の頭のソースの位置で、文字列が空のときの位置に使う。
    ///
    /// 位置の表は、論理テキストの全体をすき間なく覆い、空でないソースの範囲を論理テキストの順に重ねずに並べたものにする。
    #[cfg_attr(not(test), expect(dead_code, reason = "本文の読み込みがまだ呼ばない"))]
    pub(crate) fn new(
        text: String,
        segments: Vec<Segment>,
        mut inlines: Vec<Inline>,
        origin: usize,
    ) -> Self {
        debug_assert!(covers(&text, &segments), "{text:?} {segments:?}");
        inlines.sort_by_key(|inline| (inline.range.start, Reverse(inline.range.end)));
        Self {
            text,
            segments,
            inlines,
            origin,
        }
    }

    /// 論理テキストの文字列。
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// 位置の表の区間の列。論理テキストの順。
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// インライン要素の列。範囲の始めの昇順、同じなら終わりの降順。
    pub fn inlines(&self) -> &[Inline] {
        &self.inlines
    }

    /// 論理テキストの範囲に対応するソースの範囲を、論理テキストの順に返す。隣り合う範囲は1つにまとめる。
    ///
    /// 長さを超える位置は長さに切り詰め、文字の途中の位置は、その文字の全体を含むように広げる。
    /// 始めが終わり以上の範囲は、始めの位置にある空の範囲として扱い、幅のないソースの範囲を1つ返す。
    /// その位置は、始めの位置にある文字のソースの頭とする。後ろに文字がなければ最後の文字の終わり、論理テキストが空なら中身を書く場所の頭とする。
    pub fn to_source(&self, range: TextSpan) -> Vec<SourceSpan> {
        let start = self.text.floor_char_boundary(range.start);
        let first = self
            .segments
            .partition_point(|segment| segment.logical.end <= start);
        if range.start >= range.end || start == self.text.len() {
            let at = match (self.segments.get(first), self.segments.last()) {
                (Some(segment), _) => segment.source_of(start, start).start,
                (None, Some(last)) => last.source.end,
                (None, None) => self.origin,
            };
            return vec![SourceSpan { start: at, end: at }];
        }
        let end = self.text.ceil_char_boundary(range.end);
        let mut spans: Vec<SourceSpan> = Vec::new();
        for segment in self.segments[first..]
            .iter()
            .take_while(|segment| segment.logical.start < end)
        {
            let source = segment.source_of(start, end);
            match spans.last_mut() {
                Some(last) if last.end == source.start => last.end = source.end,
                _ => spans.push(source),
            }
        }
        spans
    }

    /// ソースの位置に対応する論理テキストの位置を返す。
    ///
    /// Verbatim の区間ではバイト単位で対応する位置を返すので、ソースの文字の途中を渡すと、論理テキストの同じ文字の途中になる。
    pub fn from_source(&self, offset: usize) -> TextHit {
        let index = self
            .segments
            .partition_point(|segment| segment.source.end <= offset);
        match self.segments.get(index) {
            None => TextHit::Outside {
                next: self.text.len(),
            },
            Some(segment) if offset < segment.source.start => TextHit::Outside {
                next: segment.logical.start,
            },
            Some(segment) => TextHit::Inside {
                offset: match segment.kind {
                    SegmentKind::Verbatim => {
                        segment.logical.start + (offset - segment.source.start)
                    }
                    SegmentKind::Replaced | SegmentKind::Inserted => segment.logical.start,
                },
            },
        }
    }
}

/// 位置の表の1つの区間。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Segment {
    /// 論理テキストの範囲。
    pub logical: TextSpan,
    /// もとになったソースの範囲。
    pub source: SourceSpan,
    /// 区間の種類。
    pub kind: SegmentKind,
}

impl Segment {
    fn source_of(&self, start: usize, end: usize) -> SourceSpan {
        match self.kind {
            SegmentKind::Verbatim => {
                let at = |logical: usize| {
                    let inside = logical.clamp(self.logical.start, self.logical.end);
                    self.source.start + (inside - self.logical.start)
                };
                SourceSpan {
                    start: at(start),
                    end: at(end),
                }
            }
            SegmentKind::Replaced | SegmentKind::Inserted => self.source,
        }
    }
}

/// 区間の文字とソースの文字の関係。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SegmentKind {
    /// ソースと同じバイト列。
    Verbatim,
    /// ソースの文字列を別の文字に置き換えた。
    Replaced,
    /// ソースの改行から作った文字。
    Inserted,
}

/// ソースの位置が論理テキストのどこに当たるか。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextHit {
    /// 論理テキストの文字の上にある。
    Inside {
        /// 論理テキストの位置。Replaced と Inserted の区間では、区間の頭の位置。
        offset: usize,
    },
    /// 論理テキストに入らない文字（記法の記号など）の上にある。
    Outside {
        /// 後ろで最初に来る論理テキストの位置。後ろに文字がなければ、論理テキストの長さ。
        next: usize,
    },
}

fn covers(text: &str, segments: &[Segment]) -> bool {
    let mut logical_end = 0;
    let mut source_end = 0;
    for Segment {
        logical,
        source,
        kind,
    } in segments
    {
        let fits = logical.start == logical_end
            && logical.start < logical.end
            && text.is_char_boundary(logical.end)
            && source_end <= source.start
            && source.start < source.end
            && (*kind != SegmentKind::Verbatim
                || logical.end - logical.start == source.end - source.start);
        if !fits {
            return false;
        }
        logical_end = logical.end;
        source_end = source.end;
    }
    logical_end == text.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::InlineKind;
    use SegmentKind::{Inserted, Replaced, Verbatim};

    fn segment(logical: (usize, usize), source: (usize, usize), kind: SegmentKind) -> Segment {
        Segment {
            logical: TextSpan {
                start: logical.0,
                end: logical.1,
            },
            source: SourceSpan {
                start: source.0,
                end: source.1,
            },
            kind,
        }
    }

    const SOURCE: &str = "# あ**い**&amp;b\r\nc `x` d";

    /// あ い & b 空白 c 空白 FFFC 空白 d
    fn mixed() -> LogicalText {
        LogicalText::new(
            "あい&b c \u{FFFC} d".to_owned(),
            vec![
                segment((0, 3), (2, 5), Verbatim),
                segment((3, 6), (7, 10), Verbatim),
                segment((6, 7), (12, 17), Replaced),
                segment((7, 8), (17, 18), Verbatim),
                segment((8, 9), (18, 20), Inserted),
                segment((9, 11), (20, 22), Verbatim),
                segment((11, 14), (22, 25), Replaced),
                segment((14, 16), (25, 27), Verbatim),
            ],
            Vec::new(),
            2,
        )
    }

    fn to_source(text: &LogicalText, start: usize, end: usize) -> Vec<(usize, usize)> {
        text.to_source(TextSpan { start, end })
            .into_iter()
            .map(|span| (span.start, span.end))
            .collect()
    }

    #[test]
    fn fixture_matches_its_source() {
        let text = mixed();
        assert_eq!(SOURCE.len(), 27);
        for part in text.segments() {
            let source = &SOURCE[part.source.start..part.source.end];
            let logical = &text.as_str()[part.logical.start..part.logical.end];
            match part.kind {
                Verbatim => assert_eq!(source, logical),
                Replaced => assert!(["&amp;", "`x`"].contains(&source)),
                Inserted => assert_eq!(source, "\r\n"),
            }
        }
    }

    #[test]
    fn maps_a_range_over_every_kind_and_merges_adjacent_sources() {
        let text = mixed();
        assert_eq!(to_source(&text, 0, 16), [(2, 5), (7, 10), (12, 27)]);
        assert_eq!(to_source(&text, 3, 9), [(7, 10), (12, 20)]);
        assert_eq!(to_source(&text, 10, 12), [(21, 25)]);
        assert_eq!(to_source(&text, 15, 16), [(26, 27)]);
    }

    #[test]
    fn returns_the_whole_source_of_replaced_and_inserted_characters() {
        let text = mixed();
        assert_eq!(to_source(&text, 6, 7), [(12, 17)]);
        assert_eq!(to_source(&text, 8, 9), [(18, 20)]);
        assert_eq!(to_source(&text, 11, 14), [(22, 25)]);
        let pair = LogicalText::new(
            "ab".to_owned(),
            vec![segment((0, 2), (4, 9), Replaced)],
            Vec::new(),
            4,
        );
        assert_eq!(to_source(&pair, 1, 2), [(4, 9)]);
        assert_eq!(to_source(&pair, 1, 1), [(4, 4)]);
        assert_eq!(pair.from_source(8), TextHit::Inside { offset: 0 });
    }

    #[test]
    fn widens_a_range_to_whole_characters() {
        let text = mixed();
        assert_eq!(to_source(&text, 1, 2), [(2, 5)]);
        assert_eq!(to_source(&text, 2, 4), [(2, 5), (7, 10)]);
        assert_eq!(to_source(&text, 12, 13), [(22, 25)]);
    }

    #[test]
    fn maps_an_empty_range_to_one_empty_source_range() {
        let text = mixed();
        assert_eq!(to_source(&text, 0, 0), [(2, 2)]);
        assert_eq!(to_source(&text, 3, 3), [(7, 7)]);
        assert_eq!(to_source(&text, 4, 4), [(7, 7)]);
        assert_eq!(to_source(&text, 8, 8), [(18, 18)]);
        assert_eq!(to_source(&text, 10, 10), [(21, 21)]);
        assert_eq!(to_source(&text, 16, 16), [(27, 27)]);
    }

    #[test]
    fn clamps_ranges_beyond_the_text() {
        let text = mixed();
        assert_eq!(to_source(&text, 15, usize::MAX), [(26, 27)]);
        assert_eq!(to_source(&text, 17, usize::MAX), [(27, 27)]);
        assert_eq!(to_source(&text, usize::MAX, usize::MAX), [(27, 27)]);
        assert_eq!(to_source(&text, 9, 3), [(20, 20)]);
        assert_eq!(to_source(&text, usize::MAX, 0), [(27, 27)]);
    }

    #[test]
    fn maps_an_empty_text_to_its_origin() {
        let text = LogicalText::new(String::new(), Vec::new(), Vec::new(), 2);
        for (start, end) in [(0, 0), (0, 5), (5, 0), (usize::MAX, usize::MAX)] {
            assert_eq!(to_source(&text, start, end), [(2, 2)]);
        }
        for offset in [0, 2, usize::MAX] {
            assert_eq!(text.from_source(offset), TextHit::Outside { next: 0 });
        }
    }

    #[test]
    fn finds_the_text_position_of_a_source_position() {
        let text = mixed();
        let inside = |offset| TextHit::Inside { offset };
        let outside = |next| TextHit::Outside { next };
        for (offset, expected) in [
            (0, outside(0)),
            (2, inside(0)),
            (3, inside(1)),
            (5, outside(3)),
            (6, outside(3)),
            (7, inside(3)),
            (10, outside(6)),
            (12, inside(6)),
            (15, inside(6)),
            (17, inside(7)),
            (18, inside(8)),
            (19, inside(8)),
            (21, inside(10)),
            (24, inside(11)),
            (26, inside(15)),
            (27, outside(16)),
            (usize::MAX, outside(16)),
        ] {
            assert_eq!(text.from_source(offset), expected, "offset {offset}");
        }
    }

    #[test]
    fn every_character_goes_to_the_source_and_back() {
        let text = mixed();
        for (start, character) in text.as_str().char_indices() {
            let spans = to_source(&text, start, start + character.len_utf8());
            assert_eq!(spans.len(), 1);
            assert!(spans[0].0 < spans[0].1);
            assert_eq!(
                text.from_source(spans[0].0),
                TextHit::Inside { offset: start }
            );
        }
    }

    #[test]
    fn sorts_inlines_by_start_then_by_longer_range() {
        let inline = |start, end, id: &str| Inline {
            range: TextSpan { start, end },
            source: SourceSpan { start: 2, end: 5 },
            kind: InlineKind::Anchor { id: id.to_owned() },
        };
        let text = LogicalText::new(
            "abc".to_owned(),
            vec![segment((0, 3), (2, 5), Verbatim)],
            vec![
                inline(1, 1, "d"),
                inline(1, 1, "e"),
                inline(1, 2, "c"),
                inline(0, 1, "b"),
                inline(0, 3, "a"),
            ],
            2,
        );
        let ids: Vec<_> = text
            .inlines()
            .iter()
            .map(|inline| match &inline.kind {
                InlineKind::Anchor { id } => id.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(ids, ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn detects_tables_that_break_the_invariants() {
        let ok = [
            segment((0, 1), (2, 3), Verbatim),
            segment((1, 2), (4, 6), Replaced),
        ];
        assert!(covers("ab", &ok));
        assert!(covers("", &[]));
        assert!(!covers("a", &[]));
        assert!(!covers("abc", &ok));
        assert!(!covers("あ", &ok));
        for broken in [
            segment((1, 2), (4, 4), Replaced),
            segment((1, 2), (2, 4), Replaced),
            segment((1, 2), (4, 6), Verbatim),
            segment((0, 2), (4, 6), Replaced),
            segment((1, 1), (4, 6), Replaced),
        ] {
            assert!(!covers("ab", &[ok[0], broken]), "{broken:?}");
        }
    }
}
