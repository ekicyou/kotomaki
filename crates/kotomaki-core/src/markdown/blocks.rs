//! ブロックの読み取り：パーサーのイベントから、入れ子のあるブロックの下書きを作る。

use std::cell::RefCell;
use std::collections::BTreeMap;

use pulldown_cmark::{
    BlockQuoteKind, BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, RefDefs,
    Tag, TagEnd,
};

use super::{Draft, DraftBlock, DraftId, DraftText};
use crate::model::{AlertKind, BlockKind, LinkDefinition, SourceSpan, SyntaxNote, SyntaxNoteKind};

const OPTIONS: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_GFM);

/// 文字を持つ1つのブロックの、インラインのイベントの列。範囲はファイルの頭から数える。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct InlineEvents<'a> {
    /// 文字を持つブロックの下書きの番号。
    pub block: DraftId,
    /// 書かれた順のイベントと、そのソースの範囲。
    pub events: Vec<(Event<'a>, SourceSpan)>,
}

/// ソースの start から後ろを読み、ブロックと参照リンクの定義を下書きに足す。文字を持つブロックごとのイベントの列を返す。
///
/// ブロックと定義の範囲は、最後の行の改行と、後ろの空行を含まない。行末の空白は含む。
/// コードと HTML の中身は、行の頭の `> ` と字下げを除き、行の終わりを CRLF でも `\n` にした文字列とする。
pub(super) fn read<'a>(source: &'a str, start: usize, draft: &mut Draft) -> Vec<InlineEvents<'a>> {
    let mut reader = Reader {
        source,
        start,
        lf_codes: None,
        draft,
        open: Vec::new(),
        texts: Vec::new(),
    };
    let undefined = RefCell::new(Vec::new());
    let on_undefined = |link: BrokenLink<'_>| {
        let end = start
            + match link.link_type {
                LinkType::Reference => link.span.end,
                // パーサーの範囲は、後ろの `[]` を含まない。
                LinkType::Collapsed if source[start + link.span.end..].starts_with("[]") => {
                    link.span.end + "[]".len()
                }
                _ => return None,
            };
        undefined.borrow_mut().push(SyntaxNote {
            kind: SyntaxNoteKind::UndefinedLinkReference {
                label: link.reference.into_string(),
            },
            source: SourceSpan {
                start: start + link.span.start,
                end,
            },
        });
        None
    };
    let events =
        Parser::new_with_broken_link_callback(&source[start..], OPTIONS, Some(on_undefined))
            .into_offset_iter();
    reader.draft.link_definitions = link_definitions(source, start, events.reference_definitions());
    for (event, range) in events {
        let span = SourceSpan {
            start: start + range.start,
            end: start + range.end,
        };
        reader.event(event, span);
        // パーサーは、ブロックの中の文字の最初のイベントを返す前に、そのブロックの分をまとめて知らせる。
        if let Some(block) = reader.open.last_mut() {
            block.undefined.append(&mut undefined.borrow_mut());
        }
    }
    reader.texts
}

struct Reader<'a, 'd> {
    source: &'a str,
    /// 読み始めの位置。
    start: usize,
    /// [`codes_across_lines`] の結果。要るときに1回だけ作る。
    lf_codes: Option<BTreeMap<usize, String>>,
    draft: &'d mut Draft,
    /// 読んでいる途中のブロック。外側から。
    open: Vec<OpenBlock<'a>>,
    texts: Vec<InlineEvents<'a>>,
}

struct OpenBlock<'a> {
    kind: BlockKind,
    /// パーサーが返した範囲。後ろの改行と空行を含む。
    parsed: SourceSpan,
    /// リスト項目に直に書いた文字を包む段落。パーサーのイベントには始めも終わりもない。
    implicit: bool,
    /// 字下げだけで書いたコードブロック。
    indented: bool,
    children: Vec<DraftId>,
    last_child: Option<ChildEnd>,
    events: Vec<(Event<'a>, SourceSpan)>,
    /// パーサーが知らせた、定義のない参照リンク。
    undefined: Vec<SyntaxNote>,
}

#[derive(Clone, Copy)]
struct ChildEnd {
    /// パーサーが返した範囲の終わり。
    parsed: usize,
    /// 後ろの改行と空行を除いた範囲の終わり。
    trimmed: usize,
}

