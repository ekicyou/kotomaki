//! インラインの読み取り：イベントを断片の列にし、断片の列から論理テキストと位置の表を作る。

use std::collections::BTreeMap;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::blocks::InlineEvents;
use super::japanese::needs_space;
use super::{Container, Draft, DraftText, Fragment, FragmentKind};
use crate::model::{
    CODE_PLACEHOLDER, Inline, InlineKind, LogicalText, Segment, SegmentKind, SourceSpan,
    SyntaxNote, SyntaxNoteKind, TextSpan,
};

/// イベントの列を断片の列にして、下書きのブロックに入れる。path は画像のパスの解決に使う。
pub(super) fn read(_path: &str, source: &str, events: Vec<InlineEvents<'_>>, draft: &mut Draft) {
    for InlineEvents { block, events } in events {
        let block = &mut draft.blocks[block.0];
        if let Some(text) = &mut block.text {
            text.fragments = fragments(source, block.source.start, events);
        }
    }
}

fn fragments(source: &str, start: usize, events: Vec<(Event<'_>, SourceSpan)>) -> Vec<Fragment> {
    let mut fragments = Vec::new();
    let mut read_to = start;
    let mut open_images = 0_usize;
    for (event, span) in events {
        let opens = matches!(event, Event::Start(_));
        let mut push = |kind| fragments.push(Fragment { source: span, kind });
        match event {
            Event::Start(Tag::Image { .. }) => open_images += 1,
            Event::End(TagEnd::Image) => open_images = open_images.saturating_sub(1),
            _ if open_images > 0 => {}
            Event::Text(value) => {
                let skipped = &source[read_to.min(span.start)..span.start];
                read_text(source, &value, span, skipped, &mut fragments);
            }
            Event::SoftBreak => push(FragmentKind::Break { hard: false }),
            Event::HardBreak => push(FragmentKind::Break { hard: true }),
            Event::Start(tag) => {
                if let Some(mark) = mark(&tag) {
                    push(FragmentKind::Open(Container::Mark(mark)));
                }
            }
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                push(FragmentKind::Close);
            }
            _ => {}
        }
        if !opens {
            read_to = span.end;
        }
    }
    fragments
}

fn mark(tag: &Tag<'_>) -> Option<SyntaxNoteKind> {
    match tag {
        Tag::Emphasis => Some(SyntaxNoteKind::Emphasis),
        Tag::Strong => Some(SyntaxNoteKind::Strong),
        Tag::Strikethrough => Some(SyntaxNoteKind::Strikethrough),
        _ => None,
    }
}

/// 1つの文字のイベントを断片にする。skipped は、前のイベントとのあいだの、どのイベントにも入らないソース。
fn read_text(
    source: &str,
    value: &str,
    mut span: SourceSpan,
    skipped: &str,
    fragments: &mut Vec<Fragment>,
) {
    let mut written = &source[span.start..span.end];
    if value != written {
        // `[*\⏎](a.md)` のように、リンクの文字列の最後にある行末の `\` を、パーサーは改行も範囲に含む `\` の文字として返すことがある。
        let kind = if written.starts_with('\\') {
            FragmentKind::Break { hard: true }
        } else {
            FragmentKind::Replaced(value.to_owned())
        };
        fragments.push(Fragment { source: span, kind });
        return;
    }
    // 表のセルの `\\|` では、`\` が2つ飛ばされる。
    let backslashes = skipped.len() - skipped.trim_end_matches('\\').len();
    if backslashes > 0
        && let Some(escaped) = written.chars().next()
    {
        let end = span.start + escaped.len_utf8();
        fragments.push(Fragment {
            source: SourceSpan {
                start: span.start - backslashes,
                end,
            },
            kind: FragmentKind::Replaced(escaped.to_string()),
        });
        span.start = end;
        written = &written[escaped.len_utf8()..];
    }
    if written.is_empty() {
        return;
    }
    match fragments.last_mut() {
        Some(last) if last.kind == FragmentKind::Verbatim && last.source.end == span.start => {
            last.source.end = span.end;
        }
        _ => fragments.push(Fragment {
            source: span,
            kind: FragmentKind::Verbatim,
        }),
    }
}

