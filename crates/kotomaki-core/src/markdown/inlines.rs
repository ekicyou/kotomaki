//! インラインの読み取り：イベントを断片の列にし、断片の列から論理テキストと位置の表を作る。

use std::collections::BTreeMap;

use pulldown_cmark::{Event, LinkType, Tag, TagEnd};

use super::blocks::InlineEvents;
use super::figure::resolve_path;
use super::japanese::{is_variation_selector, needs_space};
use super::{Container, Draft, DraftText, Fragment, FragmentKind};
use crate::model::{
    CODE_PLACEHOLDER, Image, ImagePath, Inline, InlineKind, LogicalText, Segment, SegmentKind,
    SourceSpan, SyntaxNote, SyntaxNoteKind, TextSpan,
};

/// イベントの列を断片の列にして、下書きのブロックに入れる。path は画像のパスの解決に使う。
pub(super) fn read(path: &str, source: &str, events: Vec<InlineEvents<'_>>, draft: &mut Draft) {
    for InlineEvents { block, events } in events {
        let block = &mut draft.blocks[block.0];
        if let Some(text) = &mut block.text {
            let mut reader = Reader {
                path,
                source,
                read_to: block.source.start,
                fragments: Vec::new(),
                brackets: Vec::new(),
                image: None,
                notes: &mut block.notes,
            };
            for (event, span) in events {
                reader.event(event, span);
            }
            text.fragments = reader.fragments;
        }
    }
}

struct Reader<'a> {
    path: &'a str,
    source: &'a str,
    /// 読んだイベントの終わり。
    read_to: usize,
    fragments: Vec<Fragment>,
    /// 読んでいる途中のリンクと画像の範囲。外側から。
    brackets: Vec<SourceSpan>,
    /// 代替テキストを読んでいる途中の画像。
    image: Option<OpenImage>,
    notes: &'a mut Vec<SyntaxNote>,
}

struct OpenImage {
    image: Image,
    /// 代替テキストの最初の断片の番号。
    alt_from: usize,
    /// 代替テキストの中で開いている画像の数。
    nested: usize,
}

impl Reader<'_> {
    fn event(&mut self, event: Event<'_>, mut span: SourceSpan) {
        let opens = matches!(event, Event::Start(_));
        match event {
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                // パーサーの範囲は、`[名前][]` の後ろの `[]` を含まない。
                if link_type == LinkType::Collapsed && self.source[span.end..].starts_with("[]") {
                    span.end += "[]".len();
                }
                self.brackets.push(span);
            }
            // 見出しの最後にあるコードの範囲に、パーサーは後ろのタブを含めることがある。
            Event::Code(_) => {
                let written = &self.source[span.start..span.end];
                span.end = span.start + written.trim_end_matches([' ', '\t']).len();
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                span = self.brackets.pop().unwrap_or(span);
            }
            _ => {}
        }
        let in_alt = self.image.is_some();
        let kind = match event {
            Event::Text(value) if !(in_alt && self.in_autolink()) => {
                let skipped = &self.source[self.read_to.min(span.start)..span.start];
                read_text(self.source, &value, span, skipped, &mut self.fragments);
                None
            }
            Event::SoftBreak => Some(FragmentKind::Break { hard: false }),
            Event::HardBreak => Some(FragmentKind::Break { hard: true }),
            Event::Text(value) if in_alt && self.in_autolink() => {
                Some(FragmentKind::Replaced(value.into_string()))
            }
            Event::Code(content) if in_alt => Some(FragmentKind::Replaced(content.into_string())),
            Event::Code(content) => Some(FragmentKind::Atom(InlineKind::Code {
                content: content.into_string(),
            })),
            Event::FootnoteReference(label) if !in_alt => {
                Some(FragmentKind::Atom(InlineKind::FootnoteRef {
                    label: label.into_string(),
                    target: None,
                }))
            }
            Event::InlineHtml(_) if in_alt => {
                self.notes.push(SyntaxNote {
                    kind: SyntaxNoteKind::HtmlInAltText,
                    source: span,
                });
                None
            }
            Event::InlineHtml(content) => Some(FragmentKind::Atom(InlineKind::RawHtml {
                content: with_line_feeds(&content),
            })),
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                self.open_image(dest_url.into_string(), &title);
                None
            }
            Event::End(TagEnd::Image) => self.close_image(),
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                ..
            }) if !in_alt => Some(FragmentKind::Open(Container::Inline(link(
                link_type, &dest_url, &title,
            )))),
            Event::End(TagEnd::Link) if !in_alt => Some(FragmentKind::Close),
            Event::Start(tag) => mark(&tag).map(|mark| FragmentKind::Open(Container::Mark(mark))),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                Some(FragmentKind::Close)
            }
            _ => None,
        };
        if let Some(kind) = kind {
            self.fragments.push(Fragment { source: span, kind });
        }
        if !opens {
            self.read_to = span.end;
        }
    }

    /// `<https://…>` の中かどうか。
    fn in_autolink(&self) -> bool {
        self.brackets
            .last()
            .is_some_and(|span| self.source[span.start..].starts_with('<'))
    }

    fn open_image(&mut self, path: String, title: &str) {
        if let Some(open) = &mut self.image {
            open.nested += 1;
            return;
        }
        self.image = Some(OpenImage {
            image: Image {
                path: ImagePath {
                    resolved: resolve_path(self.path, &path),
                    raw: path,
                },
                alt: String::new(),
                title: written_title(title),
            },
            alt_from: self.fragments.len(),
            nested: 0,
        });
    }

    fn close_image(&mut self) -> Option<FragmentKind> {
        if let Some(open) = &mut self.image
            && open.nested > 0
        {
            open.nested -= 1;
            return None;
        }
        let OpenImage {
            mut image,
            alt_from,
            ..
        } = self.image.take()?;
        let alt = DraftText {
            origin: self.read_to,
            fragments: self.fragments.split_off(alt_from),
        };
        image.alt = build(self.source, alt, self.notes).text;
        Some(FragmentKind::Atom(InlineKind::Image(image)))
    }
}

