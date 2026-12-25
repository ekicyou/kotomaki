//! ブロックの読み取り：パーサーのイベントから、入れ子のあるブロックの下書きを作る。

use pulldown_cmark::{BlockQuoteKind, Event, Options, Parser, Tag, TagEnd};

use super::{Draft, DraftBlock, DraftId, DraftText};
use crate::model::{AlertKind, BlockKind, SourceSpan, SyntaxNote, SyntaxNoteKind};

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
/// ブロックの範囲は、最後の行の改行と、後ろの空行を含まない。行末の空白は含む。
pub(super) fn read<'a>(source: &'a str, start: usize, draft: &mut Draft) -> Vec<InlineEvents<'a>> {
    let mut reader = Reader {
        source,
        draft,
        open: Vec::new(),
        skipping: 0,
        texts: Vec::new(),
    };
    for (event, range) in Parser::new_ext(&source[start..], OPTIONS).into_offset_iter() {
        let span = SourceSpan {
            start: start + range.start,
            end: start + range.end,
        };
        reader.event(event, span);
    }
    reader.texts
}

struct Reader<'a, 'd> {
    source: &'a str,
    draft: &'d mut Draft,
    /// 読んでいる途中のブロック。外側から。
    open: Vec<OpenBlock<'a>>,
    /// 読み飛ばしている要素の入れ子の深さ。0 なら読み飛ばしていない。
    skipping: usize,
    texts: Vec<InlineEvents<'a>>,
}

struct OpenBlock<'a> {
    kind: BlockKind,
    /// パーサーが返した範囲。後ろの改行と空行を含む。
    parsed: SourceSpan,
    /// リスト項目に直に書いた文字を包む段落。パーサーのイベントには始めも終わりもない。
    implicit: bool,
    children: Vec<DraftId>,
    last_child: Option<ChildEnd>,
    events: Vec<(Event<'a>, SourceSpan)>,
}

#[derive(Clone, Copy)]
struct ChildEnd {
    /// パーサーが返した範囲の終わり。
    parsed: usize,
    /// 後ろの改行と空行を除いた範囲の終わり。
    trimmed: usize,
}

enum Role {
    Block(BlockKind),
    Skipped,
    Inline,
}

impl<'a> Reader<'a, '_> {
    fn event(&mut self, event: Event<'a>, mut span: SourceSpan) {
        if self.skipping > 0 {
            match event {
                Event::Start(_) => self.skipping += 1,
                Event::End(_) => self.skipping -= 1,
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => match role(&tag) {
                Role::Block(kind) => {
                    if matches!(kind, BlockKind::List { .. } | BlockKind::ListItem { .. }) {
                        span.start = marker_start(self.source, span);
                    }
                    self.before_block(span);
                    // 項目の中の段落を、パーサーはゆるいリストでだけ返す。リンクの定義の後ろの空行は、これで分かる。
                    if kind == BlockKind::Paragraph {
                        self.loosen_list();
                    }
                    self.open(kind, span, false);
                }
                Role::Skipped => {
                    self.before_block(span);
                    self.skipping = 1;
                    let trimmed = if tag.to_end() == TagEnd::FootnoteDefinition {
                        trim_blank_lines(self.source, span).unwrap_or(span.start)
                    } else {
                        trim_last_newline(self.source, span)
                    };
                    self.child_ended(span.end, trimmed);
                }
                Role::Inline => self.inline(Event::Start(tag), span),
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
            _ => self.inline(event, span),
        }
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
            _ => {}
        }
        self.open.push(OpenBlock {
            kind,
            parsed: span,
            implicit,
            children: Vec::new(),
            last_child: None,
            events: Vec::new(),
        });
    }

    fn inline(&mut self, event: Event<'a>, span: SourceSpan) {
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
            end: self.trimmed_end(&block),
        };
        let written = &self.source[source.start..source.end];
        let mut notes = Vec::new();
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
            BlockKind::List { .. } | BlockKind::ListItem { .. } => {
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

fn role(tag: &Tag<'_>) -> Role {
    Role::Block(match tag {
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
        tag if is_inline(tag.to_end()) => return Role::Inline,
        _ => return Role::Skipped,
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
                .map(|note| {
                    let SyntaxNoteKind::UnknownAlert { name } = &note.kind else {
                        panic!("{:?}", note.kind);
                    };
                    let written = &source[note.source.start..note.source.end];
                    (name.as_str(), written.to_owned())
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
    fn text_around_code_html_and_footnotes_is_still_read() {
        for (source, expected) in [
            ("前\n\n```\nx\n```\n\n後\n", vec!["前", "後"]),
            ("- 前\n  ```\n  x\n  ```\n  後\n", vec!["前", "後"]),
            ("- <div>\n  x\n  </div>\n\n  後\n", vec!["後"]),
            (
                "前[^1]\n\n[^1]: 注 *x*\n\n    - 項\n\n後\n",
                vec!["前[^1]", "後"],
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