/// 断片の列から論理テキストを確定する。強調などの所見は notes に足す。
pub(super) fn build(source: &str, text: DraftText, notes: &mut Vec<SyntaxNote>) -> LogicalText {
    let following = following_chars(source, &text.fragments);
    let mut builder = Builder::default();
    let mut inlines: Vec<Inline> = Vec::new();
    let mut open: BTreeMap<SourceSpan, usize> = BTreeMap::new();
    for (fragment, after) in text.fragments.into_iter().zip(following) {
        let span = fragment.source;
        let start = builder.text.len();
        let kind = match fragment.kind {
            FragmentKind::Verbatim => {
                builder.push(&source[span.start..span.end], span, SegmentKind::Verbatim);
                None
            }
            FragmentKind::Replaced(value) => {
                builder.push(&value, span, SegmentKind::Replaced);
                None
            }
            FragmentKind::Break { hard: false } => {
                builder.join_lines(after, span);
                None
            }
            FragmentKind::Break { hard: true } => {
                builder.push("\n", span, SegmentKind::Replaced);
                notes.extend(trailing_spaces(source, span));
                Some(InlineKind::LineBreak)
            }
            FragmentKind::Atom(kind) => {
                if matches!(kind, InlineKind::Code { .. }) {
                    let mut buffer = [0; 4];
                    let placeholder = CODE_PLACEHOLDER.encode_utf8(&mut buffer);
                    builder.push(placeholder, span, SegmentKind::Replaced);
                }
                Some(kind)
            }
            FragmentKind::Open(Container::Inline(kind)) => {
                open.insert(span, inlines.len());
                Some(kind)
            }
            FragmentKind::Open(Container::Mark(kind)) => {
                notes.push(SyntaxNote { kind, source: span });
                None
            }
            FragmentKind::Close => {
                if let Some(at) = open.remove(&span) {
                    inlines[at].range.end = start;
                }
                None
            }
        };
        if let Some(kind) = kind {
            inlines.push(Inline {
                range: TextSpan {
                    start,
                    end: builder.text.len(),
                },
                source: span,
                kind,
            });
        }
    }
    debug_assert!(open.is_empty(), "{open:?}");
    LogicalText::new(builder.text, builder.segments, inlines, text.origin)
}

/// 行末の空白で書いた強制改行の所見。範囲は空白だけとする。
fn trailing_spaces(source: &str, line_break: SourceSpan) -> Option<SyntaxNote> {
    let written = &source[line_break.start..line_break.end];
    let spaces = written.trim_end_matches(['\n', '\r']);
    spaces.ends_with([' ', '\t']).then(|| SyntaxNote {
        kind: SyntaxNoteKind::TrailingSpaceBreak,
        source: SourceSpan {
            start: line_break.start,
            end: line_break.start + spaces.len(),
        },
    })
}

/// 断片ごとの、それより後ろで最初に来る論理テキストの文字。
fn following_chars(source: &str, fragments: &[Fragment]) -> Vec<Option<char>> {
    let mut next = None;
    let mut following: Vec<_> = fragments
        .iter()
        .rev()
        .map(|fragment| {
            let after = next;
            let first = match &fragment.kind {
                FragmentKind::Verbatim => source[fragment.source.start..fragment.source.end]
                    .chars()
                    .next(),
                FragmentKind::Replaced(value) => value.chars().next(),
                FragmentKind::Break { hard: true } => Some('\n'),
                FragmentKind::Atom(InlineKind::Code { .. }) => Some(CODE_PLACEHOLDER),
                _ => None,
            };
            next = first.or(next);
            after
        })
        .collect();
    following.reverse();
    following
}

#[derive(Default)]
struct Builder {
    text: String,
    segments: Vec<Segment>,
}

impl Builder {
    fn push(&mut self, value: &str, source: SourceSpan, kind: SegmentKind) {
        if value.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(value);
        let end = self.text.len();
        match self.segments.last_mut() {
            Some(last)
                if (last.kind, kind) == (SegmentKind::Verbatim, SegmentKind::Verbatim)
                    && last.source.end == source.start =>
            {
                last.logical.end = end;
                last.source.end = source.end;
            }
            _ => self.segments.push(Segment {
                logical: TextSpan { start, end },
                source,
                kind,
            }),
        }
    }