fn link(link_type: LinkType, destination: &str, title: &str) -> InlineKind {
    if let Some(id) = destination.strip_prefix('#')
        && !id.is_empty()
    {
        return InlineKind::Reference {
            id: id.to_owned(),
            // 中身を読み終えるまで分からないので、`build` が決める。
            auto_text: false,
        };
    }
    InlineKind::Link {
        destination: match link_type {
            LinkType::Email => format!("mailto:{destination}"),
            _ => destination.to_owned(),
        },
        title: written_title(title),
    }
}

fn written_title(title: &str) -> Option<String> {
    (!title.is_empty()).then(|| with_line_feeds(title))
}

fn with_line_feeds(value: &str) -> String {
    value.replace("\r\n", "\n")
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
    notes.extend(unread_marks(source, &text.fragments));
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
                    let (before, inside) = inlines.split_at_mut(at + 1);
                    let inline = &mut before[at];
                    inline.range.end = start;
                    if let InlineKind::Reference { auto_text, .. } = &mut inline.kind {
                        *auto_text = inline.range.start == start
                            && !inside
                                .iter()
                                .any(|inline| matches!(inline.kind, InlineKind::Image(_)));
                    }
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

/// 太字や打ち消し線にならず、文字として残った `**` と `~~` の組の所見。範囲は、始めの記号から終わりの記号まで。
///
/// 記号がちょうど2つ続くものだけを、左から順に組にする。URL の中のものは数えない。
fn unread_marks(source: &str, fragments: &[Fragment]) -> Vec<SyntaxNote> {
    let is_break = |index: Option<usize>| {
        let fragment = index.and_then(|index| fragments.get(index));
        fragment.is_none_or(|fragment| matches!(fragment.kind, FragmentKind::Break { .. }))
    };
    let mut notes = Vec::new();
    let mut openings: [Option<usize>; 2] = [None; 2];
    let mut url = None;
    for (index, Fragment { source: span, kind }) in fragments.iter().enumerate() {
        match kind {
            FragmentKind::Open(Container::Inline(_)) if !source[span.start..].starts_with('[') => {
                url = Some(*span);
            }
            FragmentKind::Close if url == Some(*span) => url = None,
            FragmentKind::Verbatim if url.is_none() => {
                let mut from = span.start;
                while let Some(found) = source[from..span.end].find(['*', '~']) {
                    let start = from + found;
                    let mark = source.as_bytes()[start];
                    let rest = source[start..span.end].bytes();
                    let end = start + rest.take_while(|byte| *byte == mark).count();
                    from = end;
                    if end - start != 2 {
                        continue;
                    }
                    let after_text = !source[..start].ends_with(char::is_whitespace)
                        && !(start == span.start && is_break(index.checked_sub(1)));
                    let before_text = !source[end..].starts_with(char::is_whitespace)
                        && !(end == span.end && is_break(Some(index + 1)));
                    let (opening, kind) = if mark == b'*' {
                        (&mut openings[0], SyntaxNoteKind::UnreadStrong)
                    } else {
                        (&mut openings[1], SyntaxNoteKind::UnreadStrikethrough)
                    };
                    if after_text && let Some(start) = opening.take() {
                        let source = SourceSpan { start, end };
                        notes.push(SyntaxNote { kind, source });
                    } else if before_text {
                        opening.get_or_insert(start);
                    }
                }
            }
            _ => {}
        }
    }
    notes
}

/// 行末の空白で書いた強制改行の所見。範囲は空白だけとする。
pub(super) fn trailing_spaces(source: &str, line_break: SourceSpan) -> Option<SyntaxNote> {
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
    /// 異体字セレクタを除いた、最後の文字。
    last_char: Option<char>,
}

impl Builder {
    fn push(&mut self, value: &str, source: SourceSpan, kind: SegmentKind) {
        if value.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(value);
        self.last_char = value
            .chars()
            .rfind(|&c| !is_variation_selector(c))
            .or(self.last_char);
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
        let before = self.last_char.filter(|&c| c != '\n');
        if !joined && needs_space(before, after.filter(|&c| c != '\n')) {
            self.push(" ", line_end, SegmentKind::Inserted);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use crate::model::{BlockKind, ParsedFile, ResolvedImagePath, TextHit};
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
                ("\u{FFFC}", "`x`", Replaced),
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
    fn a_variation_selector_at_the_line_end_follows_the_character_before_it() {
        for (source, expected) in [
            ("葛\u{E0100}\nabc", "葛\u{E0100}abc"),
            ("神\u{FE00}\nabc", "神\u{FE00}abc"),
            ("a\u{FE0F}\nabc", "a\u{FE0F} abc"),
            ("甲\\\n\u{FE00}\nabc", "甲\n\u{FE00}abc"),
        ] {
            assert_eq!(texts(&parse(source))[0].as_str(), expected, "{source:?}");
        }
    }

    #[test]
    fn many_lines_of_variation_selectors_do_not_reread_the_text_before_them() {
        const LIMIT: Duration = Duration::from_secs(10);
        for (unit, joined) in [
            ("\u{FE00}\n", ""),
            ("\u{E0100}\n", ""),
            ("甲\u{FE00}\n", "甲"),
        ] {
            let source = unit.repeat(400_000 / unit.len());
            let started = Instant::now();
            let file = parse(&source);
            assert!(started.elapsed() < LIMIT, "{unit:?}");
            assert!(texts(&file)[0].as_str().starts_with(joined));
            assert!(!texts(&file)[0].as_str().contains(' '), "{unit:?}");
        }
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

    /// 要素ごとの、種類・論理テキストの範囲・ソースの文字。
    fn elements(source: &str) -> Vec<(InlineKind, (usize, usize), String)> {
        texts(&parse(source))
            .into_iter()
            .flat_map(LogicalText::inlines)
            .map(|inline| {
                let written = &source[inline.source.start..inline.source.end];
                let TextSpan { start, end } = inline.range;
                (inline.kind.clone(), (start, end), written.to_owned())
            })
            .collect()
    }

    fn link(destination: &str, title: Option<&str>) -> InlineKind {
        InlineKind::Link {
            destination: destination.to_owned(),
            title: title.map(str::to_owned),
        }
    }

    fn reference(id: &str, auto_text: bool) -> InlineKind {
        InlineKind::Reference {
            id: id.to_owned(),
            auto_text,
        }
    }

    fn raw_html(content: &str) -> InlineKind {
        InlineKind::RawHtml {
            content: content.to_owned(),
        }
    }

    fn images(source: &str) -> Vec<Image> {
        elements(source)
            .into_iter()
            .filter_map(|(kind, ..)| match kind {
                InlineKind::Image(image) => Some(image),
                _ => None,
            })
            .collect()
    }

    fn alt(source: &str) -> String {
        let [image] = &images(source)[..] else {
            panic!("{source:?}");
        };
        image.alt.clone()
    }

    #[test]
    fn every_way_of_writing_a_link_has_its_destination_and_title() {
        for (written, text, destination, title) in [
            ("[甲](a.md)", "甲", "a.md", None),
            ("[甲](a.md \"題\")", "甲", "a.md", Some("題")),
            ("[甲](<a b.md> '\\'&amp;')", "甲", "a b.md", Some("'&")),
            ("[甲](a\\_b.md?x&amp;y)", "甲", "a_b.md?x&y", None),
            ("[甲](a%20b.md)", "甲", "a%20b.md", None),
            ("[甲]()", "甲", "", None),
            ("[](a.md)", "", "a.md", None),
            ("[甲][参]", "甲", "r.md", Some("参の題")),
            ("[参][]", "参", "r.md", Some("参の題")),
            ("[参]", "参", "r.md", Some("参の題")),
            (
                "<https://a.b/c_d\\*>",
                "https://a.b/c_d\\*",
                "https://a.b/c_d\\*",
                None,
            ),
            ("<a@b.c>", "a@b.c", "mailto:a@b.c", None),
            ("[\\*甲*乙*\\]](a.md)", "*甲乙]", "a.md", None),
            ("[甲\\\\](a.md)", "甲\\", "a.md", None),
        ] {
            let source = format!("前{written}\\*後\n\n[参]: r.md (参の題)\n");
            assert_eq!(strings(&source), [format!("前{text}*後")], "{written}");
            assert_eq!(
                elements(&source),
                [(
                    link(destination, title),
                    (3, 3 + text.len()),
                    written.to_owned()
                )]
            );
        }
        assert!(elements("[甲] [甲][乙] \\[甲](乙) &lt;a@b.c>\n").is_empty());
    }

    #[test]
    fn a_destination_that_is_only_an_id_makes_a_reference() {
        for (written, kind) in [
            ("[甲](#x)", reference("x", false)),
            ("[甲]( #図-1 \"題\")", reference("図-1", false)),
            ("[甲](#a%20B#c)", reference("a%20B#c", false)),
            ("[甲][参]", reference("r", false)),
            ("[甲](#)", link("#", None)),
            ("[甲](b.md#x)", link("b.md#x", None)),
            ("[甲](https://a.b/#x)", link("https://a.b/#x", None)),
        ] {
            let source = format!("{written}\n\n[参]: #r\n");
            assert_eq!(strings(&source), ["甲"]);
            assert_eq!(elements(&source), [(kind, (0, 3), written.to_owned())]);
        }
    }

    #[test]
    fn only_a_reference_that_shows_nothing_gets_its_text_later() {
        assert_eq!(strings("前[](#x)後\n"), ["前後"]);
        assert_eq!(
            elements("前[](#x)後\n"),
            [(reference("x", true), (3, 3), "[](#x)".to_owned())]
        );
        for (source, auto_text) in [
            ("[**](#x)", false),
            ("[`c`](#x)", false),
            ("[![a](b)](#x)", false),
            ("[<b></b>](#x)", true),
        ] {
            assert_eq!(elements(source)[0].0, reference("x", auto_text), "{source}");
        }
    }

    #[test]
    fn code_keeps_its_content_and_leaves_one_character() {
        for (written, content) in [
            ("`c`", "c"),
            ("`` a`b ``", "a`b"),
            ("` `", " "),
            ("`\\*&amp;*<b>[x](y)`", "\\*&amp;*<b>[x](y)"),
            ("`a\nb`", "a b"),
            ("`a\r\nb`", "a b"),
            ("`\r\na\r\n`", "a"),
            ("`a \r\n  b`", "a    b"),
        ] {
            let source = format!("前{written}後");
            assert_eq!(strings(&source), ["前\u{FFFC}後"], "{written:?}");
            let kind = InlineKind::Code {
                content: content.to_owned(),
            };
            assert_eq!(elements(&source), [(kind, (3, 6), written.to_owned())]);
        }
        assert_eq!(elements("# `c`\t\n")[0].2, "`c`");
        assert_eq!(
            strings("a\n`b`\n日\n`c`\n"),
            ["a \u{FFFC}日\u{FFFC}"],
            "the placeholder is not Japanese"
        );
    }

    #[test]
    fn an_html_tag_is_kept_as_written_and_has_no_width() {
        let source = "<b>甲</b>a\n<br/>\nb<!-- 乙 -->\\*\n";
        assert_eq!(strings(source), ["甲a b*"]);
        let expected = [("<b>", 0), ("</b>", 3), ("<br/>", 5), ("<!-- 乙 -->", 6)];
        assert_eq!(
            elements(source),
            expected.map(|(tag, at)| (raw_html(tag), (at, at), tag.to_owned()))
        );
        let source = "> 甲<a\r\n>   href=\"x\">乙\r\n";
        assert_eq!(strings(source), ["甲乙"]);
        assert_eq!(elements(source)[0].0, raw_html("<a\n  href=\"x\">"));
    }

    #[test]
    fn an_image_leaves_no_text_and_keeps_what_was_written() {
        let source = "甲![図*x*](img/a%20b.png \"題\")乙![][i]\n\n[i]: <../c d.png>\n";
        assert_eq!(strings(source), ["甲乙"]);
        let image = |raw: &str, resolved: &str, alt: &str, title: Option<&str>| {
            InlineKind::Image(Image {
                path: ImagePath {
                    raw: raw.to_owned(),
                    resolved: ResolvedImagePath::Relative(resolved.to_owned()),
                },
                alt: alt.to_owned(),
                title: title.map(str::to_owned),
            })
        };
        assert_eq!(
            elements(source),
            [
                (
                    image("img/a%20b.png", "img/a b.png", "図x", Some("題")),
                    (3, 3),
                    "![図*x*](img/a%20b.png \"題\")".to_owned()
                ),
                (
                    image("../c d.png", "../c d.png", "", None),
                    (6, 6),
                    "![][i]".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn the_alternative_text_is_the_plain_text_of_what_is_inside() {
        for (written, expected) in [
            ("図", "図"),
            ("*a **b*** ~~c~~", "a b c"),
            ("`a*b` c", "a*b c"),
            ("\\*a\\] &amp;", "*a] &"),
            ("<b>a</b>", "a"),
            ("[a](b) [c][i]", "a c"),
            ("a ![b ![c](d)](e) f", "a b c f"),
            ("日\n本", "日本"),
            ("a\nb", "a b"),
            ("a\\\nb", "a\nb"),
            ("a  \nb", "a\nb"),
            ("a\u{FFFC}b", "a\u{FFFC}b"),
        ] {
            for source in [
                format!("x![{written}](y)z\n\n[i]: j\n"),
                format!("x![{written}](y)z\n\n[i]: j\n").replace('\n', "\r\n"),
            ] {
                assert_eq!(alt(&source), expected, "{source:?}");
                assert_eq!(strings(&source), ["xz"], "{source:?}");
                assert_eq!(elements(&source).len(), 1, "{source:?}");
            }
        }
    }

    #[test]
    fn every_way_of_writing_an_image_covers_all_of_its_brackets() {
        for written in ["![i](j)", "![i][i]", "![i][]", "![i]"] {
            let source = format!("前{written}\\*後\n\n[i]: j\n");
            assert_eq!(strings(&source), ["前*後"], "{written}");
            let [(InlineKind::Image(image), (3, 3), found)] = &elements(&source)[..] else {
                panic!("{written}");
            };
            assert_eq!((image.path.raw.as_str(), found.as_str()), ("j", written));
        }
    }

    #[test]
    fn marks_and_breaks_inside_an_alternative_text_are_noted() {
        assert_eq!(
            notes("*甲*![a **b**  \nc](d)~~乙~~\n"),
            [
                (SyntaxNoteKind::Emphasis, "*甲*".to_owned()),
                (SyntaxNoteKind::Strong, "**b**".to_owned()),
                (SyntaxNoteKind::TrailingSpaceBreak, "  ".to_owned()),
                (SyntaxNoteKind::Strikethrough, "~~乙~~".to_owned()),
            ]
        );
    }

    #[test]
    fn html_inside_an_alternative_text_is_noted_and_not_an_element() {
        let html = |written: &str| (SyntaxNoteKind::HtmlInAltText, written.to_owned());
        let source = "<i>![a *<b>*[</b>](c) ![<!-- d -->](e)](f)</i>\n";
        assert_eq!(
            notes(source),
            [
                (SyntaxNoteKind::Emphasis, "*<b>*".to_owned()),
                html("<b>"),
                html("</b>"),
                html("<!-- d -->"),
            ]
        );
        let kinds = elements(source).into_iter().map(|(kind, ..)| kind.name());
        assert_eq!(kinds.collect::<Vec<_>>(), ["raw-html", "image", "raw-html"]);
        assert_eq!(alt(source), "a  ");
        assert_eq!(notes("[a]{b![<i>](c)}\n"), [html("<i>")]);
        assert_eq!(notes("[a]{b=\"![<i>](c)\"}\n"), []);
    }

    #[test]
    fn a_link_comes_before_the_elements_inside_it() {
        let names = |source: &str| -> Vec<_> {
            elements(source)
                .into_iter()
                .map(|(kind, range, _)| (kind.name(), range))
                .collect()
        };
        assert_eq!(
            names("<i>[<b>甲`c`![x](y)</b>](z)</i>\n"),
            [
                ("link", (0, 6)),
                ("raw-html", (0, 0)),
                ("raw-html", (0, 0)),
                ("code", (3, 6)),
                ("image", (6, 6)),
                ("raw-html", (6, 6)),
                ("raw-html", (6, 6)),
            ]
        );
        assert_eq!(
            names("[![x](y)](z)\n"),
            [("link", (0, 0)), ("image", (0, 0))]
        );
    }

    #[test]
    fn headings_cells_and_items_have_elements_of_their_own() {
        let source =
            "# [甲](a) `b` #\n\n- <i>[乙](#c)\n\n|`x\\|y`|[d\\|e](f\\|g)|\n|-|-|\n|![h\\|i](j)|\n";
        assert_eq!(
            strings(source),
            ["甲 \u{FFFC}", "乙", "\u{FFFC}", "d|e", "", ""]
        );
        let kinds: Vec<_> = elements(source)
            .into_iter()
            .map(|(kind, ..)| kind)
            .collect();
        let code = |content: &str| InlineKind::Code {
            content: content.to_owned(),
        };
        assert_eq!(
            kinds[..6],
            [
                link("a", None),
                code("b"),
                reference("c", false),
                raw_html("<i>"),
                code("x|y"),
                link("f|g", None),
            ]
        );
        assert_eq!(alt(source), "h|i");
    }

    #[test]
    fn line_ends_change_neither_the_text_nor_the_characters_pointed_at() {
        let lines = "# 題 \\*a\\*\n\n甲\na\nb  \n&amp;c\\\n\\*d*e\nf*\n\n> 引用\n> x\n> \\*y  \n> z\n\n\
                     - 項\n  p\n  q `r\n  s` <i\n  t>\n\n| \\|r | &lt;s |\n|---|---|\n| t | 日 |\n\n題\nu\nv\n===\n\n\
                     [a\nb](c 'd\ne')![f  \ng\nh](i \"j\nk\")\n\nw\\\n";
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
            let moved: Vec<_> = left
                .inlines()
                .iter()
                .map(|inline| Inline {
                    source: span(to_crlf(inline.source.start), to_crlf(inline.source.end)),
                    ..inline.clone()
                })
                .collect();
            assert_eq!(moved, right.inlines());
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

    #[test]
    fn a_pair_of_marks_left_in_the_text_is_reported() {
        let strong = SyntaxNoteKind::UnreadStrong;
        let strikethrough = SyntaxNoteKind::UnreadStrikethrough;
        for (source, written) in [
            ("これは**「重要」**です。\n", "**「重要」**"),
            ("と**[語]{読み=y}**\n", "**[語]{読み=y}**"),
            ("と**「[語](u)」**\n後", "**「[語](u)」**"),
            ("甲**「乙\n丙」**丁\n", "**「乙\n丙」**"),
            ("甲**「`乙`」**丁\n", "**「`乙`」**"),
            ("[甲**「乙」**丙](u)\n", "**「乙」**"),
            ("![甲**「乙」**丙](u)\n", "**「乙」**"),
            ("# 甲**「乙」**丙\n", "**「乙」**"),
            ("|甲**「乙」**丙|\n|-|\n", "**「乙」**"),
            ("甲**「*乙*」**丙\n", "**「*乙*」**"),
            ("甲\\***「乙」**丙\n", "**「乙」**"),
            ("***甲*「乙」**丙\n", "***甲*「乙」**"),
            (">甲**「乙\n>**丙」**丁\n", "**「乙\n>**丙」**"),
        ] {
            let mut found = notes(source);
            found.retain(|(kind, _)| *kind != SyntaxNoteKind::Emphasis);
            assert_eq!(found, [(strong.clone(), written.to_owned())], "{source:?}");
        }
        assert_eq!(
            strings("これは**「重要」**です。\n"),
            ["これは**「重要」**です。"]
        );
        assert_eq!(
            notes("甲**「一」**乙~~「二」~~丙\n"),
            [
                (strong.clone(), "**「一」**".to_owned()),
                (strikethrough.clone(), "~~「二」~~".to_owned()),
            ]
        );
        assert_eq!(
            notes("甲**「~~「一」~~二」**丙\n"),
            [
                (strong, "**「~~「一」~~二」**".to_owned()),
                (strikethrough, "~~「一」~~".to_owned()),
            ]
        );
    }

    #[test]
    fn other_marks_left_in_the_text_are_not_reported() {
        for source in [
            "甲**「乙」\n",
            "甲**「乙」\n\n「丙」**丁\n",
            "甲**「乙」~~丙\n",
            "甲*「乙」*丙\n",
            "甲~「乙」~丙\n",
            "甲***「乙」***丙\n",
            "甲****「乙」****丙\n",
            "甲~~~「乙」~~~丙\n",
            "甲 ** 乙 ** 丙\n",
            "甲\u{3000}**\u{3000}乙\u{3000}**\u{3000}丙\n",
            "甲」** 乙 **「丙\n",
            "甲\\*\\*「乙」\\*\\*丙\n",
            "甲**「乙」\\*\\*丙\n",
            "甲\\~~「乙」\\~~丙\n",
            "甲&#42;&#42;「乙」&#42;&#42;丙\n",
            "甲`**「乙」**`丙\n",
            "甲<b title=\"**「乙」**\">丙\n",
            "甲<!-- **「乙」** -->丙\n",
            "<https://a.b/**「乙」**丙>\n",
            "https://a.b/~~(c)~~d\n",
            "https://a.b/**(c)**d\n",
            "![<https://a.b/**(c)**d>](u)\n",
            "[甲](u**(c)**d)\n",
            "[甲](u \"**「乙」**丙\")\n",
            "[甲]{読み=**「乙」**丙}\n",
            "甲**\n",
            "**\n",
            "|甲**|「乙」**丙|\n|-|-|\n",
            "```\n**「乙」**丙\n```\n",
        ] {
            let found = notes(source);
            assert!(
                found.iter().all(|(kind, _)| !matches!(
                    kind,
                    SyntaxNoteKind::UnreadStrong | SyntaxNoteKind::UnreadStrikethrough
                )),
                "{source:?}: {found:?}"
            );
        }
    }

    #[test]
    fn each_mark_left_in_the_text_is_used_once_from_the_left() {
        for (source, written) in [
            ("甲**「乙**「丙」**丁\n", vec!["**「乙**"]),
            ("甲**「乙」**丙」**丁\n", vec!["**「乙」**"]),
            (
                "[甲**「乙」**丙](u)[丁**「戊」**己](u)\n",
                vec!["**「乙」**", "**「戊」**"],
            ),
            // パーサーは、あいだの `**丙**` を太字として読む。
            (
                "甲**「乙」**丙**「丁」**戊\n",
                vec!["**「乙」**丙**「丁」**"],
            ),
        ] {
            let found: Vec<_> = notes(source)
                .into_iter()
                .filter(|(kind, _)| *kind == SyntaxNoteKind::UnreadStrong)
                .map(|(_, written)| written)
                .collect();
            assert_eq!(found, written, "{source:?}");
        }
        for unit in [
            "甲**「",
            "」**甲",
            "甲**「乙」**丙",
            "** ",
            "[**「",
            "*",
            "~~「*",
        ] {
            let source = format!("{}\n", unit.repeat(200_000 / unit.len()));
            assert!(!parse(&source).blocks().is_empty());
        }
    }
}