impl<'a> Reader<'a, '_> {
    fn event(&mut self, event: Event<'a>, mut span: SourceSpan) {
        match event {
            Event::Start(tag) => match block_kind(&tag) {
                Some(kind) => {
                    if matches!(kind, BlockKind::List { .. } | BlockKind::ListItem { .. }) {
                        span.start = marker_start(self.source, span);
                    }
                    self.before_block(span);
                    // 項目の中の段落を、パーサーはゆるいリストでだけ返す。リンクの定義の後ろの空行は、これで分かる。
                    if kind == BlockKind::Paragraph {
                        self.loosen_list();
                    }
                    self.open(kind, span, false);
                    if let Some(block) = self.open.last_mut() {
                        block.indented = matches!(tag, Tag::CodeBlock(CodeBlockKind::Indented));
                    }
                }
                None => self.inline(Event::Start(tag), span),
            },
            Event::End(tag) if is_inline(tag) => self.inline(Event::End(tag), span),
            Event::End(_) => {
                self.close_implicit();
                self.close();
            }
            Event::Rule => {
                self.before_block(span);
                self.open(BlockKind::ThematicBreak, span, false);
                self.close();
            }
            Event::TaskListMarker(done) => {
                let item = self.open.iter_mut().rev().find_map(|block| {
                    if let BlockKind::ListItem { task } = &mut block.kind {
                        Some(task)
                    } else {
                        None
                    }
                });
                if let Some(task) = item {
                    *task = Some(done);
                }
            }
            Event::Code(content) => {
                let content = self.code_with_line_feeds(content, span);
                self.inline(Event::Code(content), span);
            }
            _ => self.inline(event, span),
        }
    }

    /// パーサーは、コードの中の CRLF を2つの空白にする。LF のときと同じ1つの空白にする。
    fn code_with_line_feeds(&mut self, content: CowStr<'a>, span: SourceSpan) -> CowStr<'a> {
        if !self.source[span.start..span.end].contains("\r\n") {
            return content;
        }
        self.lf_codes
            .get_or_insert_with(|| codes_across_lines(self.source, self.start))
            .remove(&span.start)
            .map_or(content, CowStr::from)
    }

    fn before_block(&mut self, span: SourceSpan) {
        self.close_implicit();
        self.note_blank_line_before(span.start);
    }

    fn open(&mut self, kind: BlockKind, mut span: SourceSpan, implicit: bool) {
        match kind {
            BlockKind::TableRow { .. } => span.end = trim_newlines(self.source, span),
            // 足りないセルに、パーサーは次の行の頭の位置を返す。
            BlockKind::TableCell => {
                if let Some(row) = self.open.last() {
                    span.end = span.end.min(row.parsed.end);
                    span.start = span.start.min(span.end);
                }
            }
            // パーサーの範囲は、後ろの空行の字下げを含むことがある。中身の行を読むたびに広げる。
            BlockKind::HtmlBlock { .. } => span.end = span.start,
            _ => {}
        }
        self.open.push(OpenBlock {
            kind,
            parsed: span,
            implicit,
            indented: false,
            children: Vec::new(),
            last_child: None,
            events: Vec::new(),
            undefined: Vec::new(),
        });
    }

    fn inline(&mut self, event: Event<'a>, span: SourceSpan) {
        if let (Some(block), Event::Text(line) | Event::Html(line)) = (self.open.last_mut(), &event)
        {
            match &mut block.kind {
                BlockKind::CodeBlock { content, .. } => {
                    content.push_str(line);
                    return;
                }
                BlockKind::HtmlBlock { content } => {
                    content.push_str(line);
                    block.parsed.end = span.end;
                    return;
                }
                _ => {}
            }
        }
        if !self
            .open
            .last()
            .is_some_and(|block| holds_text(&block.kind))
        {
            // エスケープした文字のイベントは、`\` を範囲に含まない。
            let escaped = self.source[..span.start].ends_with('\\');
            let start = span.start - usize::from(escaped);
            self.note_blank_line_before(start);
            self.open(BlockKind::Paragraph, SourceSpan { start, ..span }, true);
        }
        if let Some(block) = self.open.last_mut() {
            if block.implicit {
                block.parsed.end = block.parsed.end.max(span.end);
            }
            block.events.push((event, span));
        }
    }

    fn close_implicit(&mut self) {
        if let Some(block) = self.open.last_mut()
            && block.implicit
        {
            let rest = &self.source[block.parsed.end..];
            block.parsed.end += rest.find(['\n', '\r']).unwrap_or(rest.len());
            self.close();
        }
    }

    fn close(&mut self) {
        let Some(block) = self.open.pop() else {
            return;
        };
        let source = SourceSpan {
            start: block.parsed.start,
            // コードと HTML は末尾の改行を1つしか除かないので、単独の CR が続くと、引用や注記の終わりが子の終わりより前になることがある。
            end: block
                .last_child
                .map_or(0, |child| child.trimmed)
                .max(self.trimmed_end(&block)),
        };
        let written = &self.source[source.start..source.end];
        let mut notes = undefined_references(self.source, &block.events, block.undefined);
        let mut content_start = 0;
        match block.kind {
            BlockKind::Heading { .. } => match atx_content_start(written) {
                Some(start) => content_start = start,
                None => notes.push(SyntaxNote {
                    kind: SyntaxNoteKind::SetextHeading,
                    source,
                }),
            },
            BlockKind::TableCell => {
                content_start = written.len() - written.trim_start_matches([' ', '\t']).len();
            }
            BlockKind::BlockQuote => notes.extend(self.unknown_alert(&block.children)),
            BlockKind::CodeBlock { .. } if block.indented => notes.push(SyntaxNote {
                kind: SyntaxNoteKind::IndentedCode,
                source,
            }),
            _ => {}
        }
        let text = holds_text(&block.kind).then(|| DraftText {
            origin: source.start + content_start,
            fragments: Vec::new(),
        });
        let has_text = text.is_some();
        let id = self.draft.add(DraftBlock {
            kind: block.kind,
            source,
            children: block.children,
            text,
            notes,
        });
        if has_text {
            self.texts.push(InlineEvents {
                block: id,
                events: block.events,
            });
        }
        match self.open.last_mut() {
            Some(parent) => parent.children.push(id),
            None => self.draft.roots.push(id),
        }
        self.child_ended(block.parsed.end, source.end);
    }

    fn child_ended(&mut self, parsed: usize, trimmed: usize) {
        if let Some(parent) = self.open.last_mut() {
            parent.last_child = Some(ChildEnd { parsed, trimmed });
        }
    }

    fn trimmed_end(&self, block: &OpenBlock<'_>) -> usize {
        match block.kind {
            BlockKind::List { .. } | BlockKind::ListItem { .. } | BlockKind::Footnote { .. } => {
                // 子の範囲を読み直さない。深い入れ子の後ろに長い空行が続いても、時間が入れ子の深さに比例して増えない。
                let from = block
                    .last_child
                    .map_or(block.parsed.start, |child| child.parsed);
                let rest = SourceSpan {
                    start: from.min(block.parsed.end),
                    end: block.parsed.end,
                };
                trim_blank_lines(self.source, rest)
                    .unwrap_or_else(|| block.last_child.map_or(from, |child| child.trimmed))
            }
            BlockKind::CodeBlock { .. } | BlockKind::HtmlBlock { .. } => {
                trim_last_newline(self.source, block.parsed)
            }
            _ => trim_newlines(self.source, block.parsed),
        }
    }

    /// リストか項目の中で、前の子とのあいだに空行があれば、ゆるいリストにする。
    fn note_blank_line_before(&mut self, start: usize) {
        let previous = self.open.last().and_then(|parent| parent.last_child);
        if let Some(previous) = previous
            && has_blank_line(&self.source[previous.trimmed.min(start)..start])
        {
            self.loosen_list();
        }
    }

    /// いま読んでいるのがリストか項目の直下なら、そのリストをゆるいリストにする。
    fn loosen_list(&mut self) {
        let list = match self.open.as_mut_slice() {
            [.., list, item] if matches!(item.kind, BlockKind::ListItem { .. }) => list,
            [.., list] => list,
            [] => return,
        };
        if let BlockKind::List { tight, .. } = &mut list.kind {
            *tight = false;
        }
    }

    fn unknown_alert(&self, children: &[DraftId]) -> Option<SyntaxNote> {
        let first = &self.draft.blocks[children.first()?.0];
        if first.kind != BlockKind::Paragraph {
            return None;
        }
        let paragraph = &self.source[first.source.start..first.source.end];
        let line = paragraph
            .split(['\n', '\r'])
            .next()?
            .trim_end_matches([' ', '\t']);
        let name = line.strip_prefix("[!")?.strip_suffix(']')?;
        if name.trim().is_empty() || name.contains(['[', ']', '\\']) {
            return None;
        }
        Some(SyntaxNote {
            kind: SyntaxNoteKind::UnknownAlert {
                name: name.to_owned(),
            },
            source: SourceSpan {
                start: first.source.start,
                end: first.source.start + line.len(),
            },
        })
    }
}