    /// 行をつなぐ。after は、改行の後ろの最初の文字。
    ///
    /// 強制改行の隣は、行に文字がないものとして扱う。HTML のタグだけの行の前後のように、あいだに文字のない改行が続くときは、空白を1つだけ入れる。
    fn join_lines(&mut self, after: Option<char>, line_end: SourceSpan) {
        let joined =
            matches!(self.segments.last(), Some(last) if last.kind == SegmentKind::Inserted);
        let before = self.text.chars().next_back().filter(|&c| c != '\n');
        if !joined && needs_space(before, after.filter(|&c| c != '\n')) {
            self.push(" ", line_end, SegmentKind::Inserted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use crate::model::{BlockKind, ParsedFile, TextHit};
    use SegmentKind::{Inserted, Replaced, Verbatim};

    fn parse(source: &str) -> ParsedFile {
        let input = FileInput {
            path: "a.md",
            bytes: source.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Technical,
        };
        read_file(input, &options)
    }

    fn texts(file: &ParsedFile) -> Vec<&LogicalText> {
        file.blocks()
            .iter()
            .filter_map(|block| block.text.as_ref())
            .collect()
    }

    fn strings(source: &str) -> Vec<String> {
        texts(&parse(source))
            .into_iter()
            .map(|text| text.as_str().to_owned())
            .collect()
    }

    /// 区間ごとの、論理テキストの文字・ソースの文字・種類。
    fn pieces<'a>(source: &'a str, text: &'a LogicalText) -> Vec<(&'a str, &'a str, SegmentKind)> {
        text.segments()
            .iter()
            .map(|segment| {
                (
                    &text.as_str()[segment.logical.start..segment.logical.end],
                    &source[segment.source.start..segment.source.end],
                    segment.kind,
                )
            })
            .collect()
    }

    fn assert_pieces(source: &str, expected: &[(&str, &str, SegmentKind)]) {
        let file = parse(source);
        let found: Vec<_> = texts(&file)
            .into_iter()
            .flat_map(|text| pieces(source, text))
            .collect();
        assert_eq!(found, expected, "{source:?}");
    }

    fn notes(source: &str) -> Vec<(SyntaxNoteKind, String)> {
        parse(source)
            .notes()
            .iter()
            .map(|note| {
                let written = &source[note.source.start..note.source.end];
                (note.kind.clone(), written.to_owned())
            })
            .collect()
    }

    fn span(start: usize, end: usize) -> SourceSpan {
        SourceSpan { start, end }
    }

    fn fragment(start: usize, end: usize, kind: FragmentKind) -> Fragment {
        Fragment {
            source: span(start, end),
            kind,
        }
    }

    fn build_from(source: &str, fragments: Vec<Fragment>) -> (LogicalText, Vec<SyntaxNote>) {
        let mut notes = Vec::new();
        let text = DraftText {
            origin: 0,
            fragments,
        };
        (build(source, text, &mut notes), notes)
    }

    fn code(content: &str) -> FragmentKind {
        FragmentKind::Atom(InlineKind::Code {
            content: content.to_owned(),
        })
    }

    fn html() -> FragmentKind {
        FragmentKind::Atom(InlineKind::RawHtml {
            content: "<b>".to_owned(),
        })
    }

    const SOFT: FragmentKind = FragmentKind::Break { hard: false };
    const HARD: FragmentKind = FragmentKind::Break { hard: true };

    #[test]
    fn an_escape_covers_its_backslash_and_only_one_character() {
        assert_pieces(
            "a\\*b \\\\c \\\\\\*d\n",
            &[
                ("a", "a", Verbatim),
                ("*", "\\*", Replaced),
                ("b ", "b ", Verbatim),
                ("\\", "\\\\", Replaced),
                ("c ", "c ", Verbatim),
                ("\\", "\\\\", Replaced),
                ("*", "\\*", Replaced),
                ("d", "d", Verbatim),
            ],
        );
        assert_pieces(
            "\\``x`\\`y\n",
            &[
                ("`", "\\`", Replaced),
                ("`", "\\`", Replaced),
                ("y", "y", Verbatim),
            ],
        );
    }

    #[test]
    fn finds_an_escape_at_every_place_where_a_text_can_start() {
        for (source, before) in [
            ("\\*字\n", None),
            ("   \\*字\n", None),
            ("> \\*字\n", None),
            ("> > \\*字\n", None),
            ("- \\*字\n", None),
            ("- [ ] \\*字\n", None),
            ("# \\*字 #\n", None),
            ("\\*字\n===\n", None),
            ("| \\*字 |\n|-|\n", None),
            ("| \\|字 |\n|-|\n", None),
            ("[^1]: \\*字\n", None),
            ("*\\*字*\n", None),
            ("**\\*字**\n", None),
            ("~~\\*字~~\n", None),
            ("[\\*字](x)\n", None),
            ("前\\*字\n", Some("前")),
            ("*前*\\*字\n", Some("前")),
            ("[前](x)\\*字\n", Some("前")),
            ("前\n\\*字\n", Some("前")),
            ("> 前\n> \\*字\n", Some("前")),
            ("> 前\n\\*字\n", Some("前")),
            ("- 前\n  \\*字\n", Some("前")),
        ] {
            let mark = if source.contains("\\|") { "|" } else { "*" };
            let escape = format!("\\{mark}");
            let mut expected: Vec<_> = before
                .map(|text| (text, text, Verbatim))
                .into_iter()
                .collect();
            expected.push((mark, &escape, Replaced));
            expected.push(("字", "字", Verbatim));
            assert_pieces(source, &expected);
        }
    }

    #[test]
    fn a_backslash_that_escapes_nothing_stays_as_it_is() {
        for source in [
            "\\a \\あ\n",
            "a\\",
            "a\\\n",
            "a\\\r\n\r\n",
            "# a\\\n",
            "a\\\n===\n",
            "a\\\n- b\n",
            "> a\\\n",
        ] {
            let file = parse(source);
            let text = texts(&file)[0];
            let [(logical, written, Verbatim)] = pieces(source, text)[..] else {
                panic!("{source:?}: {text:?}");
            };
            assert_eq!(logical, written);
            assert!(logical.contains('\\'), "{source:?}");
            assert!(!logical.contains(['\n', '\r']), "{source:?}");
        }
    }

    #[test]
    fn an_escaped_pipe_in_a_table_covers_all_of_its_backslashes() {
        assert_pieces(
            "|a\\|b|\\\\|c|\\\\\\|d|\n|-|-|-|\n",
            &[
                ("a", "a", Verbatim),
                ("|", "\\|", Replaced),
                ("b", "b", Verbatim),
                ("|", "\\\\|", Replaced),
                ("c", "c", Verbatim),
                ("\\", "\\\\", Replaced),
                ("|", "\\|", Replaced),
                ("d", "d", Verbatim),
            ],
        );
    }

    #[test]
    fn a_character_reference_is_one_piece_whatever_it_expands_to() {
        assert_pieces(
            "a&amp;b&ngE;&#x3042;&#0;&#xD800;&#10;c\n",
            &[
                ("a", "a", Verbatim),
                ("&", "&amp;", Replaced),
                ("b", "b", Verbatim),
                ("≧\u{338}", "&ngE;", Replaced),
                ("あ", "&#x3042;", Replaced),
                ("\u{FFFD}", "&#0;", Replaced),
                ("\u{FFFD}", "&#xD800;", Replaced),
                ("\n", "&#10;", Replaced),
                ("c", "c", Verbatim),
            ],
        );
        assert_pieces(
            "&bogus; AT&T\n",
            &[("&bogus; AT&T", "&bogus; AT&T", Verbatim)],
        );
        assert_pieces(
            "\\&amp;&amp;\\&\n",
            &[
                ("&", "\\&", Replaced),
                ("amp;", "amp;", Verbatim),
                ("&", "&amp;", Replaced),
                ("&", "\\&", Replaced),
            ],
        );
    }

    #[test]
    fn neighbouring_characters_make_one_piece() {
        for source in ["a * b_c ] ! [d", "二 [注] (甲) ~ 乙", "[!注意]", "a\0b\tc"] {
            assert_pieces(source, &[(source, source, Verbatim)]);
        }
    }

    #[test]
    fn keeps_every_character_without_normalizing_it() {
        for source in [
            "\u{3000}全角の空白\u{3000}",
            "ＡＢＣ１２３ ｱｲｳ ㍿",
            "か\u{3099}が e\u{301}é",
            "'a' \"b\" -- ... --- (c)",
            "a\u{A0}b\u{200B}c",
            "👨\u{200D}👩\u{200D}👧",
        ] {
            assert_eq!(strings(source), [source]);
        }
    }

    #[test]
    fn drops_the_indent_and_the_line_prefix_but_not_full_width_spaces() {
        for (source, expected) in [
            ("   甲\n\t乙\n     丙\n", "甲乙丙"),
            ("\u{3000}甲\n\u{3000}乙\n", "\u{3000}甲\u{3000}乙"),
            ("> 甲\n>   乙\n丙\n", "甲乙丙"),
            ("- 甲\n  乙\n    丙\n", "甲乙丙"),
            ("# 題 ##\n", "題"),
            ("#  題 #甲 \\#\n", "題 #甲 #"),
        ] {
            assert_eq!(strings(source), [expected], "{source:?}");
        }
    }

    #[test]
    fn joins_lines_by_the_characters_on_both_sides() {
        for (source, expected) in [
            ("日\n本\n", "日本"),
            ("日\na\n", "日a"),
            ("a\n日\n", "a日"),
            ("a\nb\n", "a b"),
            ("a \nb\n", "a b"),
            ("a\t\nb\n", "a b"),
            ("a.\n「b」\n", "a.「b」"),
            ("*日*\n*本*\n", "日本"),
            ("日*\n*本\n", "日* *本"),
            ("*a*\n**b**\n", "a b"),
            ("*a\nb*\n", "a b"),
            ("[a](x)\n[b](y)\n", "a b"),
            ("[a\nb](x)\n", "a b"),
            ("&amp;\n\\*\n", "& *"),
            ("&#x3042;\nb\n", "あb"),
            ("a\n&#x3042;\n", "aあ"),
            ("\\*\nb\n", "* b"),
            ("a\nb\nc\n", "a b c"),
            ("題\n二\n===\n", "題二"),
            ("a\nb\n---\n", "a b"),
        ] {
            assert_eq!(strings(source), [expected], "{source:?}");
        }
        assert_pieces(
            "a \r\n> b\r\n",
            &[("a", "a", Verbatim), ("b", "b", Verbatim)],
        );
        assert_pieces(
            "> a \r\n> b\r\n",
            &[
                ("a", "a", Verbatim),
                (" ", "\r\n", Inserted),
                ("b", "b", Verbatim),
            ],
        );
    }

    #[test]
    fn a_hard_break_becomes_one_line_feed_and_an_inline() {
        for (source, breaks) in [
            ("日\\\n本\n", vec!["\\\n"]),
            ("日  \n本\n", vec!["  \n"]),
            ("日 \t  \r\n本\r\n", vec![" \t  \r\n"]),
            ("> 日\\\r\n>   本\r\n", vec!["\\\r\n"]),
            ("*日\\\n本*\n", vec!["\\\n"]),
        ] {
            let file = parse(source);
            let text = texts(&file)[0];
            assert_eq!(text.as_str(), "日\n本", "{source:?}");
            assert_eq!(
                pieces(source, text)[1],
                ("\n", breaks[0], Replaced),
                "{source:?}"
            );
            let [inline] = text.inlines() else {
                panic!("{source:?}: {:?}", text.inlines());
            };
            assert_eq!(inline.kind, InlineKind::LineBreak);
            assert_eq!(inline.range, TextSpan { start: 3, end: 4 });
            assert_eq!(&source[inline.source.start..inline.source.end], breaks[0]);
        }
        assert_eq!(strings("a  \nb\\\nc\n"), ["a\nb\nc"]);
        for line_end in ["\n", "\r\n"] {
            assert_eq!(strings(&format!("[a\\{line_end}](x)b")), ["a\nb"]);
            assert_eq!(strings(&format!("[*\\{line_end}](x)b")), ["*\nb"]);
        }
        assert_eq!(strings("&#92;\nb\n"), ["\\ b"]);
        assert_eq!(strings("a  \n"), ["a"]);
        assert_eq!(strings("a  \n\nb\n"), ["a", "b"]);
    }

    #[test]
    fn notes_only_the_hard_breaks_written_with_spaces() {
        assert_eq!(
            notes("a  \nb\\\nc \t \r\nd\ne  \n"),
            [
                (SyntaxNoteKind::TrailingSpaceBreak, "  ".to_owned()),
                (SyntaxNoteKind::TrailingSpaceBreak, " \t ".to_owned()),
            ]
        );
    }

    #[test]
    fn marks_become_notes_over_their_whole_range() {
        use SyntaxNoteKind::{Emphasis, Strikethrough, Strong};
        let source = "*a **b ~~c~~***\n***d** e* _f_ __g\nh__ ~i~\n";
        assert_eq!(strings(source), ["a b c d e f g h i"]);
        let expected = [
            (Emphasis, "*a **b ~~c~~***"),
            (Strong, "**b ~~c~~**"),
            (Strikethrough, "~~c~~"),
            (Emphasis, "***d** e*"),
            (Strong, "**d**"),
            (Emphasis, "_f_"),
            (Strong, "__g\nh__"),
            (Strikethrough, "~i~"),
        ];
        assert_eq!(
            notes(source),
            expected.map(|(kind, written)| (kind, written.to_owned()))
        );
        assert!(notes("a * b * \\*c\\* 2*3\n").is_empty());
        assert!(texts(&parse(source))[0].inlines().is_empty());
    }

    #[test]
    fn a_link_leaves_its_words_and_an_image_leaves_nothing() {
        assert_eq!(strings("甲[乙](u \"t\")丙\n"), ["甲乙丙"]);
        assert_eq!(strings("甲![*乙*\\*\n丁](u)\\*丙\n"), ["甲*丙"]);
        assert_eq!(strings("<https://a.b/c>\n"), ["https://a.b/c"]);
    }

    #[test]
    fn line_ends_change_neither_the_text_nor_the_characters_pointed_at() {
        let lines = "# 題 \\*a\\*\n\n甲\na\nb  \n&amp;c\\\n\\*d*e\nf*\n\n> 引用\n> x\n> \\*y  \n> z\n\n\
                     - 項\n  p\n  q\n\n| \\|r | &lt;s |\n|---|---|\n| t | 日 |\n\n題\nu\nv\n===\n\nw\\\n";
        let crlf = lines.replace('\n', "\r\n");
        assert_eq!(strings(lines)[..2], ["題 *a*", "甲a b\n&c\n*de f"]);
        let to_crlf = |at: usize| at + lines[..at].matches('\n').count();
        let (left, right) = (parse(lines), parse(&crlf));
        let (left, right) = (texts(&left), texts(&right));
        assert_eq!(left.len(), right.len());
        for (left, right) in left.into_iter().zip(right) {
            assert_eq!(left.as_str(), right.as_str());
            let moved: Vec<_> = left
                .segments()
                .iter()
                .map(|segment| Segment {
                    source: span(to_crlf(segment.source.start), to_crlf(segment.source.end)),
                    ..*segment
                })
                .collect();
            assert_eq!(moved, right.segments());
            assert_eq!(left.inlines().len(), right.inlines().len());
        }
    }

    #[test]
    fn positions_count_the_bom_and_the_front_matter() {
        let source = "\u{FEFF}---\ntitle: a\n---\n\\*本文\n";
        let file = parse(source);
        let text = texts(&file)[0];
        assert_eq!(text.as_str(), "*本文");
        let escape = source.find('\\').unwrap();
        assert_eq!(
            text.to_source(TextSpan { start: 0, end: 1 }),
            [span(escape, escape + 2)]
        );
        assert_eq!(text.from_source(escape + 2), TextHit::Inside { offset: 1 });
    }

    #[test]
    fn code_is_one_placeholder_and_other_atoms_have_no_width() {
        let (text, notes) = build_from(
            "a`c`<b>",
            vec![
                fragment(0, 1, FragmentKind::Verbatim),
                fragment(1, 4, code("c")),
                fragment(4, 7, html()),
            ],
        );
        assert_eq!(text.as_str(), "a\u{FFFC}");
        assert_eq!(pieces("a`c`<b>", &text)[1], ("\u{FFFC}", "`c`", Replaced));
        let inlines: Vec<_> = text
            .inlines()
            .iter()
            .map(|inline| (inline.kind.name(), inline.range, inline.source))
            .collect();
        assert_eq!(
            inlines,
            [
                ("code", TextSpan { start: 1, end: 4 }, span(1, 4)),
                ("raw-html", TextSpan { start: 4, end: 4 }, span(4, 7)),
            ]
        );
        assert!(notes.is_empty());
    }

    #[test]
    fn a_line_break_looks_past_what_has_no_characters() {
        let verbatim = || FragmentKind::Verbatim;
        for (source, kinds, expected) in [
            (
                "a|<|\n|b",
                vec![verbatim(), html(), SOFT, verbatim()],
                "a b",
            ),
            (
                "a|\n|<|b",
                vec![verbatim(), SOFT, html(), verbatim()],
                "a b",
            ),
            (
                "日|<|\n|b",
                vec![verbatim(), html(), SOFT, verbatim()],
                "日b",
            ),
            (
                "a|\n|<|日",
                vec![verbatim(), SOFT, html(), verbatim()],
                "a日",
            ),
            (
                "a|\n|<|\n|<|\n|b",
                vec![verbatim(), SOFT, html(), SOFT, html(), SOFT, verbatim()],
                "a b",
            ),
            (
                "日|\n|<|\n|b",
                vec![verbatim(), SOFT, html(), SOFT, verbatim()],
                "日b",
            ),
            ("c|\n|b", vec![code("c"), SOFT, verbatim()], "\u{FFFC} b"),
            ("b|\n|c", vec![verbatim(), SOFT, code("c")], "b \u{FFFC}"),
            ("日|\n|c", vec![verbatim(), SOFT, code("c")], "日\u{FFFC}"),
            ("<|\n|b", vec![html(), SOFT, verbatim()], "b"),
            ("a|\n|<", vec![verbatim(), SOFT, html()], "a"),
            ("\n|b|\n", vec![SOFT, verbatim(), SOFT], "b"),
            (
                "a| \n|<|\n|b",
                vec![verbatim(), HARD, html(), SOFT, verbatim()],
                "a\nb",
            ),
            (
                "a|\n|<| \n|b",
                vec![verbatim(), SOFT, html(), HARD, verbatim()],
                "a\nb",
            ),
            (
                "a|\n||b",
                vec![
                    verbatim(),
                    SOFT,
                    FragmentKind::Replaced(String::new()),
                    verbatim(),
                ],
                "a b",
            ),
        ] {
            let mut at = 0;
            let fragments: Vec<_> = source
                .split('|')
                .zip(kinds)
                .map(|(written, kind)| {
                    let start = at;
                    at += written.len();
                    fragment(start, at, kind)
                })
                .collect();
            let written = source.replace('|', "");
            let (text, _) = build_from(&written, fragments);
            assert_eq!(text.as_str(), expected, "{source:?}");
        }
    }

    #[test]
    fn containers_that_cross_keep_their_own_ranges() {
        let link = |destination: &str| {
            FragmentKind::Open(Container::Inline(InlineKind::Link {
                destination: destination.to_owned(),
                title: None,
            }))
        };
        let (text, notes) = build_from(
            "[a(b]c)",
            vec![
                fragment(0, 5, link("x")),
                fragment(
                    0,
                    6,
                    FragmentKind::Open(Container::Mark(SyntaxNoteKind::Strong)),
                ),
                fragment(1, 2, FragmentKind::Verbatim),
                fragment(2, 7, link("y")),
                fragment(3, 4, FragmentKind::Verbatim),
                fragment(0, 5, FragmentKind::Close),
                fragment(5, 6, FragmentKind::Verbatim),
                fragment(0, 6, FragmentKind::Close),
                fragment(2, 7, FragmentKind::Close),
            ],
        );
        assert_eq!(text.as_str(), "abc");
        let ranges: Vec<_> = text
            .inlines()
            .iter()
            .map(|inline| (inline.range, inline.source))
            .collect();
        assert_eq!(
            ranges,
            [
                (TextSpan { start: 0, end: 2 }, span(0, 5)),
                (TextSpan { start: 1, end: 3 }, span(2, 7)),
            ]
        );
        let strong = SyntaxNote {
            kind: SyntaxNoteKind::Strong,
            source: span(0, 6),
        };
        assert_eq!(notes, [strong]);
    }

    #[test]
    fn blocks_without_characters_have_an_empty_text() {
        let file = parse("#\n\n|a|b|\n|-|-|\n|1|\n");
        let empty: Vec<_> = file
            .blocks()
            .iter()
            .filter(|block| {
                let text = block.text.as_ref();
                text.is_some_and(|text| text.as_str().is_empty())
            })
            .map(|block| block.kind.name())
            .collect();
        assert_eq!(empty, ["heading", "table-cell"]);
        assert!(matches!(file.blocks()[0].kind, BlockKind::Heading { .. }));
    }
}