fn block_kind(tag: &Tag<'_>) -> Option<BlockKind> {
    Some(match tag {
        Tag::Paragraph => BlockKind::Paragraph,
        Tag::Heading { level, .. } => BlockKind::Heading {
            level: *level as u8,
            id: None,
        },
        Tag::BlockQuote(None) => BlockKind::BlockQuote,
        Tag::BlockQuote(Some(kind)) => BlockKind::Alert {
            kind: match kind {
                BlockQuoteKind::Note => AlertKind::Note,
                BlockQuoteKind::Tip => AlertKind::Tip,
                BlockQuoteKind::Important => AlertKind::Important,
                BlockQuoteKind::Warning => AlertKind::Warning,
                BlockQuoteKind::Caution => AlertKind::Caution,
            },
        },
        Tag::List(first_number) => BlockKind::List {
            ordered: first_number.is_some(),
            tight: true,
        },
        Tag::Item => BlockKind::ListItem { task: None },
        Tag::Table(_) => BlockKind::Table,
        Tag::TableHead => BlockKind::TableRow { header: true },
        Tag::TableRow => BlockKind::TableRow { header: false },
        Tag::TableCell => BlockKind::TableCell,
        Tag::CodeBlock(kind) => BlockKind::CodeBlock {
            language: match kind {
                CodeBlockKind::Fenced(info) => {
                    info.split_ascii_whitespace().next().map(str::to_owned)
                }
                CodeBlockKind::Indented => None,
            },
            content: String::new(),
        },
        Tag::HtmlBlock => BlockKind::HtmlBlock {
            content: String::new(),
        },
        Tag::FootnoteDefinition(label) => BlockKind::Footnote {
            label: label.to_string(),
        },
        _ => return None,
    })
}

fn is_inline(tag: TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

fn holds_text(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Paragraph | BlockKind::Heading { .. } | BlockKind::TableCell
    )
}

/// 改行を LF にそろえて読んだときの、行をまたぐコードの中身。鍵は、元のソースでのコードの始まり。
///
/// 続く行の頭のどこまでが `> ` や字下げなのかは、パーサーだけが知っている。
fn codes_across_lines(source: &str, start: usize) -> BTreeMap<usize, String> {
    let source = &source[start..];
    let lf_source = source.replace("\r\n", "\n");
    let mut removed = 0;
    let mut line_ends = source
        .match_indices("\r\n")
        .enumerate()
        .map(|(before, (at, _))| at - before)
        .peekable();
    Parser::new_ext(&lf_source, OPTIONS)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            Event::Code(content) if lf_source[range.clone()].contains('\n') => {
                while line_ends.next_if(|at| *at < range.start).is_some() {
                    removed += 1;
                }
                Some((start + range.start + removed, content.into_string()))
            }
            _ => None,
        })
        .collect()
}

/// 参照リンクの定義。同じ名前の定義は、パーサーが最初の1つだけを残す。
fn link_definitions(source: &str, start: usize, definitions: &RefDefs<'_>) -> Vec<LinkDefinition> {
    let mut definitions: Vec<_> = definitions
        .iter()
        .map(|(label, definition)| {
            let end = start + definition.span.end;
            let rest = &source[end..];
            LinkDefinition {
                label: label.to_owned(),
                destination: definition.dest.to_string(),
                title: definition.title.as_ref().map(|title| title.to_string()),
                source: SourceSpan {
                    start: start + definition.span.start,
                    end: end + rest.find(['\n', '\r']).unwrap_or(rest.len()),
                },
            }
        })
        .collect();
    definitions.sort_by_key(|definition| definition.source);
    definitions
}

/// 定義のない参照リンクの所見。パーサーは `[甲][乙](url)` の `[甲][乙]` と `[甲]\[乙]` も知らせるので、
/// 2つ目の角括弧をリンク・画像・コード・HTML のタグが使ったものと、エスケープしたものを除く。
fn undefined_references(
    source: &str,
    events: &[(Event<'_>, SourceSpan)],
    mut undefined: Vec<SyntaxNote>,
) -> Vec<SyntaxNote> {
    if undefined.is_empty() {
        return undefined;
    }
    let elements: Vec<_> = events
        .iter()
        .filter(|(event, _)| {
            matches!(
                event,
                Event::Start(Tag::Link { .. } | Tag::Image { .. })
                    | Event::Code(_)
                    | Event::InlineHtml(_)
            )
        })
        .map(|(_, span)| *span)
        .collect();
    undefined.retain(|note| {
        let bracket = last_bracket(source, note.source);
        if !source[note.source.start..bracket].ends_with(']') {
            return false;
        }
        let first = elements.partition_point(|element| element.start < bracket);
        !elements[first..]
            .iter()
            .take_while(|element| element.start < note.source.end)
            .any(|element| element.end > note.source.end)
    });
    undefined
}

/// 範囲の中の、エスケープしていない最後の `[` の位置。
fn last_bracket(source: &str, span: SourceSpan) -> usize {
    let written = &source[span.start..span.end];
    written
        .rmatch_indices('[')
        .map(|(at, _)| at)
        .find(|&at| {
            let before = &written[..at];
            (before.len() - before.trim_end_matches('\\').len()).is_multiple_of(2)
        })
        .map_or(span.start, |at| span.start + at)
}

/// リストや項目の記号の始まり。パーサーは、記号の位置から字下げの桁数を引いた位置を返す。
/// タブは1バイトで何桁にもなるので、その位置は引用の `>` や前の行の改行まで戻ることがある。
fn marker_start(source: &str, span: SourceSpan) -> usize {
    let before_marker = source.as_bytes()[span.start..span.end]
        .iter()
        .take_while(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'>'));
    span.start + before_marker.count()
}

/// `#` で書いた見出しの中身の始まり。`#題` で始まる Setext 形式の見出しもあるので、`#` の後ろも見る。
fn atx_content_start(heading: &str) -> Option<usize> {
    let rest = heading.trim_start_matches('#');
    if rest.len() == heading.len() || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    Some(heading.len() - rest.trim_start_matches([' ', '\t']).len())
}

/// 最後の改行を1つだけ除いた終わり。閉じないコードブロックの後ろの空行は、中身の行である。
fn trim_last_newline(source: &str, span: SourceSpan) -> usize {
    let text = &source[span.start..span.end];
    let text = text.strip_suffix('\n').unwrap_or(text);
    span.start + text.strip_suffix('\r').unwrap_or(text).len()
}

fn trim_newlines(source: &str, span: SourceSpan) -> usize {
    let text = &source[span.start..span.end];
    span.start + text.trim_end_matches(['\n', '\r']).len()
}

/// 空行のほかの最後の行の終わり。空行しかなければ None。
fn trim_blank_lines(source: &str, mut span: SourceSpan) -> Option<usize> {
    loop {
        let end = trim_newlines(source, span);
        let text = &source[span.start..end];
        let line_start = text.rfind(['\n', '\r']).map_or(0, |at| at + 1);
        if !text[line_start..].chars().all(is_blank) {
            return Some(end);
        }
        if line_start == 0 {
            return None;
        }
        span.end = span.start + line_start;
    }
}

/// 途中から始まる最初の行と、改行のない最後の行を除いて、空行があるか。
fn has_blank_line(between: &str) -> bool {
    let mut after_cr = false;
    for (at, line) in between.split_inclusive(['\n', '\r']).enumerate() {
        let Some(body) = line.strip_suffix(['\n', '\r']) else {
            return false;
        };
        let ends_crlf = after_cr && line == "\n";
        if at > 0 && !ends_crlf && body.chars().all(is_blank) {
            return true;
        }
        after_cr = line.ends_with('\r');
    }
    false
}

/// 空行に現れる文字。引用の中のリストの空行には、引用の `>` がある。
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{B}' | '\u{C}' | '>')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ParsedFile;

    fn parse(source: &str) -> ParsedFile {
        let mut draft = Draft::default();
        read(source, 0, &mut draft);
        draft.finish("a.md", source)
    }

    /// ブロックごとに「深さ・種類・ソースの切り出し」を書かれた順に並べる。
    fn outline(source: &str) -> Vec<(usize, &'static str, String)> {
        let file = parse(source);
        let mut depths: Vec<usize> = Vec::new();
        file.blocks()
            .iter()
            .map(|block| {
                let depth = block
                    .parent
                    .map_or(0, |parent| depths[parent.0 as usize] + 1);
                depths.push(depth);
                let SourceSpan { start, end } = block.source;
                (depth, block.kind.name(), source[start..end].to_owned())
            })
            .collect()
    }

    fn assert_outline(source: &str, expected: &[(usize, &'static str, &str)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|(depth, name, text)| (*depth, *name, (*text).to_owned()))
            .collect();
        assert_eq!(outline(source), expected, "{source:?}");
    }

    fn lists_are_tight(source: &str) -> Vec<bool> {
        parse(source)
            .blocks()
            .iter()
            .filter_map(|block| match block.kind {
                BlockKind::List { tight, .. } => Some(tight),
                _ => None,
            })
            .collect()
    }

    fn tasks(source: &str) -> Vec<Option<bool>> {
        parse(source)
            .blocks()
            .iter()
            .filter_map(|block| match block.kind {
                BlockKind::ListItem { task } => Some(task),
                _ => None,
            })
            .collect()
    }

    fn origins(source: &str) -> Vec<(&'static str, usize)> {
        let mut draft = Draft::default();
        read(source, 0, &mut draft);
        draft
            .blocks
            .iter()
            .filter_map(|block| Some((block.kind.name(), block.text.as_ref()?.origin)))
            .collect()
    }

    #[test]
    fn ranges_leave_out_the_last_newline_and_the_blank_lines_after_it() {
        assert_outline(
            "一\n二  \n\n\n# 題 #\n---\n\n> 引\n>\n\n1. 項\n\n\n末",
            &[
                (0, "paragraph", "一\n二  "),
                (0, "heading", "# 題 #"),
                (0, "thematic-break", "---"),
                (0, "block-quote", "> 引\n>"),
                (1, "paragraph", "引"),
                (0, "list", "1. 項"),
                (1, "list-item", "1. 項"),
                (2, "paragraph", "項"),
                (0, "paragraph", "末"),
            ],
        );
    }

    #[test]
    fn ranges_are_the_same_for_every_kind_of_line_end() {
        let source = "一\n二\n\n- 甲\n\n\n  乙\n- 丙\n  - 丁\n\n> - 戊\n>\n> 己\n\n題\n===\n\n|a|b|\n|-|-|\n|1|\n\n- 庚\n\t- 辛\n\n\t\t+ 壬\n\t* 癸\n";
        let ranges = |source: &str, newline: &str| -> Vec<_> {
            let position = |at: usize| source[..at].replace(newline, "\n").len();
            parse(source)
                .blocks()
                .iter()
                .map(|block| {
                    let SourceSpan { start, end } = block.source;
                    (block.kind.clone(), position(start), position(end))
                })
                .collect()
        };
        let expected = ranges(source, "\n");
        for newline in ["\r\n", "\r"] {
            let found = ranges(&source.replace('\n', newline), newline);
            assert_eq!(found, expected, "{newline:?}");
        }
    }

    #[test]
    fn blank_quote_lines_after_a_list_do_not_belong_to_the_list() {
        assert_outline(
            "> - a\n>\n>\n> b\n",
            &[
                (0, "block-quote", "> - a\n>\n>\n> b"),
                (1, "list", "- a"),
                (2, "list-item", "- a"),
                (3, "paragraph", "a"),
                (1, "paragraph", "b"),
            ],
        );
        assert_outline(
            "- > a\n  >\n\n\n",
            &[
                (0, "list", "- > a\n  >"),
                (1, "list-item", "- > a\n  >"),
                (2, "block-quote", "> a\n  >"),
                (3, "paragraph", "a"),
            ],
        );
    }

    #[test]
    fn a_list_and_its_items_start_at_the_marker() {
        assert_outline(
            "- a\n\t- b\n\t- c\n",
            &[
                (0, "list", "- a\n\t- b\n\t- c"),
                (1, "list-item", "- a\n\t- b\n\t- c"),
                (2, "paragraph", "a"),
                (2, "list", "- b\n\t- c"),
                (3, "list-item", "- b"),
                (4, "paragraph", "b"),
                (3, "list-item", "- c"),
                (4, "paragraph", "c"),
            ],
        );
        for mark in [">\t", "   >\t", ">>>>\t"] {
            let source = format!("{mark}- a\n{mark}- b\n");
            let starts: Vec<_> = parse(&source)
                .blocks()
                .iter()
                .filter(|block| block.kind.name().starts_with("list"))
                .map(|block| block.source.start)
                .collect();
            let first = mark.len();
            let second = first + "- a\n".len() + mark.len();
            assert_eq!(starts, [first, first, second], "{source:?}");
        }
        assert_outline(
            "- 題\n\t- b\n\t\t- c\n",
            &[
                (0, "list", "- 題\n\t- b\n\t\t- c"),
                (1, "list-item", "- 題\n\t- b\n\t\t- c"),
                (2, "paragraph", "題"),
                (2, "list", "- b\n\t\t- c"),
                (3, "list-item", "- b\n\t\t- c"),
                (4, "paragraph", "b"),
                (4, "list", "- c"),
                (5, "list-item", "- c"),
                (6, "paragraph", "c"),
            ],
        );
        assert_outline(
            "- # a\n\n    - b\n",
            &[
                (0, "list", "- # a\n\n    - b"),
                (1, "list-item", "- # a\n\n    - b"),
                (2, "heading", "# a"),
                (2, "list", "- b"),
                (3, "list-item", "- b"),
                (4, "paragraph", "b"),
            ],
        );
        for source in [" - ", "  -\n", "   1.\n"] {
            let marker = source.trim_end_matches('\n').trim_start();
            assert_outline(source, &[(0, "list", marker), (1, "list-item", marker)]);
        }
    }

    #[test]
    fn blocks_in_an_item_indented_with_a_tab_start_at_their_own_text() {
        for (written, name) in [
            ("段落", "paragraph"),
            ("# 題", "heading"),
            ("題\n\t===", "heading"),
            ("> 引", "block-quote"),
            ("> [!NOTE]\n\t> 注", "alert"),
            ("***", "thematic-break"),
            ("|a|\n\t|-|\n\t|1|", "table"),
        ] {
            for newline in ["\n", "\r\n"] {
                let written = written.replace('\n', newline);
                let source = format!("- 甲{newline}{newline}\t{written}{newline}");
                let found = outline(&source).into_iter().filter(|block| block.0 == 2);
                assert_eq!(
                    found.collect::<Vec<_>>(),
                    [(2, "paragraph", "甲".to_owned()), (2, name, written)],
                    "{source:?}"
                );
            }
        }
    }

    #[test]
    fn wraps_each_run_of_text_written_directly_in_an_item() {
        assert_outline(
            "- 一\n  *二*  \n  # 題\n  \\*三\n  ***\n  `四`\n  - 五\n",
            &[
                (
                    0,
                    "list",
                    "- 一\n  *二*  \n  # 題\n  \\*三\n  ***\n  `四`\n  - 五",
                ),
                (
                    1,
                    "list-item",
                    "- 一\n  *二*  \n  # 題\n  \\*三\n  ***\n  `四`\n  - 五",
                ),
                (2, "paragraph", "一\n  *二*  "),
                (2, "heading", "# 題"),
                (2, "paragraph", "\\*三"),
                (2, "thematic-break", "***"),
                (2, "paragraph", "`四`"),
                (2, "list", "- 五"),
                (3, "list-item", "- 五"),
                (4, "paragraph", "五"),
            ],
        );
    }

    #[test]
    fn tight_and_loose_items_have_the_same_paragraphs() {
        let tight = outline("- [x] 甲  \n- \\*乙\n");
        let loose = outline("- [x] 甲  \n\n- \\*乙\n");
        assert_eq!(tight[1..], loose[1..]);
        assert_eq!(tight[2].2, "甲  ");
        assert_eq!(tight[4].2, "\\*乙");
    }

    #[test]
    fn a_blank_line_between_items_or_their_children_makes_a_list_loose() {
        for (source, expected) in [
            ("- a\n- b\n", vec![true]),
            ("- a\n- b\n\n\nc\n", vec![true]),
            ("- a\n\n- b\n", vec![false]),
            ("- a\r\n- b\r\n", vec![true]),
            ("- a\r\n\r\n- b\r\n", vec![false]),
            ("- a\n\n  b\n", vec![false]),
            ("- a\n  - b\n\n    c\n- d\n", vec![true, false]),
            ("- a\n  - b\n\n- c\n", vec![false, true]),
            ("- # a\n- # b\n", vec![true]),
            ("- # a\n\n- # b\n", vec![false]),
            ("-\n-\n", vec![true]),
            ("-\n\n-\n", vec![false]),
            ("> - # a\n>\n> - # b\n", vec![false]),
            ("- a\n  > b\n  >\n- c\n", vec![true]),
            ("- ```\n\n\n  ```\n- a\n", vec![true]),
            ("- ```\n\n- a\n", vec![true]),
            ("1. [r]: x\n\n   a\n", vec![false]),
            ("- # a\n\n\t- b\n", vec![false, true]),
            ("- # a\r\n\r\n\t- b\r\n", vec![false, true]),
            ("- a\n\n\t- # b\n\n\t- # c\n", vec![false, false]),
            ("- a\r\n\r\n\t- # b\r\n\r\n\t- # c\r\n", vec![false, false]),
            ("- a\n\t- # b\n\t- # c\n", vec![true, true]),
        ] {
            assert_eq!(lists_are_tight(source), expected, "{source:?}");
        }
    }

    #[test]
    fn keeps_whether_a_list_is_ordered_but_not_its_numbers() {
        let kinds = |source| -> Vec<_> {
            let blocks = parse(source).blocks().to_vec();
            blocks.into_iter().map(|block| block.kind).collect()
        };
        assert_eq!(kinds("1. a\n2. b\n"), kinds("7) a\n9) b\n"));
        let list = |ordered| BlockKind::List {
            ordered,
            tight: true,
        };
        assert_eq!(kinds("0. a\n")[0], list(true));
        assert_eq!(kinds("+ a\n")[0], list(false));
    }

    #[test]
    fn reads_the_check_mark_as_the_state_of_its_own_item() {
        for (source, expected) in [
            (
                "- [x] a\n- [ ] b\n- [X] c\n- d\n",
                vec![Some(true), Some(false), Some(true), None],
            ),
            ("- [x] a\n\n- b\n", vec![Some(true), None]),
            (
                "- [ ] a\n  - [x] b\n  - c\n",
                vec![Some(false), Some(true), None],
            ),
            ("- a\n\n  - [x] b\n", vec![None, Some(true)]),
            ("- [x]a\n", vec![None]),
        ] {
            assert_eq!(tasks(source), expected, "{source:?}");
        }
    }

    #[test]
    fn an_item_with_only_a_check_mark_has_no_paragraph() {
        for source in ["- [x]\n- [ ] \n", "- [x]\n\n- [ ] \n"] {
            let names: Vec<_> = outline(source).into_iter().map(|block| block.1).collect();
            assert_eq!(names, ["list", "list-item", "list-item"], "{source:?}");
            assert_eq!(tasks(source), [Some(true), Some(false)]);
        }
    }

    #[test]
    fn notes_only_headings_written_with_an_underline() {
        for (source, expected) in [
            ("# 題\n", None),
            ("  ## 題 ##\n", None),
            ("#\n===\n", None),
            ("#\t題\n", None),
            ("題\n===\n", Some("題\n===")),
            ("  題\n二行目\n  ---  \n", Some("題\n二行目\n  ---  ")),
            ("#題\n===\n", Some("#題\n===")),
            ("\\# 題\n---\n", Some("\\# 題\n---")),
            ("> 題\n> ---\n", Some("題\n> ---")),
            ("- 題\n  ===\n", Some("題\n  ===")),
            ("> # 題\n", None),
        ] {
            let file = parse(source);
            let found: Vec<_> = file
                .notes()
                .iter()
                .map(|note| {
                    assert_eq!(note.kind, SyntaxNoteKind::SetextHeading);
                    &source[note.source.start..note.source.end]
                })
                .collect();
            assert_eq!(found, Vec::from_iter(expected), "{source:?}");
        }
    }

    #[test]
    fn reads_the_five_kinds_of_alerts() {
        for (name, kind) in [
            ("NOTE", AlertKind::Note),
            ("TIP", AlertKind::Tip),
            ("IMPORTANT", AlertKind::Important),
            ("WARNING", AlertKind::Warning),
            ("CAUTION", AlertKind::Caution),
            ("note", AlertKind::Note),
        ] {
            let file = parse(&format!("> [!{name}]\n> 本文\n"));
            assert_eq!(file.blocks()[0].kind, BlockKind::Alert { kind });
            assert_eq!(file.blocks().len(), 2);
            assert!(file.notes().is_empty());
        }
    }

    #[test]
    fn notes_an_unknown_alert_only_when_it_is_the_whole_first_line() {
        for (source, expected) in [
            ("> [!注意]\n> 本文\n", Some("注意")),
            ("> [!Foo]  \r\n>\r\n> 本文\r\n", Some("Foo")),
            ("> [!FOO]", Some("FOO")),
            ("> > [!FOO]\n> > 本文\n", Some("FOO")),
            ("- > [!FOO]\n", Some("FOO")),
            ("> [!FOO] 本文\n", None),
            ("> 本文\n> [!FOO]\n", None),
            ("> 本文\n>\n> [!FOO]\n", None),
            ("> # 題\n>\n> [!FOO]\n", None),
            ("> - [!FOO]\n", None),
            ("> \\[!FOO]\n", None),
            ("> [!FOO\\]\n", None),
            ("> [!]\n", None),
            ("> [!a][b]\n", None),
            ("> [FOO]\n", None),
            ("[!FOO]\n", None),
        ] {
            let file = parse(source);
            let expected: Vec<_> = expected
                .map(|name| (name, format!("[!{name}]")))
                .into_iter()
                .collect();
            let found: Vec<_> = file
                .notes()
                .iter()
                .filter_map(|note| {
                    let SyntaxNoteKind::UnknownAlert { name } = &note.kind else {
                        return None;
                    };
                    let written = &source[note.source.start..note.source.end];
                    Some((name.as_str(), written.to_owned()))
                })
                .collect();
            assert_eq!(found, expected, "{source:?}");
        }
    }

    #[test]
    fn missing_cells_stay_inside_their_row() {
        assert_outline(
            "|a|b|\n|-|-|\n|1|\n二\n",
            &[
                (0, "table", "|a|b|\n|-|-|\n|1|\n二"),
                (1, "table-row", "|a|b|"),
                (2, "table-cell", "a"),
                (2, "table-cell", "b"),
                (1, "table-row", "|1|"),
                (2, "table-cell", "1"),
                (2, "table-cell", ""),
                (1, "table-row", "二"),
                (2, "table-cell", "二"),
                (2, "table-cell", ""),
            ],
        );
        let file = parse("|a|b|\n|-|-|\n|1|\n二\n");
        assert_eq!(file.blocks()[6].source, SourceSpan { start: 15, end: 15 });
    }

    #[test]
    fn the_origin_of_a_text_is_where_its_content_is_written() {
        assert_eq!(origins("段落\n"), [("paragraph", 0)]);
        assert_eq!(origins("#\n"), [("heading", 1)]);
        assert_eq!(origins("##   \n"), [("heading", 5)]);
        assert_eq!(origins("# 題\n"), [("heading", 2)]);
        assert_eq!(origins("  題\n  ===\n"), [("heading", 2)]);
        assert_eq!(
            origins("| a |  |\n|---|--|\n"),
            [("table-cell", 2), ("table-cell", 7)]
        );
        assert_eq!(origins("- [x] a\n"), [("paragraph", 6)]);
    }

    #[test]
    fn returns_the_inline_events_of_each_text_with_positions_in_the_file() {
        let source = "\u{FEFF}# *題*\n\n- [x] 甲\n  - 乙\n\n|a|b|\n|-|-|\n|1|\n";
        let mut draft = Draft::default();
        let texts = read(source, 3, &mut draft);
        let found: Vec<_> = texts
            .iter()
            .map(|text| {
                let written: Vec<_> = text
                    .events
                    .iter()
                    .map(|(_, span)| &source[span.start..span.end])
                    .collect();
                (draft.blocks[text.block.0].kind.name(), written)
            })
            .collect();
        assert_eq!(
            found,
            [
                ("heading", vec!["*題*", "題", "*題*"]),
                ("paragraph", vec!["甲"]),
                ("paragraph", vec!["乙"]),
                ("table-cell", vec!["a"]),
                ("table-cell", vec!["b"]),
                ("table-cell", vec!["1"]),
                ("table-cell", vec![]),
            ]
        );
        let with_text = draft.blocks.iter().filter(|block| block.text.is_some());
        assert_eq!(with_text.count(), texts.len());
    }

    #[test]
    fn reads_syntax_outside_the_supported_set_as_ordinary_text() {
        for source in [
            "$$\nx\n$$\n",
            "語\n: 定義\n",
            "{{#include a.md}}\n",
            "+++\na = 1\n+++\n",
        ] {
            assert_outline(source, &[(0, "paragraph", source.trim_end())]);
        }
    }

    #[test]
    fn blocks_that_hold_no_text_do_not_hide_the_text_around_them() {
        for (source, expected) in [
            ("前\n\n```\nx\n```\n\n後\n", vec!["前", "後"]),
            ("- 前\n  ```\n  x\n  ```\n  後\n", vec!["前", "後"]),
            ("- <div>\n  x\n  </div>\n\n  後\n", vec!["後"]),
            (
                "前[^1]\n\n[^1]: 注 *x*\n\n    - 項\n\n後\n",
                vec!["前[^1]", "注 *x*", "項", "後"],
            ),
        ] {
            let paragraphs: Vec<_> = outline(source)
                .into_iter()
                .filter_map(|(_, name, text)| (name == "paragraph").then_some(text))
                .collect();
            assert_eq!(paragraphs, expected, "{source:?}");
        }
    }

    #[test]
    fn a_code_block_has_its_language_and_content() {
        for (source, language, content) in [
            ("```rust\nfn a() {}\n```\n", Some("rust"), "fn a() {}\n"),
            ("~~~ \trust,ignore  題\n~~~", Some("rust,ignore"), ""),
            ("```\nx\n```\n", None, "x\n"),
            ("```  \n\nx\n\n", None, "\nx\n\n"),
            ("```\nx", None, "x"),
            ("  ```\n   x\n  ```\n", None, " x\n"),
            ("> - ```\n>   a\n>\n>     b\n>   ```\n", None, "a\n\n  b\n"),
            ("- 甲\n\n\t```\n\tx\n\t\ty\n\t```\n", None, "x\n\ty\n"),
            (
                "```\n*a* [b][c] \\* &amp;\n```\n",
                None,
                "*a* [b][c] \\* &amp;\n",
            ),
            ("    a\n\n      b\n\n後\n", None, "a\n\n  b\n"),
            ("-\t\ta\n", None, "  a\n"),
        ] {
            for newline in ["\n", "\r\n"] {
                let source = source.replace('\n', newline);
                let file = parse(&source);
                let found = file.blocks().iter().find(|b| b.kind.name() == "code-block");
                let expected = BlockKind::CodeBlock {
                    language: language.map(str::to_owned),
                    content: content.to_owned(),
                };
                let found = found.expect(&source);
                assert_eq!(found.kind, expected, "{source:?}");
                assert_eq!(found.text, None);
            }
        }
    }

    #[test]
    fn an_html_block_keeps_the_written_string() {
        for (source, content) in [
            (
                "<div class=\"a\">\n*x* &amp;\n</div>\n\n後\n",
                "<div class=\"a\">\n*x* &amp;\n</div>\n",
            ),
            ("<!-- 甲\n\n乙 -->\n後\n", "<!-- 甲\n\n乙 -->\n"),
            ("> <div>\n>   x\n> </div>\n", "<div>\n  x\n</div>\n"),
            ("- <div>\n  x\n  </div>", "<div>\nx\n</div>"),
        ] {
            for newline in ["\n", "\r\n"] {
                let source = source.replace('\n', newline);
                let file = parse(&source);
                let found = file.blocks().iter().find(|b| b.kind.name() == "html-block");
                let expected = BlockKind::HtmlBlock {
                    content: content.to_owned(),
                };
                let found = found.expect(&source);
                assert_eq!(found.kind, expected, "{source:?}");
                assert_eq!(found.text, None);
            }
        }
    }

    #[test]
    fn ranges_of_code_and_html_end_with_their_last_line() {
        assert_outline(
            "```\nx\n```  \n\n    a\n\n    b  \n\n\n<div>\n\n<!--\n\n",
            &[
                (0, "code-block", "```\nx\n```  "),
                (0, "code-block", "a\n\n    b  "),
                (0, "html-block", "<div>"),
                (0, "html-block", "<!--\n"),
            ],
        );
        assert_outline("```\nx\n\n\n", &[(0, "code-block", "```\nx\n\n")]);
        for newline in ["\n", "\r\n"] {
            let source = format!("- <div>{newline}   {newline}- 甲{newline}");
            assert_eq!(outline(&source)[2].2, "<div>", "{source:?}");
            assert_eq!(lists_are_tight(&source), [false], "{source:?}");
        }
    }

    #[test]
    fn notes_only_code_written_with_indentation() {
        for (source, expected) in [
            ("```\nx\n```\n", None),
            ("- ```\n  x\n  ```\n", None),
            ("    a\n    b\n", Some("a\n    b")),
            ("- 甲\n\n\t\tx\n", Some("x")),
        ] {
            let file = parse(source);
            let found: Vec<_> = file
                .notes()
                .iter()
                .map(|note| {
                    assert_eq!(note.kind, SyntaxNoteKind::IndentedCode);
                    &source[note.source.start..note.source.end]
                })
                .collect();
            assert_eq!(found, Vec::from_iter(expected), "{source:?}");
        }
    }

    #[test]
    fn a_footnote_holds_the_blocks_of_its_body() {
        assert_outline(
            "甲[^注]\n\n[^注]: 一\n二\n\n    三\n\n    - 四\n\n\n後\n",
            &[
                (0, "paragraph", "甲[^注]"),
                (0, "footnote", "[^注]: 一\n二\n\n    三\n\n    - 四"),
                (1, "paragraph", "一\n二"),
                (1, "paragraph", "三"),
                (1, "list", "- 四"),
                (2, "list-item", "- 四"),
                (3, "paragraph", "四"),
                (0, "paragraph", "後"),
            ],
        );
        assert_outline(
            "> [^a]: 一\n>\n>     ```\n>     x\n>     ```\n>\n> 後\n",
            &[
                (
                    0,
                    "block-quote",
                    "> [^a]: 一\n>\n>     ```\n>     x\n>     ```\n>\n> 後",
                ),
                (1, "footnote", "[^a]: 一\n>\n>     ```\n>     x\n>     ```"),
                (2, "paragraph", "一"),
                (2, "code-block", "```\n>     x\n>     ```"),
                (1, "paragraph", "後"),
            ],
        );
        assert_outline(
            "[^a]:\n\n[^b]: [r]: x\n\n[^c]: ```\n\n\n",
            &[
                (0, "footnote", "[^a]:"),
                (0, "footnote", "[^b]: [r]: x"),
                (0, "footnote", "[^c]: ```\n\n"),
                (1, "code-block", "```\n\n"),
            ],
        );
    }

    #[test]
    fn a_footnote_has_the_label_written_in_the_source() {
        let labels: Vec<_> = parse("[^Note 1]: 一\n[^注]: 二\n[^注]: 三\n")
            .blocks()
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Footnote { label } => Some(label.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(labels, ["Note 1", "注", "注"]);
    }

    fn definitions(source: &str) -> Vec<(String, String, Option<String>, String)> {
        parse(source)
            .link_definitions()
            .iter()
            .map(|definition| {
                let SourceSpan { start, end } = definition.source;
                (
                    definition.label.clone(),
                    definition.destination.clone(),
                    definition.title.clone(),
                    source[start..end].to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn keeps_link_definitions_in_written_order() {
        for newline in ["\n", "\r\n"] {
            let written = |text: &str| -> String { text.replace('\n', newline) };
            let source = written(
                "  [Zeta]: z.md  \n[甲]: <a b> \"題\"\n\n> - [m]: m '一\n>   二' \n\n[^1]: [注]: &amp;\\*\n\n[b]:\n  b",
            );
            let expected = [
                ("Zeta", "z.md", None, "[Zeta]: z.md  "),
                ("甲", "a b", Some("題"), "[甲]: <a b> \"題\""),
                ("m", "m", Some("一\n二"), "[m]: m '一\n>   二' "),
                ("注", "&*", None, "[注]: &amp;\\*"),
                ("b", "b", None, "[b]:\n  b"),
            ];
            let expected: Vec<_> = expected
                .into_iter()
                .map(|(label, destination, title, text)| {
                    let title = title.map(str::to_owned);
                    (
                        label.to_owned(),
                        destination.to_owned(),
                        title,
                        written(text),
                    )
                })
                .collect();
            assert_eq!(definitions(&source), expected, "{source:?}");
        }
    }

    #[test]
    fn keeps_only_the_first_of_definitions_with_the_same_label() {
        let found = definitions("[Foo]: 1\n[foo]: 2\n[bar]: 3\n[FOO]: 4\n");
        let found: Vec<_> = found.iter().map(|d| (&*d.0, &*d.1)).collect();
        assert_eq!(found, [("Foo", "1"), ("bar", "3")]);
    }

    #[test]
    fn positions_of_definitions_and_notes_count_from_the_head_of_the_file() {
        let source = "\u{FEFF}[a][b]\n\n[c]: d\n";
        let mut draft = Draft::default();
        read(source, 3, &mut draft);
        assert_eq!(
            draft.link_definitions[0].source,
            SourceSpan { start: 11, end: 17 }
        );
        assert_eq!(
            draft.blocks[0].notes[0].source,
            SourceSpan { start: 3, end: 9 }
        );
    }

    /// 定義のない参照リンクの名前と、ソースの切り出し。
    fn undefined(source: &str) -> Vec<(String, String)> {
        parse(source)
            .notes()
            .iter()
            .filter_map(|note| match &note.kind {
                SyntaxNoteKind::UndefinedLinkReference { label } => {
                    let written = &source[note.source.start..note.source.end];
                    Some((label.clone(), written.to_owned()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn notes_references_without_a_definition_only_when_they_have_a_second_bracket() {
        for (source, expected) in [
            ("[文字][名前]\n", vec![("名前", "[文字][名前]")]),
            ("[文字][]\n", vec![("文字", "[文字][]")]),
            (
                "[a\n b][] [a][c  d]\n",
                vec![("a b", "[a\n b][]"), ("c d", "[a][c  d]")],
            ),
            ("![図][名前]\n", vec![("名前", "![図][名前]")]),
            ("[x [a][b]](u)\n", vec![("b", "[a][b]")]),
            ("[a][b][c]\n", vec![("b", "[a][b]"), ("c", "[b][c]")]),
            ("|a|\n|-|\n|[a][b\\|c]|\n", vec![("b|c", "[a][b\\|c]")]),
            ("[文字]\n", vec![]),
            ("[a] [b] [a](u)[]\n", vec![]),
            ("[a][r] [r][] [r]\n\n[R]: x\n", vec![]),
            ("\\[a][b] [a\\][b]\n", vec![]),
            ("[a]\\[b] [a]\\[] [c][a]\\[b]\n", vec![("a", "[c][a]")]),
            (
                "`[a][b]` <!-- [a][b] -->\n\n```\n[a][b]\n```\n\n    [a][b]\n",
                vec![],
            ),
            ("<div>\n[a][b]\n</div>\n", vec![]),
        ] {
            let found = undefined(source);
            let found: Vec<_> = found.iter().map(|(l, w)| (&**l, &**w)).collect();
            assert_eq!(found, expected, "{source:?}");
        }
    }

    #[test]
    fn a_bracket_followed_by_a_footnote_reference_is_not_a_link_reference() {
        for source in [
            "[a][^b]\n\n[^b]: 注\n",
            "[a][^b]\n",
            "[^a]\n",
            "[^a][]\n",
            "[^a][^b]\n\n[^a]: 注\n",
        ] {
            assert!(undefined(source).is_empty(), "{source:?}");
        }
        assert_eq!(
            undefined("[^a][b]\n\n[^a]: 注\n"),
            [("b".to_owned(), "[^a][b]".to_owned())]
        );
    }

    #[test]
    fn a_second_bracket_that_belongs_to_a_link_or_code_is_not_an_undefined_reference() {
        for source in [
            "[1][文字](u)\n",
            "[1][`文字`](u)\n",
            "[1][\\[文字\\]](u)\n",
            "[1][](u)\n",
            "[1][文字][r]\n\n[r]: x\n",
            "[1][a`]`\n",
            "[1][a<b c=\"]\">\n",
        ] {
            assert_eq!(undefined(source), [], "{source:?}");
        }
    }

    #[test]
    fn an_undefined_reference_belongs_to_the_block_that_holds_it() {
        let source = "# [a][1]\n\n- [ ] [a][2]\n  - [a][3]\n\n> [a][4]\n\n[^x]: [a][5]\n\n[a][6]\n===\n\n|[a][7]|b|\n|-|-|\n|b|[a][8]|\n";
        let mut draft = Draft::default();
        read(source, 0, &mut draft);
        let mut found = Vec::new();
        for block in &draft.blocks {
            for note in &block.notes {
                if let SyntaxNoteKind::UndefinedLinkReference { label } = &note.kind {
                    assert!(block.text.is_some());
                    assert!(block.source.start <= note.source.start);
                    assert!(note.source.end <= block.source.end);
                    found.push(label.as_str());
                }
            }
        }
        found.sort_unstable();
        assert_eq!(found, ["1", "2", "3", "4", "5", "6", "7", "8"]);
    }

    #[test]
    fn deep_nesting_followed_by_many_blank_lines_is_read_without_recursion() {
        const DEPTH: usize = 20_000;
        for mark in ["- ", "> "] {
            let source = format!("{}a{}", mark.repeat(DEPTH), "\n".repeat(200_000));
            let file = parse(&source);
            assert!(file.blocks().len() > DEPTH);
            assert!(
                file.blocks()
                    .iter()
                    .all(|block| { block.source.end == mark.len() * DEPTH + 1 })
            );
        }
    }
}
