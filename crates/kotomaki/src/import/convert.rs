//! 本文の行から、段落と指定と報告を作る。

use std::collections::BTreeMap;
use std::ops::Range;

use kotomaki_core::report::{ProjectPath, Report};
use kotomaki_rules::model::{AttributeName, ContentItem, Instruction};
use serde::Serialize;

use super::codes::{
    Kind, NO_TARGET, Outcome, RUBY, UNCLOSED_MARK, UNKNOWN_GAIJI, UNKNOWN_NOTE, UNPAIRED_NOTE,
    UNSUPPORTED_NOTE,
};
use super::decode::Source;
use super::notes::{Form, Note, PairKey, Style, Target};
use super::parts::is_blank;
use super::scan::{Cell, CharClass, Event, EventKind, scan};

/// 注記を扱い方ごとに数えた数。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct Counts {
    pub(crate) converted: usize,
    pub(crate) kept_as_info: usize,
    pub(crate) reported_only: usize,
}

/// 本文を変換した結果。
#[derive(Debug, Default)]
pub(super) struct Work {
    pub(super) paragraphs: Vec<Paragraph>,
    /// 元のファイルで注記が現れる順に並ぶ。
    pub(super) marks: Vec<Mark>,
    pub(super) reports: Vec<Report>,
    pub(super) counts: Counts,
}

/// 本文の段落か見出し。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Paragraph {
    /// 見出しのレベル。段落は 0。
    pub(super) level: u8,
    pub(super) text: String,
    /// 直前の段落とのあいだにある空行の数。最初の段落では 0。
    pub(super) blanks_before: usize,
}

/// 本文に付ける指定か情報。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Mark {
    /// 元のファイルでの注記の始まりの、文字の番号。囲む形では開始の注記。
    pub(super) source: usize,
    /// 対象の段落の番号。
    pub(super) paragraph: usize,
    /// 対象の、段落の中の文字の番号の範囲。
    pub(super) chars: Range<usize>,
    /// 段落の全体に付けるか。
    pub(super) whole: bool,
    /// 定義名の種類。
    pub(super) kind: &'static str,
    pub(super) items: Vec<ContentItem>,
}

/// 本文を、段落と指定と報告に変える。`body` は行の番号の範囲。
pub(super) fn convert(source: &Source, body: Range<usize>, path: &ProjectPath) -> Work {
    let mut converter = Converter::new(source, path);
    for line in &source.lines()[body] {
        converter.line(line.clone());
    }
    converter.finish()
}

/// 情報として残すルビか注記。
struct Info {
    /// 元のファイルでの、文字の番号の範囲。
    source: Range<usize>,
    /// 付ける段落の番号。まだない段落のときは、次の段落を指す。
    paragraph: usize,
    /// 付ける文字の、段落の中の番号の範囲。
    chars: Range<usize>,
    /// 定義名の種類。情報の名前は `aozora_` を付けたものになる。
    kind: &'static str,
    /// 警告の種別と理由。
    warning: Option<(Kind, &'static str)>,
}

/// 段落の番号ごとの、段落の全体に付ける行の注記。まだない段落に付けるものは、その段落を待つ。
/// それぞれの [`Info`] は、段落がないまま終わったときに残す。
type LineNotes = BTreeMap<usize, Vec<(Vec<Style>, Info)>>;

/// 段落に、同じ種類の指定を付ける行の注記があるか。
fn has_line_style(line_notes: &LineNotes, paragraph: usize, style: &Style) -> bool {
    line_notes
        .get(&paragraph)
        .into_iter()
        .flatten()
        .any(|(styles, _)| styles.iter().any(|line| line.key() == style.key()))
}

/// 開いている範囲。
struct Span {
    /// 段落の範囲か。
    block: bool,
    key: PairKey,
    /// 範囲の始まりの、段落の中の文字の番号。段落は `note` と同じ。
    start: usize,
    /// 始まりの行の、開始の注記の前に文字があるか。
    after_text: bool,
    /// 付ける指定。見出しでは空。
    styles: Vec<Style>,
    /// 別の字下げが始まって、この範囲の字下げだけが終わる、段落の番号と文字の番号。
    indent_end: Option<(usize, usize)>,
    /// 閉じて変換できなかったときに残す、開始の注記。
    note: Info,
}

/// 読んでいる行。
struct Row<'a> {
    /// 行の頭の、元のファイルでの文字の番号。
    start: usize,
    /// 行の段落の番号。注記だけの行では、次の段落の番号。
    paragraph: usize,
    /// 段落の文字。注記だけの行では空。
    cells: &'a [Cell],
    /// 行の中の順に並ぶ。
    rubies: Vec<Ruby>,
}

/// 行の中のルビ。
struct Ruby {
    /// 行の中での、ルビの終わりの文字の番号。
    end: usize,
    /// ルビを付ける文字の範囲。付けられないときは、情報を付ける文字の範囲。
    chars: Range<usize>,
    /// 付けられない理由。
    problem: Option<&'static str>,
}

/// 注記が引用した文字列を、本文と同じように置き換えた文字。
fn quoted_cells(event: &Event, quotation: &str) -> Vec<Cell> {
    let quotation: Vec<char> = quotation.chars().collect();
    scan(&quotation, event.in_accent).cells
}

fn text_of(cells: &[Cell]) -> String {
    cells.iter().map(|cell| cell.c).collect()
}

fn text_in(text: &str, chars: Range<usize>) -> String {
    text.chars().skip(chars.start).take(chars.len()).collect()
}

/// 前後の空白を除いた段落の文字が、すべて `chars` にあるか。
fn is_whole_range(text: &str, chars: Range<usize>) -> bool {
    !text.trim().is_empty()
        && text.chars().take(chars.start).all(char::is_whitespace)
        && text.chars().skip(chars.end).all(char::is_whitespace)
}

fn is_indent(style: &Style) -> bool {
    matches!(style, Style::Indent { .. })
}

fn is_break(style: &Style) -> bool {
    matches!(style, Style::Break(_))
}

/// 1つの注記に並ぶ指定をまとめた、定義名の種類と注釈内容。
fn combine(styles: &[Style]) -> (&'static str, Vec<ContentItem>) {
    let mut items = Vec::new();
    let mut classes = Vec::new();
    for item in styles.iter().flat_map(|style| style.items()) {
        if let ContentItem::Instruction {
            instruction: Instruction::Class(names),
            ..
        } = item
        {
            for name in names {
                if !classes.contains(&name) {
                    classes.push(name);
                }
            }
        } else if !items.contains(&item) {
            items.push(item);
        }
    }
    if !classes.is_empty() {
        items.push(ContentItem::Instruction {
            instruction: Instruction::Class(classes),
            target: None,
        });
    }
    (styles[0].kind(), items)
}

impl Row<'_> {
    /// 注記が引用した文字列の、注記より前で最も近い一致。
    fn quoted(&self, event: &Event, quotation: &str) -> Option<Range<usize>> {
        let quotation = quoted_cells(event, quotation);
        // 読みの中の注記が引用するのは読みなので、本文からは探さない。
        if event.in_reading || quotation.is_empty() {
            return None;
        }
        let start = self.cells[..event.at.min(self.cells.len())]
            .windows(quotation.len())
            .rposition(|cells| {
                let chars = cells.iter().map(|cell| cell.c);
                chars.eq(quotation.iter().map(|cell| cell.c))
            })?;
        Some(start..start + quotation.len())
    }

    /// 注記が引用した文字列が、前後の空白を除いて、注記より前にある行の全体と同じか。
    fn is_whole(&self, event: &Event, quotation: &str) -> bool {
        let quotation = text_of(&quoted_cells(event, quotation));
        let (before, after) = self.cells.split_at(event.at.min(self.cells.len()));
        !event.in_reading
            && !quotation.trim().is_empty()
            && quotation.trim() == text_of(before).trim()
            && text_of(after).trim().is_empty()
    }

    /// 情報だけを残す注記の対象の文字。
    fn target(&self, event: &Event, target: Option<&Target>) -> Option<Range<usize>> {
        match target? {
            Target::Quoted(quotation) => self.quoted(event, quotation),
            Target::Ruby if event.in_reading => None,
            Target::Ruby => {
                let ruby = self.rubies[..self.ruby_index(event)].last()?;
                Some(ruby.chars.clone())
            }
        }
    }

    /// 注記のすぐ前の文字。段落の頭ではすぐ後ろの文字、注記だけの行では次の段落の最初の文字。
    fn neighbor(&self, event: &Event) -> Range<usize> {
        let start = event.at.min(self.cells.len()).saturating_sub(1);
        start..start + 1
    }

    /// 出現の後ろで最も早く終わるルビの、`rubies` の中の番号。ルビか読みの中の出現では、そのルビを指す。
    fn ruby_index(&self, event: &Event) -> usize {
        self.rubies
            .partition_point(|ruby| ruby.end < event.source.end)
    }

    /// 行の中のルビの範囲を決める。
    fn find_rubies(&self, events: &[Event]) -> Vec<Ruby> {
        let mut rubies = Vec::new();
        let mut previous = 0;
        let mut bar = None;
        let mut group = None;
        for event in events {
            let at = event.at.min(self.cells.len());
            let reading = match &event.kind {
                EventKind::Bar => {
                    bar = Some(at);
                    continue;
                }
                EventKind::AccentGroup { from } => {
                    group = Some(*from..at);
                    continue;
                }
                EventKind::Ruby { reading } => reading,
                _ => continue,
            };
            let before = &self.cells[previous..at];
            let marked = bar.take().or_else(|| {
                let group = group.take().filter(|group| group.end == at)?;
                Some(group.start.max(previous))
            });
            let last = before.last();
            let start = marked.unwrap_or_else(|| {
                let same = |cell: &&Cell| {
                    cell.class != CharClass::Other && last.is_some_and(|c| c.class == cell.class)
                };
                at - before.iter().rev().take_while(same).count()
            });
            let after_symbol = marked.is_none() && last.is_some_and(|cell| !cell.c.is_whitespace());
            let problem = if reading.is_empty() {
                Some("読みがありません")
            } else if reading.contains('|') {
                Some("読みに、注釈で書けない `|` があります")
            } else if start < at {
                None
            } else if after_symbol {
                Some("前の文字が記号か数字なので、付ける範囲が決まりません")
            } else {
                Some("付ける文字がありません")
            };
            rubies.push(Ruby {
                end: event.source.end,
                chars: if start < at {
                    start..at
                } else {
                    self.neighbor(event)
                },
                problem,
            });
            previous = at;
        }
        rubies
    }
}

/// 行をまたいで持つ状態。
struct Converter<'a> {
    source: &'a Source,
    path: &'a ProjectPath,
    work: Work,
    /// 直前の段落の後ろにたまった空行の数。
    blanks: usize,
    infos: Vec<Info>,
    /// 開いた順に並ぶ。
    spans: Vec<Span>,
    line_notes: LineNotes,
}

impl<'a> Converter<'a> {
    fn new(source: &'a Source, path: &'a ProjectPath) -> Self {
        Self {
            source,
            path,
            work: Work::default(),
            blanks: 0,
            infos: Vec::new(),
            spans: Vec::new(),
            line_notes: LineNotes::new(),
        }
    }

    /// 1行を読む。`range` は、元のファイルでの文字の番号の範囲。
    fn line(&mut self, range: Range<usize>) {
        let line = scan(&self.source.chars[range.clone()], false);
        let text = text_of(&line.cells);
        let mut row = Row {
            start: range.start,
            paragraph: self.work.paragraphs.len(),
            cells: &[],
            rubies: Vec::new(),
        };
        if !is_blank(&text) {
            row.cells = &line.cells;
            let blanks = std::mem::take(&mut self.blanks);
            let is_first = self.work.paragraphs.is_empty();
            self.work.paragraphs.push(Paragraph {
                level: 0,
                text,
                blanks_before: if is_first { 0 } else { blanks },
            });
        } else if line.events.is_empty() {
            self.blanks += 1;
        }
        row.rubies = row.find_rubies(&line.events);
        for event in &line.events {
            self.event(&row, event);
        }
    }

    /// ルビと注記の出現を1つ処理し、変換した、情報、報告だけ、のどれか1つにする。
    fn event(&mut self, row: &Row, event: &Event) {
        let source = row.start + event.source.start..row.start + event.source.end;
        let ruby = row.ruby_index(event);
        let mut chars = if event.in_reading || matches!(event.kind, EventKind::Ruby { .. }) {
            row.rubies[ruby].chars.clone()
        } else {
            row.neighbor(event)
        };
        let mut kind = "note";
        let mut warning = None;
        let mut opened = None;
        match &event.kind {
            EventKind::Bar | EventKind::AccentGroup { .. } => return,
            EventKind::Gaiji { known: true } => {
                self.work.counts.converted += 1;
                return;
            }
            EventKind::Unclosed => {
                self.report(
                    source,
                    (UNCLOSED_MARK, "閉じる記号がありません"),
                    Outcome::Text,
                );
                self.work.counts.reported_only += 1;
                return;
            }
            EventKind::Gaiji { known: false } => {
                if !event.in_reading {
                    chars = event.at..event.at + 1;
                }
                warning = Some((UNKNOWN_GAIJI, "文字が決まりません"));
            }
            EventKind::Note(Note::Apply {
                form: Form::Quoted(quotation),
                styles,
            }) => {
                if let Some(chars) = row.quoted(event, quotation) {
                    let (kind, items) = combine(styles);
                    self.work.marks.push(Mark {
                        source: source.start,
                        paragraph: row.paragraph,
                        chars,
                        whole: false,
                        kind,
                        items,
                    });
                    self.work.counts.converted += 1;
                    return;
                }
                warning = Some((
                    NO_TARGET,
                    "引用した文字列が、同じ行の前の部分に見つかりません",
                ));
            }
            EventKind::Note(Note::Heading {
                form: Form::Quoted(quotation),
                level,
            }) => {
                let reason = if !row.is_whole(event, quotation) {
                    "引用した文字列が、行の文字の全体と一致しません"
                } else if self.work.paragraphs[row.paragraph].level > 0 {
                    "この行は、前の注記で見出しになっています"
                } else {
                    self.work.paragraphs[row.paragraph].level = *level;
                    self.work.counts.converted += 1;
                    return;
                };
                warning = Some((NO_TARGET, reason));
            }
            EventKind::Note(Note::Apply { .. } | Note::Heading { .. } | Note::Close { .. })
                if event.in_reading =>
            {
                warning = Some((NO_TARGET, "ルビの読みの中の注記は、本文に付けられません"));
            }
            EventKind::Note(Note::Apply {
                form: Form::Line,
                styles,
            }) => {
                let at = event.at.min(row.cells.len());
                let (before, after) = row.cells.split_at(at);
                let at_head = is_blank(&text_of(before));
                let at_end = is_blank(&text_of(after));
                let paragraph = if at_head && !at_end {
                    Some(row.paragraph)
                } else if styles.iter().all(is_break) {
                    Some(row.paragraph + usize::from(!at_head))
                } else {
                    None
                };
                let is_bottom = styles.iter().all(|style| matches!(style, Style::Bottom(_)));
                let reason = if let Some(paragraph) = paragraph {
                    if !styles.iter().any(|style| {
                        !is_break(style) && has_line_style(&self.line_notes, paragraph, style)
                    }) {
                        let note = Info {
                            source,
                            paragraph: row.paragraph,
                            chars,
                            kind,
                            warning: Some((NO_TARGET, "後ろに段落も見出しもありません")),
                        };
                        let notes = self.line_notes.entry(paragraph).or_default();
                        notes.push((styles.clone(), note));
                        return;
                    }
                    "この行には、前の注記で字下げか地付きが付いています"
                } else if at_head {
                    "注記だけの行なので、付ける段落が決まりません"
                } else if !is_bottom {
                    "行の途中にあるので、付ける段落が決まりません"
                } else if at_end {
                    "注記の後ろに、付ける文字がありません"
                } else {
                    let (kind, items) = combine(styles);
                    self.work.marks.push(Mark {
                        source: source.start,
                        paragraph: row.paragraph,
                        chars: at..row.cells.len(),
                        whole: false,
                        kind,
                        items,
                    });
                    self.work.counts.converted += 1;
                    return;
                };
                warning = Some((NO_TARGET, reason));
            }
            EventKind::Note(Note::Apply { form, styles }) => {
                let block = *form == Form::OpenBlock;
                let key = styles[0].key();
                if let Some(indent) = styles.iter().find(|style| is_indent(style)) {
                    self.end_indent(indent.key(), row, event.at);
                }
                opened = Some((block, key, styles.clone()));
            }
            EventKind::Note(Note::Heading { form, level }) => {
                let block = *form == Form::OpenBlock;
                opened = Some((block, PairKey::Heading(*level), Vec::new()));
            }
            EventKind::Note(Note::Close { block, key }) => {
                warning = match self.take_span(*block, *key) {
                    Some(span) => self.close(span, row, event.at),
                    None => Some((UNPAIRED_NOTE, "対応する開始の注記がありません")),
                };
                if warning.is_none() {
                    self.work.counts.converted += 1;
                    return;
                }
            }
            // 警告なしで情報に残すのは、この注記だけである。
            EventKind::Note(Note::Remark { target }) => {
                kind = "remark";
                chars = row.target(event, target.as_ref()).unwrap_or(chars);
            }
            EventKind::Note(Note::Unsupported { target, reason }) => {
                warning = Some((UNSUPPORTED_NOTE, *reason));
                chars = row.target(event, target.as_ref()).unwrap_or(chars);
            }
            EventKind::Note(Note::EndOfBody) => {
                warning = Some((
                    UNSUPPORTED_NOTE,
                    "1行に単独で書かれていないので、本文の終わりにできません",
                ));
            }
            EventKind::Note(Note::Unknown) => {
                warning = Some((UNKNOWN_NOTE, "書式を読めません"));
            }
            EventKind::Ruby { reading } => {
                let Some(reason) = row.rubies[ruby].problem else {
                    self.work.marks.push(Mark {
                        source: source.start,
                        paragraph: row.paragraph,
                        chars,
                        whole: false,
                        kind: "ruby",
                        items: vec![ContentItem::Instruction {
                            instruction: Instruction::Ruby(Some(vec![reading.clone()])),
                            target: None,
                        }],
                    });
                    self.work.counts.converted += 1;
                    return;
                };
                warning = Some((RUBY, reason));
            }
        }
        let note = Info {
            source,
            paragraph: row.paragraph,
            chars,
            kind,
            warning,
        };
        match opened {
            Some((block, key, styles)) => {
                let start = event.at.min(row.cells.len());
                self.spans.push(Span {
                    block,
                    key,
                    start,
                    after_text: !is_blank(&text_of(&row.cells[..start])),
                    styles,
                    indent_end: None,
                    note,
                });
            }
            None => self.infos.push(note),
        }
    }

    /// 最後に開いた、形と鍵が同じ範囲を取り出す。
    fn take_span(&mut self, block: bool, key: PairKey) -> Option<Span> {
        let index = self
            .spans
            .iter()
            .rposition(|span| span.block == block && span.key == key)?;
        Some(self.spans.remove(index))
    }

    /// 開いている字下げを `row` の `at` の手前で終わらせる。`key` は字下げの鍵。
    /// 字下げがほかの指定の後ろに並ぶ範囲では、字下げだけを終わらせる。
    fn end_indent(&mut self, key: PairKey, row: &Row, at: usize) {
        if let Some(span) = self.take_span(true, key) {
            self.close(span, row, at);
        }
        for span in &mut self.spans {
            if span.styles.iter().any(is_indent) {
                span.indent_end
                    .get_or_insert((row.paragraph, at.min(row.cells.len())));
            }
        }
    }

    /// 範囲を `row` の `at` の手前で閉じて、指定か見出しにし、開始の注記を数える。
    /// できないときは、開始の注記を情報に回して、終了の注記にも当てはまる警告を返す。
    fn close(&mut self, span: Span, row: &Row, at: usize) -> Option<(Kind, &'static str)> {
        let paragraph = row.paragraph;
        let end = at.min(row.cells.len());
        let in_line = span.note.source.start >= row.start
            && (span.after_text || !is_blank(&text_of(&row.cells[end..])));
        let whole = span.block && !in_line;
        let opened = span.note.paragraph;
        // 段落の全体に付ける範囲は、開始の注記の前に文字があれば、次の行から始まる。
        let first = opened + usize::from(whole && span.after_text);
        let paragraphs = &mut self.work.paragraphs;
        let mut pieces = (first..=paragraph)
            .map(|index| {
                let start = if index == opened { span.start } else { 0 };
                let end = if index == paragraph {
                    end
                } else {
                    paragraphs[index].text.chars().count()
                };
                (index, start..end)
            })
            .filter(|(index, chars)| {
                !chars.is_empty()
                    && !(whole && is_blank(&text_in(&paragraphs[*index].text, chars.clone())))
            });
        let warning = match (pieces.next(), span.key) {
            (None, _) if span.block => Some((NO_TARGET, "範囲の中に、付ける段落がありません")),
            (None, _) => Some((NO_TARGET, "開始と終了の注記のあいだに文字がありません")),
            (Some(piece), PairKey::Style(_)) => {
                let mark_count = self.work.marks.len();
                for (paragraph, mut chars) in std::iter::once(piece).chain(pieces) {
                    let text = &paragraphs[paragraph].text;
                    if whole {
                        chars = 0..text.chars().count();
                    }
                    let indented = match span.indent_end {
                        Some((_, at)) if !whole => at,
                        Some((last, at))
                            if paragraph > last
                                || paragraph == last && is_blank(&text_in(text, 0..at)) =>
                        {
                            chars.start
                        }
                        _ => chars.end,
                    };
                    let mut styles = span.styles.clone();
                    if whole {
                        styles.retain(|style| !has_line_style(&self.line_notes, paragraph, style));
                    }
                    for chars in [chars.start..indented, indented..chars.end] {
                        if !chars.is_empty() && !styles.is_empty() {
                            let (kind, items) = combine(&styles);
                            self.work.marks.push(Mark {
                                source: span.note.source.start,
                                paragraph,
                                chars,
                                whole,
                                kind,
                                items,
                            });
                        }
                        styles.retain(|style| !is_indent(style));
                    }
                }
                (self.work.marks.len() == mark_count).then_some((
                    NO_TARGET,
                    "範囲の中のどの段落にも、行に付く字下げか地付きがあります",
                ))
            }
            (Some((index, chars)), PairKey::Heading(level)) => {
                if pieces.next().is_some() {
                    Some((
                        UNSUPPORTED_NOTE,
                        "2行以上にわたる見出しを表す書き方がありません",
                    ))
                } else if !is_whole_range(&paragraphs[index].text, chars) {
                    Some((NO_TARGET, "囲んだ文字が、行の文字の全体と一致しません"))
                } else if paragraphs[index].level > 0 {
                    Some((NO_TARGET, "この行は、ほかの注記で見出しになっています"))
                } else {
                    paragraphs[index].level = level;
                    None
                }
            }
        };
        if warning.is_some() {
            self.infos.push(Info {
                warning,
                ..span.note
            });
        } else {
            self.work.counts.converted += 1;
        }
        warning
    }

    fn report(&mut self, source: Range<usize>, warning: (Kind, &str), outcome: Outcome) {
        let (kind, reason) = warning;
        let original: String = self.source.chars[source.clone()].iter().collect();
        self.work.reports.push(kind.note_report(
            self.path.clone(),
            self.source.range(source),
            &original,
            reason,
            outcome,
        ));
    }

    fn finish(mut self) -> Work {
        let unpaired = Some((UNPAIRED_NOTE, "対応する終了の注記がありません"));
        self.infos.extend(self.spans.drain(..).map(|span| Info {
            warning: unpaired,
            ..span.note
        }));
        for (paragraph, notes) in std::mem::take(&mut self.line_notes) {
            let text = self.work.paragraphs.get(paragraph).map(|p| &p.text);
            for (styles, note) in notes {
                let Some(text) = text else {
                    self.infos.push(note);
                    continue;
                };
                let (kind, items) = combine(&styles);
                self.work.marks.push(Mark {
                    source: note.source.start,
                    paragraph,
                    chars: 0..text.chars().count(),
                    whole: true,
                    kind,
                    items,
                });
                self.work.counts.converted += 1;
            }
        }
        self.keep_infos();
        self.work.marks.sort_by_key(|mark| mark.source);
        self.work
    }

    /// 情報を付ける文字を決め、同じ文字に付く同じ名前の情報を、元の順につないで1つにする。
    fn keep_infos(&mut self) {
        let mut infos = std::mem::take(&mut self.infos);
        infos.sort_by_key(|info| info.source.start);
        let count = self.work.paragraphs.len();
        let last = self.work.paragraphs.last();
        let last_len = last.map_or(0, |paragraph| paragraph.text.chars().count());
        let mut joined = BTreeMap::new();
        for info in infos {
            if count == 0 {
                let no_text = (NO_TARGET, "付ける文字が本文にありません");
                let warning = info.warning.unwrap_or(no_text);
                self.report(info.source, warning, Outcome::Dropped);
                self.work.counts.reported_only += 1;
                continue;
            }
            let (paragraph, chars) = if info.paragraph < count {
                (info.paragraph, info.chars)
            } else {
                (count - 1, last_len - 1..last_len)
            };
            let (_, value) = joined
                .entry((paragraph, chars.start, chars.end, info.kind))
                .or_insert_with(|| (info.source.start, String::new()));
            value.extend(&self.source.chars[info.source.clone()]);
            if let Some(warning) = info.warning {
                self.report(info.source, warning, Outcome::Note);
            }
            self.work.counts.kept_as_info += 1;
        }
        for ((paragraph, start, end, kind), (source, value)) in joined {
            let name = AttributeName::new(&format!("aozora_{kind}")).expect("空でない");
            self.work.marks.push(Mark {
                source,
                paragraph,
                chars: start..end,
                whole: false,
                kind,
                items: vec![ContentItem::Info {
                    name,
                    value,
                    target: None,
                }],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use kotomaki_core::report::Severity;

    use super::*;
    use crate::import::decode::decode;

    fn convert_text(text: &str) -> Work {
        let source = decode(text.as_bytes()).unwrap();
        convert(&source, 0..source.lines().len(), &ProjectPath::new("a.txt"))
    }

    #[track_caller]
    fn check_paragraphs(text: &str, expected: &[(usize, &str)]) {
        let work = convert_text(text);
        let paragraphs: Vec<(usize, &str)> = work
            .paragraphs
            .iter()
            .map(|paragraph| (paragraph.blanks_before, paragraph.text.as_str()))
            .collect();
        assert_eq!(paragraphs, expected, "{text}");
        assert!(work.paragraphs.iter().all(|paragraph| paragraph.level == 0));
    }

    /// `expected` は、変換した数、情報として残した数、報告だけの数。
    #[track_caller]
    fn check_counts(text: &str, expected: [usize; 3]) {
        let counts = convert_text(text).counts;
        assert_eq!(
            [counts.converted, counts.kept_as_info, counts.reported_only],
            expected,
            "{text}"
        );
    }

    #[test]
    fn one_line_is_one_paragraph_with_its_leading_spaces() {
        check_paragraphs(
            "　一行目。\n「二行目」\n 　三行目　\n",
            &[(0, "　一行目。"), (0, "「二行目」"), (0, " 　三行目　")],
        );
    }

    #[test]
    fn blank_lines_between_paragraphs_are_counted() {
        check_paragraphs(
            "\n　\n甲\n\n　　\n \t\n乙\n丙\n\n丁\n\n　\n",
            &[(0, "甲"), (3, "乙"), (0, "丙"), (1, "丁")],
        );
        check_paragraphs("\n　\n\n", &[]);
        check_paragraphs("", &[]);
    }

    #[test]
    fn lines_with_only_notes_are_neither_paragraphs_nor_blank_lines() {
        check_paragraphs(
            "甲\n\n［＃改ページ］\n　\n乙\n　［＃改丁］　\n丙\n《よみ》\n丁",
            &[(0, "甲"), (2, "乙"), (0, "丙"), (0, "丁")],
        );
        check_paragraphs("\n［＃改丁］\n\n甲\n\n［＃改丁］\n", &[(0, "甲")]);
    }

    #[test]
    fn body_range_limits_the_lines() {
        let source = decode("題\n\n甲\n\n乙\n底本：丙".as_bytes()).unwrap();
        let work = convert(&source, 1..5, &ProjectPath::new("a.txt"));
        let texts: Vec<&str> = work.paragraphs.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts, ["甲", "乙"]);
        assert_eq!(work.paragraphs[1].blanks_before, 1);
    }

    #[test]
    fn marks_are_removed_and_characters_are_replaced() {
        check_paragraphs(
            "　｜吾輩《わがはい》は［＃「は」に傍点］〔e'tiquette〕※［＃「口＋亞」、U+5516］※［＃「口＋世」、21-3］",
            &[(0, "　吾輩はétiquette唖〓")],
        );
    }

    #[test]
    fn every_ruby_and_note_is_counted_once() {
        for (text, expected) in [
            ("甲\n\n　\n乙", [0, 0, 0]),
            // ルビの始まりの記号とアクセント分解の括弧は、ルビでも注記でもない。
            ("｜吾輩《わがはい》は〔cafe'〕", [1, 0, 0]),
            ("《よみ》", [0, 0, 1]),
            ("甲［＃「甲」に傍点］［＃「甲」はママ］［＃謎］", [1, 2, 0]),
            ("甲［＃「乙」に傍点］［＃「甲」は大見出し］", [1, 1, 0]),
            ("［＃「甲」に傍点］\n［＃「甲」は大見出し］", [0, 0, 2]),
            ("［＃改丁］\n甲", [1, 0, 0]),
            ("甲\n［＃改丁］", [0, 1, 0]),
            ("［＃改丁］\n［＃２字下げ］", [0, 0, 2]),
            (
                "※［＃「口＋世」、第3水準1-14-1］※［＃「口＋世」、21-3］",
                [1, 1, 0],
            ),
            // 1つの情報につないでも、注記ごとに数える。
            ("噛［＃（テ）］［＃二］", [0, 2, 0]),
            ("甲\n［＃謎］\n［＃割り注］", [0, 2, 0]),
            (
                "［＃謎］\n　［＃「甲」はママ］\n《※［＃濁点付き片仮名ヷ、1-7-82］》",
                [1, 0, 3],
            ),
            // 読みの中の外字は、ルビと別に数える。
            ("甲《※［＃濁点付き片仮名ヷ、1-7-82］》", [2, 0, 0]),
            ("甲《よみ》乙［＃傍点", [1, 0, 1]),
            ("甲《》、《よみ》", [0, 2, 0]),
            (
                "［＃改丁］\n　甲《よみ》※［＃U+5516］\n\n　\n［＃ここから２字下げ］\n乙［＃「乙」に傍点］《おつ\n［＃ここで字下げ終わり］\n",
                [6, 0, 1],
            ),
        ] {
            check_counts(text, expected);
        }
    }

    #[test]
    fn unclosed_marks_stay_as_text_with_a_warning() {
        for (text, original, columns) in [
            ("前\n　甲［＃傍点《よ》", "［＃傍点《よ》", (3, 10)),
            ("前\n甲《よみ", "《よみ", (2, 5)),
        ] {
            let work = convert_text(text);
            assert_eq!(work.paragraphs[1].text, text.lines().nth(1).unwrap());
            let [report] = &work.reports[..] else {
                panic!("{:?}", work.reports);
            };
            assert_eq!(report.code, UNCLOSED_MARK.code);
            assert_eq!(report.severity, Severity::Warning);
            assert_eq!(report.path, ProjectPath::new("a.txt"));
            assert_eq!(report.data["note"], original);
            assert!(
                report.message.ends_with("本文に文字として残しました"),
                "{}",
                report.message
            );
            let range = report.range.unwrap();
            assert_eq!((range.start.line, range.end.line), (2, 2));
            assert_eq!((range.start.column, range.end.column), columns);
            check_counts(text, [0, 0, 1]);
        }
    }

    /// `expected` は、段落の番号、文字の範囲、情報の名前、値。
    #[track_caller]
    fn check_infos(text: &str, expected: &[(usize, Range<usize>, &str, &str)]) -> Work {
        let work = convert_text(text);
        let infos: Vec<_> = work
            .marks
            .iter()
            .map(|mark| {
                let [
                    ContentItem::Info {
                        name,
                        value,
                        target,
                    },
                ] = &mark.items[..]
                else {
                    panic!("{text}: {mark:?}");
                };
                assert_eq!(*target, None);
                assert!(!mark.whole);
                assert_eq!(name.as_str(), format!("aozora_{}", mark.kind));
                (
                    mark.paragraph,
                    mark.chars.clone(),
                    name.as_str(),
                    value.as_str(),
                )
            })
            .collect();
        assert_eq!(infos, expected, "{text}");
        work
    }

    /// `expected` は、種別、元の書き方、理由、行、列の範囲。
    #[track_caller]
    fn check_reports(work: &Work, expected: &[(Kind, &str, &str, usize, Range<usize>)]) {
        let reports: Vec<_> = work
            .reports
            .iter()
            .map(|report| {
                let range = report.range.unwrap();
                assert_eq!(report.severity, Severity::Warning);
                assert_eq!(range.start.line, range.end.line);
                (
                    report.code,
                    report.data["note"].as_str().unwrap(),
                    report.message.split('。').nth(1).unwrap(),
                    range.start.line,
                    range.start.column..range.end.column,
                )
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(kind, note, reason, line, columns)| {
                (kind.code, *note, *reason, *line, columns.clone())
            })
            .collect();
        assert_eq!(reports, expected);
    }

    #[test]
    fn quoted_notes_are_attached_to_the_nearest_match_before_them() {
        for (text, chars, note) in [
            (
                "甲乙甲乙［＃「甲乙」はママ］甲乙",
                2..4,
                "［＃「甲乙」はママ］",
            ),
            // 重なる一致でも、注記に最も近いものにする。
            ("甲甲甲［＃「甲甲」はママ］", 1..3, "［＃「甲甲」はママ］"),
            (
                "乙《おつ》［＃「乙」に傍点］丙［＃「乙《おつ》丙」は底本では「丙」］",
                0..2,
                "［＃「乙《おつ》丙」は底本では「丙」］",
            ),
            (
                "唖乙※［＃「口＋亞」、U+5516］乙［＃「※［＃「口＋亞」、U+5516］乙」はママ］",
                2..4,
                "［＃「※［＃「口＋亞」、U+5516］乙」はママ］",
            ),
            (
                "ふら／＼と［＃「ふら／＼」はママ］",
                0..4,
                "［＃「ふら／＼」はママ］",
            ),
            (
                "〔cafe'［＃「cafe'」は底本では「cafe」］〕",
                0..4,
                "［＃「cafe'」は底本では「cafe」］",
            ),
        ] {
            let work = convert_text(text);
            let remarks: Vec<_> = work
                .marks
                .iter()
                .filter(|mark| mark.kind == "remark")
                .collect();
            let [remark] = remarks[..] else {
                panic!("{text}: {remarks:?}");
            };
            assert_eq!(remark.chars, chars, "{text}");
            let ContentItem::Info { value, .. } = &remark.items[0] else {
                panic!("{text}: {remark:?}");
            };
            assert_eq!(value, note);
            check_reports(&work, &[]);
        }
    }

    #[test]
    fn unsupported_notes_are_kept_as_info_with_one_warning() {
        let work = check_infos(
            "　甲乙［＃「甲乙」は同行中見出し］丙［＃「丁」は窓小見出し］\n戊［＃謎］",
            &[
                (0, 1..3, "aozora_note", "［＃「甲乙」は同行中見出し］"),
                (0, 3..4, "aozora_note", "［＃「丁」は窓小見出し］"),
                (1, 0..1, "aozora_note", "［＃謎］"),
            ],
        );
        let heading = "1行の一部だけを見出しにする書き方がありません";
        check_reports(
            &work,
            &[
                (
                    UNSUPPORTED_NOTE,
                    "［＃「甲乙」は同行中見出し］",
                    heading,
                    1,
                    4..18,
                ),
                (
                    UNSUPPORTED_NOTE,
                    "［＃「丁」は窓小見出し］",
                    heading,
                    1,
                    19..31,
                ),
                (UNKNOWN_NOTE, "［＃謎］", "書式を読めません", 2, 2..6),
            ],
        );
        for report in &work.reports {
            assert!(
                report
                    .message
                    .ends_with("元の書き方は、情報 aozora_note として残しました"),
                "{}",
                report.message
            );
        }
    }

    #[test]
    fn end_of_body_beside_text_is_an_unsupported_note() {
        let note = "［＃本文終わり］";
        let work = check_infos(&format!("甲{note}乙"), &[(0, 0..1, "aozora_note", note)]);
        let reason = "1行に単独で書かれていないので、本文の終わりにできません";
        check_reports(&work, &[(UNSUPPORTED_NOTE, note, reason, 1, 2..10)]);
    }

    #[test]
    fn notes_without_a_target_are_attached_to_a_neighboring_character() {
        for (text, paragraph, chars) in [
            ("甲乙［＃謎］丙", 0, 1..2),
            ("甲乙［＃謎］", 0, 1..2),
            ("［＃謎］甲乙", 0, 0..1),
            ("甲\n\n　［＃謎］\n　\n乙丙", 1, 0..1),
            ("甲乙\n丙丁［＃「丁」に傍点］\n［＃謎］　\n\n", 1, 1..2),
        ] {
            let work = convert_text(text);
            let last = work.marks.last().unwrap();
            assert_eq!(
                (last.paragraph, last.chars.clone()),
                (paragraph, chars),
                "{text}"
            );
            assert_eq!(work.reports.len(), 1, "{text}");
        }
        // 見つからない引用。底本との違いは、見つからなくても警告しない。
        let work = check_infos(
            "甲乙［＃「丙」はママ］丙\n［＃「丙」は底本では「丁」］丙",
            &[
                (0, 1..2, "aozora_remark", "［＃「丙」はママ］"),
                (1, 0..1, "aozora_remark", "［＃「丙」は底本では「丁」］"),
            ],
        );
        check_reports(&work, &[]);
    }

    #[test]
    fn infos_on_the_same_characters_are_joined_in_the_order_of_their_notes() {
        check_infos(
            "噛［＃（テ）］［＃二］",
            &[(0, 0..1, "aozora_note", "［＃（テ）］［＃二］")],
        );
        check_infos(
            "［＃謎］\n［＃「甲」はママ］\n［＃割り注］甲［＃二］乙［＃レ］\n［＃一］",
            &[
                (0, 0..1, "aozora_note", "［＃謎］［＃割り注］［＃二］"),
                (0, 0..1, "aozora_remark", "［＃「甲」はママ］"),
                (0, 1..2, "aozora_note", "［＃レ］［＃一］"),
            ],
        );
    }

    #[test]
    fn unknown_gaiji_are_attached_to_their_substitute() {
        let gaiji = "※［＃「口＋世」、21-3］";
        let work = check_infos(&format!("甲{gaiji}乙"), &[(0, 1..2, "aozora_note", gaiji)]);
        assert_eq!(work.paragraphs[0].text, "甲〓乙");
        check_reports(
            &work,
            &[(UNKNOWN_GAIJI, gaiji, "文字が決まりません", 1, 2..16)],
        );
    }

    #[test]
    fn notes_in_a_reading_are_attached_to_the_text_with_the_ruby() {
        let gaiji = "※［＃「口＋世」、21-3］";
        let remark = "［＃「み」はママ］";
        let work = convert_text(&format!("み甲《よ{gaiji}み{remark}》乙"));
        for (kind, note) in [("note", gaiji), ("remark", remark)] {
            let mark = work.marks.iter().find(|mark| mark.kind == kind).unwrap();
            assert_eq!(mark.chars, 1..2, "{note}");
            assert!(
                matches!(&mark.items[..], [ContentItem::Info { value, .. }] if value.contains(note)),
                "{mark:?}"
            );
        }
        assert_eq!(work.reports.len(), 1);
    }

    /// `expected` は、ルビを付ける文字の始まりの番号、その文字、読み。
    #[track_caller]
    fn check_rubies(text: &str, expected: &[(usize, &str, &str)]) -> Work {
        let work = convert_text(text);
        let rubies: Vec<(usize, String, &str)> = work
            .marks
            .iter()
            .filter(|mark| mark.kind == "ruby")
            .map(|mark| {
                let [
                    ContentItem::Instruction {
                        instruction: Instruction::Ruby(Some(groups)),
                        target: None,
                    },
                ] = &mark.items[..]
                else {
                    panic!("{text}: {mark:?}");
                };
                let [reading] = &groups[..] else {
                    panic!("{text}: {groups:?}");
                };
                assert!(!mark.whole);
                let base = work.paragraphs[mark.paragraph].text.chars();
                let base = base.skip(mark.chars.start).take(mark.chars.len());
                (mark.chars.start, base.collect(), reading.as_str())
            })
            .collect();
        let rubies: Vec<_> = rubies
            .iter()
            .map(|(start, base, reading)| (*start, base.as_str(), *reading))
            .collect();
        assert_eq!(rubies, expected, "{text}");
        work
    }

    #[test]
    fn ruby_after_a_bar_covers_everything_from_the_bar() {
        for (text, expected) in [
            (
                "この｜お茶の水《おちゃのみず》で",
                (2, "お茶の水", "おちゃのみず"),
            ),
            ("｜１９、《じゅうく》", (0, "１９、", "じゅうく")),
            ("甲｜乙｜丙《へい》", (3, "丙", "へい")),
            (
                "｜甲［＃「甲」はママ］乙《こうおつ》",
                (0, "甲乙", "こうおつ"),
            ),
            ("｜甲〔e'〕《え》", (0, "甲é", "え")),
            ("〔｜e'tude a`〕《え》", (0, "étude à", "え")),
        ] {
            let work = check_rubies(text, &[expected]);
            check_reports(&work, &[]);
        }
        let work = check_rubies("甲｜乙", &[]);
        assert_eq!(work.paragraphs[0].text, "甲｜乙");
        assert!(work.marks.is_empty());
    }

    #[test]
    fn ruby_without_a_bar_covers_the_same_kind_of_characters() {
        for (text, expected) in [
            ("これは武州《ぶしゅう》の", (3, "武州", "ぶしゅう")),
            ("漢かな《よみ》", (1, "かな", "よみ")),
            ("かなカナー《よみ》", (2, "カナー", "よみ")),
            ("漢ABc《よみ》", (1, "ABc", "よみ")),
            ("の仝々〆〇ヶ岳《よみ》", (1, "仝々〆〇ヶ岳", "よみ")),
            (
                "を※［＃「口＋亞」、U+5516］然《あぜん》",
                (1, "唖然", "あぜん"),
            ),
            ("い※［＃「口＋世」、21-3］子《よみ》", (1, "〓子", "よみ")),
            // 2つの符号の文字の途中では切らない。
            (
                "漢※［＃半濁点付き平仮名か、1-4-87］き《よみ》",
                (1, "\u{304B}\u{309A}き", "よみ"),
            ),
            ("〔二〕甲［＃二］乙《よみ》", (3, "甲乙", "よみ")),
        ] {
            check_rubies(text, &[expected]);
        }
    }

    #[test]
    fn ruby_does_not_reach_the_text_of_the_ruby_before_it() {
        check_rubies(
            "折角《せっかく》剥《む》いた",
            &[(0, "折角", "せっかく"), (2, "剥", "む")],
        );
        check_rubies("折角《》剥《む》いた", &[(2, "剥", "む")]);
        check_rubies(
            "〔甲《こう》e'〕《え》",
            &[(0, "甲", "こう"), (1, "é", "え")],
        );
        check_rubies("甲\n乙《おつ》", &[(0, "乙", "おつ")]);
    }

    #[test]
    fn ruby_after_an_accent_group_covers_the_whole_group() {
        check_rubies(
            "は〔Ve'nus de 1820〕《ヴィーナス》",
            &[(1, "Vénus de 1820", "ヴィーナス")],
        );
        check_rubies("〔e'〕の茶《ちゃ》", &[(2, "茶", "ちゃ")]);
    }

    #[test]
    fn a_reading_is_one_group_with_its_gaiji_replaced() {
        let work = check_rubies(
            "甲《い※［＃二の字点、1-2-22］　／＼［＃「／＼」はママ］》",
            &[(0, "甲", "い〻　〳〵")],
        );
        check_reports(&work, &[]);
    }

    #[test]
    fn ruby_that_cannot_be_attached_is_kept_as_info() {
        let empty = "読みがありません";
        let bar = "読みに、注釈で書けない `|` があります";
        let no_text = "付ける文字がありません";
        let symbol = "前の文字が記号か数字なので、付ける範囲が決まりません";
        for (text, original, reason, columns, chars) in [
            ("甲折角《》乙", "《》", empty, 4..6, 0..3),
            ("甲｜折角《》乙", "《》", empty, 5..7, 1..3),
            ("折角《せっ|かく》乙", "《せっ|かく》", bar, 3..10, 0..2),
            ("、《》", "《》", empty, 2..4, 0..1),
            ("《よみ》甲乙", "《よみ》", no_text, 1..5, 0..1),
            ("甲乙｜《よみ》丙", "《よみ》", no_text, 4..8, 1..2),
            ("甲　《よみ》乙", "《よみ》", no_text, 3..7, 1..2),
            ("甲、《よみ》乙", "《よみ》", symbol, 3..7, 1..2),
            ("第３《さん》", "《さん》", symbol, 3..7, 1..2),
            ("いろ／＼《よみ》", "《よみ》", symbol, 5..9, 3..4),
        ] {
            let work = check_infos(text, &[(0, chars, "aozora_note", original)]);
            check_reports(&work, &[(RUBY, original, reason, 1, columns)]);
            assert!(work.reports[0].message.starts_with("ルビ《"), "{text}");
        }
        let work = convert_text("甲《こう》《おつ》乙");
        check_reports(&work, &[(RUBY, "《おつ》", no_text, 1, 6..10)]);
        assert_eq!(work.marks[1].chars, 0..1);
        // 空白のほかは注記だけの行では、空白にルビを付けない。
        let work = check_infos(
            "　｜　《よみ》\n甲",
            &[(0, 0..1, "aozora_note", "《よみ》")],
        );
        check_reports(&work, &[(RUBY, "《よみ》", no_text, 1, 4..8)]);
    }

    /// `expected` は、付ける文字の範囲、定義名の種類、指示とクラス。
    #[track_caller]
    fn check_instructions(text: &str, expected: &[(Range<usize>, &str, &[Instruction])]) -> Work {
        let work = convert_text(text);
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| {
                assert_eq!((mark.paragraph, mark.whole), (0, false), "{text}");
                let instructions: Vec<Instruction> = mark
                    .items
                    .iter()
                    .map(|item| match item {
                        ContentItem::Instruction {
                            instruction,
                            target: None,
                        } => instruction.clone(),
                        _ => panic!("{text}: {mark:?}"),
                    })
                    .collect();
                (mark.chars.clone(), mark.kind, instructions)
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(chars, kind, instructions)| (chars.clone(), *kind, instructions.to_vec()))
            .collect();
        assert_eq!(marks, expected, "{text}");
        work
    }

    fn class(names: &[&str]) -> Instruction {
        Instruction::Class(names.iter().map(|&name| name.to_owned()).collect())
    }

    #[test]
    fn styles_are_attached_to_the_nearest_quoted_text_before_the_note() {
        for (text, chars, kind, instructions) in [
            (
                "甲乙は甲乙［＃「甲乙」に傍点］と甲乙",
                3..5,
                "kenten",
                vec![Instruction::Kenten],
            ),
            (
                "甲［＃「甲」の左に丸傍点］",
                0..1,
                "kenten",
                vec![
                    Instruction::Kenten,
                    class(&["aozora-kenten-circle", "aozora-left"]),
                ],
            ),
            (
                "甲［＃「甲」に二重傍線］",
                0..1,
                "line",
                vec![class(&["aozora-line-double"])],
            ),
            (
                "第10［＃「10」は縦中横］回",
                1..3,
                "tcy",
                vec![Instruction::Tcy],
            ),
            (
                "甲［＃「甲」は２段階大きな文字］",
                0..1,
                "style",
                vec![class(&["aozora-larger-2"])],
            ),
            (
                "〔cafe'［＃「cafe'」は斜体］〕",
                0..4,
                "style",
                vec![class(&["aozora-italic"])],
            ),
        ] {
            let work = check_instructions(text, &[(chars, kind, &instructions)]);
            check_reports(&work, &[]);
            check_counts(text, [1, 0, 0]);
        }
    }

    #[test]
    fn styles_in_one_note_become_one_mark_without_duplicates() {
        for (text, kind, instructions) in [
            (
                "甲［＃「甲」は太字、縦中横、斜体］",
                "style",
                vec![Instruction::Tcy, class(&["aozora-bold", "aozora-italic"])],
            ),
            (
                "甲［＃「甲」の左に傍点、丸傍点］",
                "kenten",
                vec![
                    Instruction::Kenten,
                    class(&["aozora-left", "aozora-kenten-circle"]),
                ],
            ),
            (
                "甲［＃「甲」は横組み、横書き］",
                "style",
                vec![class(&["aozora-horizontal"])],
            ),
        ] {
            check_instructions(text, &[(0..1, kind, &instructions)]);
            check_counts(text, [1, 0, 0]);
        }
    }

    #[test]
    fn styles_and_ruby_on_the_same_text_are_all_kept() {
        let ruby = Instruction::Ruby(Some(vec!["こう".to_owned()]));
        let work = check_instructions(
            "甲《こう》乙［＃「甲乙」に傍点］［＃「甲」は太字］",
            &[
                (0..1, "ruby", &[ruby]),
                (0..2, "kenten", &[Instruction::Kenten]),
                (0..1, "style", &[class(&["aozora-bold"])]),
            ],
        );
        check_reports(&work, &[]);
    }

    #[test]
    fn styles_whose_quotation_is_not_found_are_kept_as_info() {
        let reason = "引用した文字列が、同じ行の前の部分に見つかりません";
        for (text, chars, note, columns) in [
            (
                "甲乙［＃「丙」に傍点］丙",
                1..2,
                "［＃「丙」に傍点］",
                3..12,
            ),
            (
                "［＃「甲」は縦中横］甲",
                0..1,
                "［＃「甲」は縦中横］",
                1..11,
            ),
        ] {
            let work = check_infos(text, &[(0, chars, "aozora_note", note)]);
            check_reports(&work, &[(NO_TARGET, note, reason, 1, columns)]);
        }
        let work = convert_text("甲\n乙［＃「甲」に傍点］");
        assert_eq!((work.marks[0].paragraph, work.marks[0].kind), (1, "note"));
    }

    #[test]
    fn a_quoted_heading_makes_its_line_a_heading() {
        for (text, level, line) in [
            ("甲乙［＃「甲乙」は大見出し］", 1, "甲乙"),
            (
                "　　一　甲　［＃「一　甲」は中見出し］　",
                2,
                "　　一　甲　　",
            ),
            ("　甲［＃「　甲　」は小見出し］", 3, "　甲"),
            (
                "唖※［＃「口＋亞」、U+5516］／＼［＃「唖※［＃「口＋亞」、U+5516］／＼」は大見出し］",
                1,
                "唖唖〳〵",
            ),
        ] {
            let work = convert_text(text);
            let [paragraph] = &work.paragraphs[..] else {
                panic!("{text}: {:?}", work.paragraphs);
            };
            assert_eq!((paragraph.level, paragraph.text.as_str()), (level, line));
            assert!(work.marks.is_empty(), "{text}: {:?}", work.marks);
            check_reports(&work, &[]);
        }
        let ruby = Instruction::Ruby(Some(vec!["おつ".to_owned()]));
        let work = check_instructions(
            "甲乙《おつ》［＃「甲」に傍点］［＃「甲乙」は大見出し］",
            &[
                (0..2, "ruby", &[ruby]),
                (0..1, "kenten", &[Instruction::Kenten]),
            ],
        );
        assert_eq!(work.paragraphs[0].level, 1);
        assert_eq!(work.counts.converted, 3);
    }

    #[test]
    fn a_quoted_heading_that_is_not_the_whole_line_is_kept_as_info() {
        let reason = "引用した文字列が、行の文字の全体と一致しません";
        for (text, chars, note, columns) in [
            (
                "甲乙［＃「乙」は大見出し］",
                1..2,
                "［＃「乙」は大見出し］",
                3..14,
            ),
            (
                "甲［＃「甲」は大見出し］乙",
                0..1,
                "［＃「甲」は大見出し］",
                2..13,
            ),
            (
                "甲［＃「甲乙」は大見出し］乙",
                0..1,
                "［＃「甲乙」は大見出し］",
                2..14,
            ),
            (
                "［＃「甲」は大見出し］甲",
                0..1,
                "［＃「甲」は大見出し］",
                1..12,
            ),
            // 注記だけの行には、見出しにする段落がない。
            (
                "［＃「　」は大見出し］\n甲",
                0..1,
                "［＃「　」は大見出し］",
                1..12,
            ),
        ] {
            let work = check_infos(text, &[(0, chars, "aozora_note", note)]);
            assert_eq!(work.paragraphs[0].level, 0, "{text}");
            check_reports(&work, &[(NO_TARGET, note, reason, 1, columns)]);
        }
    }

    #[test]
    fn the_first_heading_note_decides_the_level_of_a_line() {
        let note = "［＃「甲」は小見出し］";
        let work = check_infos(
            &format!("甲［＃「甲」は大見出し］{note}"),
            &[(0, 0..1, "aozora_note", note)],
        );
        assert_eq!(work.paragraphs[0].level, 1);
        let reason = "この行は、前の注記で見出しになっています";
        check_reports(&work, &[(NO_TARGET, note, reason, 1, 13..24)]);
    }

    #[test]
    fn quoting_notes_in_a_reading_have_no_target_in_the_text() {
        for note in ["［＃「甲」に傍点］", "［＃「甲」は大見出し］"] {
            let work = convert_text(&format!("甲《よ{note}》"));
            assert_eq!(work.paragraphs[0].level, 0);
            let info = work.marks.iter().find(|mark| mark.kind == "note").unwrap();
            assert_eq!(info.chars, 0..1);
            let [report] = &work.reports[..] else {
                panic!("{:?}", work.reports);
            };
            assert_eq!(report.code, NO_TARGET.code);
            assert_eq!(report.data["note"], note);
        }
    }

    /// `expected` は、段落の番号、文字の範囲、定義名の種類。
    #[track_caller]
    fn check_marks(text: &str, expected: &[(usize, Range<usize>, &str)]) -> Work {
        let work = convert_text(text);
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| {
                assert!(!mark.whole, "{text}");
                (mark.paragraph, mark.chars.clone(), mark.kind)
            })
            .collect();
        assert_eq!(marks, expected, "{text}");
        work
    }

    #[test]
    fn styles_are_attached_to_the_text_between_the_open_and_close_notes() {
        for (text, chars, kind, instructions) in [
            (
                "甲［＃傍点］乙《おつ》丙［＃傍点終わり］丁",
                1..3,
                "kenten",
                vec![Instruction::Kenten],
            ),
            (
                "［＃左に二重傍線］甲［＃左に二重傍線終わり］",
                0..1,
                "line",
                vec![class(&["aozora-line-double", "aozora-left"])],
            ),
            (
                "［＃２段階大きな文字］〔e'〕甲［＃大きな文字終わり］",
                0..2,
                "style",
                vec![class(&["aozora-larger-2"])],
            ),
            // 並ぶ指定は、先頭の指定の終了の注記で閉じる。
            (
                "［＃太字、縦中横、斜体］甲［＃太字終わり］乙",
                0..1,
                "style",
                vec![Instruction::Tcy, class(&["aozora-bold", "aozora-italic"])],
            ),
        ] {
            let work = convert_text(text);
            let mark = work.marks.iter().find(|mark| mark.kind == kind).unwrap();
            assert_eq!(mark.chars, chars, "{text}");
            let expected: Vec<_> = instructions
                .into_iter()
                .map(|instruction| ContentItem::Instruction {
                    instruction,
                    target: None,
                })
                .collect();
            assert_eq!(mark.items, expected, "{text}");
            check_reports(&work, &[]);
        }
        check_counts("甲［＃傍点］乙《おつ》丙［＃傍点終わり］丁", [3, 0, 0]);
    }

    #[test]
    fn crossing_and_nested_ranges_close_the_last_opened_one_with_the_same_key() {
        for (text, expected) in [
            (
                "［＃太字］甲［＃斜体］乙［＃太字終わり］丙［＃斜体終わり］",
                [(0, 0..2, "style"), (0, 1..3, "style")],
            ),
            (
                "［＃傍点］甲［＃傍線］乙［＃傍線終わり］丙［＃傍点終わり］",
                [(0, 0..3, "kenten"), (0, 1..2, "line")],
            ),
            (
                "［＃１段階大きな文字］甲［＃２段階大きな文字］乙［＃大きな文字終わり］丙［＃大きな文字終わり］",
                [(0, 0..3, "style"), (0, 1..2, "style")],
            ),
        ] {
            let work = check_marks(text, &expected);
            check_reports(&work, &[]);
            check_counts(text, [4, 0, 0]);
        }
        let work = convert_text("［＃太字］甲［＃斜体］乙［＃太字終わり］丙［＃斜体終わり］");
        assert_eq!(work.marks[0].items, Style::Class("aozora-bold").items());
        assert_eq!(work.marks[1].items, Style::Class("aozora-italic").items());
    }

    #[test]
    fn a_range_over_paragraphs_is_split_into_each_paragraph() {
        for (text, expected) in [
            (
                "甲［＃傍点］乙丙\n丁［＃傍点終わり］戊",
                vec![(0, 1..3, "kenten"), (1, 0..1, "kenten")],
            ),
            (
                "甲［＃傍点］乙\n\n　丙丁\n　\n［＃傍点終わり］戊",
                vec![(0, 1..2, "kenten"), (1, 0..3, "kenten")],
            ),
            (
                "甲\n　［＃傍点］　\n\n乙\n丙\n　［＃傍点終わり］\n丁",
                vec![(1, 0..1, "kenten"), (2, 0..1, "kenten")],
            ),
            (
                "甲［＃傍点］\n乙\n［＃傍点終わり］",
                vec![(1, 0..1, "kenten")],
            ),
        ] {
            let work = check_marks(text, &expected);
            assert!(work.marks.iter().all(|m| m.source == work.marks[0].source));
            check_reports(&work, &[]);
            check_counts(text, [2, 0, 0]);
        }
    }

    #[test]
    fn a_range_without_text_has_no_target() {
        let reason = "開始と終了の注記のあいだに文字がありません";
        let (open, close) = ("［＃傍点］", "［＃傍点終わり］");
        let work = check_infos(
            &format!("甲{open}{close}乙"),
            &[(0, 0..1, "aozora_note", "［＃傍点］［＃傍点終わり］")],
        );
        check_reports(
            &work,
            &[
                (NO_TARGET, open, reason, 1, 2..7),
                (NO_TARGET, close, reason, 1, 7..15),
            ],
        );
        let work = check_infos(
            &format!("甲{open}\n\n{close}乙"),
            &[
                (0, 0..1, "aozora_note", open),
                (1, 0..1, "aozora_note", close),
            ],
        );
        assert_eq!(work.reports.len(), 2);
        // 注記だけの行の空白は、本文の文字ではない。
        let work = check_infos(
            &format!("甲乙\n{open}　{close}"),
            &[(0, 1..2, "aozora_note", "［＃傍点］［＃傍点終わり］")],
        );
        assert_eq!(work.reports.len(), 2);
        check_infos(&format!("{open}　{close}"), &[]);
        check_counts(&format!("{open}　{close}"), [0, 0, 2]);
    }

    #[test]
    fn notes_without_their_pair_are_kept_as_info() {
        let no_open = "対応する開始の注記がありません";
        let no_close = "対応する終了の注記がありません";
        for (open, close) in [
            ("［＃太字］", "［＃斜体終わり］"),
            ("［＃傍点］", "［＃丸傍点終わり］"),
            ("［＃傍線］", "［＃左に傍線終わり］"),
            ("［＃大見出し］", "［＃中見出し終わり］"),
        ] {
            let text = format!("{open}甲乙{close}");
            let work = check_infos(
                &text,
                &[
                    (0, 0..1, "aozora_note", open),
                    (0, 1..2, "aozora_note", close),
                ],
            );
            let middle = open.chars().count() + 1;
            let end = middle + 2 + close.chars().count();
            check_reports(
                &work,
                &[
                    (UNPAIRED_NOTE, open, no_close, 1, 1..middle),
                    (UNPAIRED_NOTE, close, no_open, 1, middle + 2..end),
                ],
            );
            assert_eq!(work.paragraphs[0].level, 0);
            check_counts(&text, [0, 2, 0]);
        }
        // 終了の注記は、後ろで開く範囲を閉じない。
        check_infos(
            "甲［＃傍点終わり］乙［＃傍点］丙",
            &[
                (0, 0..1, "aozora_note", "［＃傍点終わり］"),
                (0, 1..2, "aozora_note", "［＃傍点］"),
            ],
        );
    }

    #[test]
    fn a_range_left_open_is_joined_before_the_notes_after_it() {
        let work = check_infos(
            "甲［＃傍点］［＃謎］乙\n丙",
            &[(0, 0..1, "aozora_note", "［＃傍点］［＃謎］")],
        );
        check_reports(
            &work,
            &[
                (
                    UNPAIRED_NOTE,
                    "［＃傍点］",
                    "対応する終了の注記がありません",
                    1,
                    2..7,
                ),
                (UNKNOWN_NOTE, "［＃謎］", "書式を読めません", 1, 7..11),
            ],
        );
        check_infos(
            "甲乙\n［＃傍点］\n［＃謎］",
            &[(0, 1..2, "aozora_note", "［＃傍点］［＃謎］")],
        );
    }

    #[test]
    fn a_heading_range_around_a_whole_line_makes_it_a_heading() {
        for (text, level) in [
            ("［＃大見出し］甲乙［＃大見出し終わり］", 1),
            ("　［＃中見出し］甲乙　［＃中見出し終わり］　", 2),
            ("［＃小見出し］\n　甲乙\n\n［＃小見出し終わり］", 3),
        ] {
            let work = check_marks(text, &[]);
            assert_eq!(work.paragraphs[0].level, level, "{text}");
            check_reports(&work, &[]);
            check_counts(text, [2, 0, 0]);
        }
    }

    #[test]
    fn a_heading_range_that_is_not_one_whole_line_is_kept_as_info() {
        let part = "囲んだ文字が、行の文字の全体と一致しません";
        let lines = "2行以上にわたる見出しを表す書き方がありません";
        let (open, close) = ("［＃大見出し］", "［＃大見出し終わり］");
        for (text, kind, reason) in [
            (format!("甲{open}乙{close}"), NO_TARGET, part),
            (format!("{open}甲{close}乙"), NO_TARGET, part),
            (format!("{open}　{close}甲"), NO_TARGET, part),
            (format!("{open}\u{a0}{close}"), NO_TARGET, part),
            (format!("{open}甲\n乙{close}"), UNSUPPORTED_NOTE, lines),
            (format!("甲{open}乙\n丙{close}丁"), UNSUPPORTED_NOTE, lines),
        ] {
            let work = convert_text(&text);
            assert!(work.paragraphs.iter().all(|paragraph| paragraph.level == 0));
            let reports: Vec<_> = work
                .reports
                .iter()
                .map(|report| {
                    let reason = report.message.split('。').nth(1).unwrap();
                    (report.code, report.data["note"].as_str().unwrap(), reason)
                })
                .collect();
            let expected = [(kind.code, open, reason), (kind.code, close, reason)];
            assert_eq!(reports, expected, "{text}");
            check_counts(&text, [0, 2, 0]);
        }
        check_infos(
            &format!("{open}甲\n乙丙{close}"),
            &[
                (0, 0..1, "aozora_note", open),
                (1, 1..2, "aozora_note", close),
            ],
        );
    }

    #[test]
    fn a_heading_range_does_not_change_the_level_decided_by_another_note() {
        let text = "［＃大見出し］甲［＃「甲」は小見出し］［＃大見出し終わり］";
        let work = check_infos(
            text,
            &[(0, 0..1, "aozora_note", "［＃大見出し］［＃大見出し終わり］")],
        );
        assert_eq!(work.paragraphs[0].level, 3);
        let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
        assert_eq!(codes, [NO_TARGET.code; 2]);
        check_counts(text, [1, 2, 0]);
    }

    /// `expected` は、注記ごとの、付ける段落の番号とクラス。警告がないことも確かめる。
    #[track_caller]
    fn check_blocks(text: &str, converted: usize, expected: &[(&[usize], &[&str])]) -> Work {
        let work = convert_text(text);
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| {
                let len = work.paragraphs[mark.paragraph].text.chars().count();
                assert!(mark.whole, "{text}: {mark:?}");
                assert_eq!(mark.chars, 0..len, "{text}");
                (mark.paragraph, mark.items.clone())
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .flat_map(|(paragraphs, classes)| {
                let item = ContentItem::Instruction {
                    instruction: class(classes),
                    target: None,
                };
                paragraphs.iter().map(move |&p| (p, vec![item.clone()]))
            })
            .collect();
        assert_eq!(marks, expected, "{text}");
        check_reports(&work, &[]);
        check_counts(text, [converted, 0, 0]);
        work
    }

    #[test]
    fn a_block_is_attached_to_each_whole_paragraph_in_it() {
        let work = check_blocks(
            "甲\n［＃ここから２字下げ］\n乙乙\n\n　丙\n［＃ここで字下げ終わり］\n丁",
            2,
            &[(&[1, 2], &["aozora-indent-2"])],
        );
        assert!(work.marks.iter().all(|mark| mark.kind == "indent"));
        for (note, close, name, kind) in [
            (
                "１字下げ、折り返して３字下げ",
                "字下げ",
                "aozora-indent-1-3",
                "indent",
            ),
            (
                "改行天付き、折り返して１字下げ",
                "字下げ",
                "aozora-indent-0-1",
                "indent",
            ),
            ("地付き", "地付き", "aozora-bottom-0", "bottom"),
            ("地から３字上げ", "字上げ", "aozora-bottom-3", "bottom"),
            ("２０字詰め", "字詰め", "aozora-width-20", "style"),
            (
                "２段階小さな文字",
                "小さな文字",
                "aozora-smaller-2",
                "style",
            ),
            ("太字", "太字", "aozora-bold", "style"),
        ] {
            let work = check_blocks(
                &format!("［＃ここから{note}］\n甲\n乙\n［＃ここで{close}終わり］\n丙"),
                2,
                &[(&[0, 1], &[name])],
            );
            assert!(work.marks.iter().all(|mark| mark.kind == kind), "{note}");
        }
    }

    #[test]
    fn a_block_covers_a_line_when_the_open_note_is_before_its_text_or_the_close_note_after_it() {
        let (open, close) = ("［＃ここから２字下げ］", "［＃ここで字下げ終わり］");
        for (text, paragraphs) in [
            (format!("{open}甲\n乙\n{close}丙"), &[0, 1][..]),
            (format!("　{open}甲\n乙\n　{close}丙"), &[0, 1]),
            (format!("甲{open}\n乙\n丙{close}\n丁"), &[1, 2]),
            (format!("甲{open}乙\n丙{close}丁"), &[1]),
            // 開始の注記だけの行の次の行で閉じても、1行の中で閉じる形ではない。
            (format!("{open}\n甲{close}乙"), &[0]),
            (format!("{open}甲{close}"), &[0]),
            (format!("　{open}甲{close}　\n乙"), &[0]),
        ] {
            check_blocks(&text, 2, &[(paragraphs, &["aozora-indent-2"])]);
        }
    }

    #[test]
    fn a_block_closed_beside_other_text_in_its_line_is_attached_to_the_text_between() {
        let (open, close) = ("［＃ここから横組み］", "［＃ここで横組み終わり］");
        for (text, chars) in [
            (format!("詩{open}甲乙{close}を"), 1..3),
            (format!("詩{open}甲乙{close}"), 1..3),
            (format!("{open}甲乙{close}を"), 0..2),
        ] {
            let work = check_marks(&text, &[(0, chars, "style")]);
            assert_eq!(
                work.marks[0].items,
                Style::Class("aozora-horizontal").items()
            );
            check_reports(&work, &[]);
            check_counts(&text, [2, 0, 0]);
        }
    }

    #[test]
    fn an_indent_block_ends_where_another_indent_block_starts() {
        check_blocks(
            "［＃ここから２字下げ］\n甲\n乙\n［＃ここから４字下げ、折り返して５字下げ］\n丙\n［＃ここから１字下げ］丁\n［＃ここで字下げ終わり］\n戊",
            4,
            &[
                (&[0, 1], &["aozora-indent-2"]),
                (&[2], &["aozora-indent-4-5"]),
                (&[3], &["aozora-indent-1"]),
            ],
        );
        // 前に文字があれば、その行は前の字下げに入る。
        check_blocks(
            "［＃ここから２字下げ］\n甲［＃ここから４字下げ］\n乙\n［＃ここで字下げ終わり］",
            3,
            &[(&[0], &["aozora-indent-2"]), (&[1], &["aozora-indent-4"])],
        );
        // 終わらせた字下げは、後の終了の注記で閉じない。
        let work = convert_text(
            "［＃ここから２字下げ］\n甲\n［＃ここから４字下げ］\n乙\n［＃ここで字下げ終わり］\n丙\n［＃ここで字下げ終わり］",
        );
        let [report] = &work.reports[..] else {
            panic!("{:?}", work.reports);
        };
        assert_eq!(report.code, UNPAIRED_NOTE.code);
        assert_eq!(report.range.unwrap().start.line, 7);
        assert_eq!(work.counts.converted, 3);
        assert_eq!(work.marks.iter().filter(|mark| mark.whole).count(), 2);
    }

    #[test]
    fn an_indent_block_that_ends_without_a_paragraph_has_no_target() {
        let work = convert_text(
            "甲\n［＃ここから２字下げ］\n［＃ここから４字下げ］\n乙\n［＃ここで字下げ終わり］",
        );
        check_reports(
            &work,
            &[(
                NO_TARGET,
                "［＃ここから２字下げ］",
                "範囲の中に、付ける段落がありません",
                2,
                1..12,
            )],
        );
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| (mark.paragraph, mark.whole, mark.kind))
            .collect();
        assert_eq!(marks, [(1, false, "note"), (1, true, "indent")]);
        assert_eq!(work.counts.converted, 2);
        assert_eq!(work.counts.kept_as_info, 1);
    }

    #[test]
    fn blocks_of_different_kinds_do_not_close_each_other() {
        check_blocks(
            "［＃ここから罫囲み］\n甲\n［＃ここから２字下げ］\n乙\n［＃ここから３字下げ］\n丙\n［＃ここで字下げ終わり］\n丁\n［＃ここで罫囲み終わり］",
            5,
            &[
                (&[0, 1, 2, 3], &["aozora-box"]),
                (&[1], &["aozora-indent-2"]),
                (&[2], &["aozora-indent-3"]),
            ],
        );
        check_blocks(
            "［＃ここから２字下げ］\n甲\n［＃ここから地付き］\n乙\n［＃ここから２０字詰め］\n丙\n［＃ここで字下げ終わり］\n丁\n［＃ここで地付き終わり］\n［＃ここで字詰め終わり］",
            6,
            &[
                (&[0, 1, 2], &["aozora-indent-2"]),
                (&[1, 2, 3], &["aozora-bottom-0"]),
                (&[2, 3], &["aozora-width-20"]),
            ],
        );
    }

    #[test]
    fn styles_listed_in_a_block_are_closed_by_the_first_one() {
        let text = "［＃ここから４字下げ、横書き、中央揃え、罫囲み］\n甲\n乙\n";
        let names: &[&str] = &[
            "aozora-indent-4",
            "aozora-horizontal",
            "aozora-center",
            "aozora-box",
        ];
        let work = check_blocks(
            &format!("{text}［＃ここで字下げ終わり］"),
            2,
            &[(&[0, 1], names)],
        );
        assert!(work.marks.iter().all(|mark| mark.kind == "indent"));
        check_blocks(
            &format!("{text}［＃ここから２字下げ］\n丙\n［＃ここで字下げ終わり］"),
            3,
            &[(&[0, 1], names), (&[2], &["aozora-indent-2"])],
        );
    }

    #[test]
    fn an_indent_listed_after_another_style_ends_alone_where_another_indent_starts() {
        let (open, close) = ("［＃ここから罫囲み、４字下げ］", "［＃ここで罫囲み終わり］");
        let both: &[&str] = &["aozora-box", "aozora-indent-4"];
        check_blocks(
            &format!(
                "{open}\n甲\n［＃ここから２字下げ］\n乙\n［＃ここで字下げ終わり］\n丙\n［＃ここから３字下げ］\n丁\n［＃ここで字下げ終わり］\n{close}"
            ),
            6,
            &[
                (&[0], both),
                (&[1, 2, 3], &["aozora-box"]),
                (&[1], &["aozora-indent-2"]),
                (&[3], &["aozora-indent-3"]),
            ],
        );
        // 前に文字があれば、その行は前の字下げに入る。
        check_blocks(
            &format!("{open}\n甲［＃ここから２字下げ］\n乙\n［＃ここで字下げ終わり］\n{close}"),
            4,
            &[
                (&[0], both),
                (&[1], &["aozora-box"]),
                (&[1], &["aozora-indent-2"]),
            ],
        );
        check_blocks(
            &format!("{open}［＃ここから２字下げ］甲\n［＃ここで字下げ終わり］\n{close}"),
            4,
            &[(&[0], &["aozora-box"]), (&[0], &["aozora-indent-2"])],
        );
    }

    #[test]
    fn an_indent_listed_after_another_style_ends_the_indent_before_it() {
        let work = convert_text(
            "［＃ここから２字下げ］\n甲\n［＃ここから罫囲み、４字下げ］\n乙\n［＃ここで罫囲み終わり］\n［＃ここで字下げ終わり］",
        );
        let whole: Vec<_> = work
            .marks
            .iter()
            .filter(|mark| mark.whole)
            .map(|mark| (mark.paragraph, mark.items.clone()))
            .collect();
        let item = |names| ContentItem::Instruction {
            instruction: class(names),
            target: None,
        };
        assert_eq!(
            whole,
            [
                (0, vec![item(&["aozora-indent-2"])]),
                (1, vec![item(&["aozora-box", "aozora-indent-4"])]),
            ]
        );
        check_reports(
            &work,
            &[(
                UNPAIRED_NOTE,
                "［＃ここで字下げ終わり］",
                "対応する開始の注記がありません",
                6,
                1..13,
            )],
        );
        assert_eq!(work.counts.converted, 3);
        assert_eq!(work.counts.kept_as_info, 1);
    }

    #[test]
    fn an_indent_switched_in_an_unclosed_block_leaves_only_the_closed_one() {
        let work = convert_text(
            "［＃ここから罫囲み、４字下げ］\n甲\n［＃ここから２字下げ］\n乙\n［＃ここで字下げ終わり］",
        );
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| (mark.paragraph, mark.kind))
            .collect();
        assert_eq!(marks, [(0, "note"), (1, "indent")]);
        let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
        assert_eq!(codes, [UNPAIRED_NOTE.code]);
    }

    #[test]
    fn an_indent_switched_inside_a_line_ends_at_the_note() {
        let (open, close) = ("［＃ここから罫囲み、４字下げ］", "［＃ここで罫囲み終わり］");
        let (inner, inner_close) = ("［＃ここから２字下げ］", "［＃ここで字下げ終わり］");
        let both: &[&str] = &["aozora-box", "aozora-indent-4"];
        for (text, expected) in [
            (
                format!("詩{open}甲{inner}乙{inner_close}丙{close}を"),
                &[
                    (1..2, both),
                    (2..4, &["aozora-box"]),
                    (2..3, &["aozora-indent-2"]),
                ][..],
            ),
            (
                format!("詩{open}{inner}乙{inner_close}丙{close}を"),
                &[(1..3, &["aozora-box"]), (1..2, &["aozora-indent-2"])],
            ),
        ] {
            let work = convert_text(&text);
            let marks: Vec<_> = work
                .marks
                .iter()
                .map(|mark| (mark.chars.clone(), mark.whole, mark.items.clone()))
                .collect();
            let expected: Vec<_> = expected
                .iter()
                .map(|(chars, names)| {
                    let item = ContentItem::Instruction {
                        instruction: class(names),
                        target: None,
                    };
                    (chars.clone(), false, vec![item])
                })
                .collect();
            assert_eq!(marks, expected, "{text}");
            check_reports(&work, &[]);
            check_counts(&text, [4, 0, 0]);
        }
    }

    #[test]
    fn a_line_note_before_the_text_is_attached_to_the_whole_paragraph() {
        for (note, name, kind) in [
            ("３字下げ", "aozora-indent-3", "indent"),
            ("地付き", "aozora-bottom-0", "bottom"),
            ("地から２字上げ", "aozora-bottom-2", "bottom"),
            ("改ページ", "aozora-break-page", "break"),
        ] {
            for text in [
                format!("甲\n［＃{note}］乙丙\n丁"),
                format!("甲\n　［＃{note}］　乙《おつ"),
            ] {
                let work = convert_text(&text);
                let [mark] = &work.marks[..] else {
                    panic!("{text}: {:?}", work.marks);
                };
                let len = work.paragraphs[1].text.chars().count();
                assert_eq!((mark.paragraph, mark.whole, mark.kind), (1, true, kind));
                assert_eq!(mark.chars, 0..len, "{text}");
                assert_eq!(work.counts.converted, 1);
            }
            check_blocks(&format!("［＃{note}］甲\n乙"), 1, &[(&[0], &[name])]);
        }
        let work = check_blocks(
            "［＃２字下げ］［＃地付き］甲［＃「甲」は大見出し］",
            3,
            &[(&[0], &["aozora-indent-2"]), (&[0], &["aozora-bottom-0"])],
        );
        assert_eq!(work.paragraphs[0].level, 1);
        check_blocks(
            "［＃２字下げ、地付き、改丁］甲",
            1,
            &[(
                &[0],
                &["aozora-indent-2", "aozora-bottom-0", "aozora-break-leaf"],
            )],
        );
    }

    #[test]
    fn a_bottom_note_inside_a_line_is_attached_to_the_text_after_it() {
        for (text, chars, name) in [
            ("甲乙［＃地から３字上げ］丙丁", 2..4, "aozora-bottom-3"),
            ("　甲［＃地付き］　乙\n丙", 2..4, "aozora-bottom-0"),
        ] {
            let work = check_instructions(text, &[(chars, "bottom", &[class(&[name])])]);
            check_reports(&work, &[]);
            check_counts(text, [1, 0, 0]);
        }
    }

    #[test]
    fn line_notes_without_a_target_are_kept_as_info() {
        let inside = "行の途中にあるので、付ける段落が決まりません";
        let alone = "注記だけの行なので、付ける段落が決まりません";
        let nothing = "注記の後ろに、付ける文字がありません";
        let twice = "この行には、前の注記で字下げか地付きが付いています";
        for (before, note, after, paragraph, chars, reason) in [
            ("甲乙", "［＃２字下げ］", "丙", 0, 1..2, inside),
            ("甲乙", "［＃２字下げ］", "\n丙", 0, 1..2, inside),
            ("甲", "［＃改丁、２字下げ］", "\n丙", 0, 0..1, inside),
            ("甲\n", "［＃２字下げ］", "\n乙", 1, 0..1, alone),
            ("甲\n　", "［＃２字下げ］", "　", 0, 0..1, alone),
            ("甲\n", "［＃地付き］", "\n乙", 1, 0..1, alone),
            ("甲乙", "［＃地から１字上げ］", "", 0, 1..2, nothing),
            ("甲乙", "［＃地付き］", "　\n丙", 0, 1..2, nothing),
            ("［＃２字下げ］", "［＃３字下げ］", "甲", 0, 0..1, twice),
            ("［＃地付き］", "［＃地から１字上げ］", "甲", 0, 0..1, twice),
        ] {
            let text = format!("{before}{note}{after}");
            let work = convert_text(&text);
            let info = work.marks.iter().find(|mark| mark.kind == "note").unwrap();
            assert_eq!((info.paragraph, &info.chars), (paragraph, &chars), "{text}");
            let [report] = &work.reports[..] else {
                panic!("{text}: {:?}", work.reports);
            };
            assert_eq!(report.code, NO_TARGET.code);
            assert_eq!(report.data["note"], note);
            assert_eq!(report.message.split('。').nth(1), Some(reason), "{text}");
            assert_eq!(work.counts.kept_as_info, 1);
            assert_eq!(work.marks.len(), 1 + work.counts.converted, "{text}");
        }
    }

    #[test]
    fn a_line_note_replaces_the_same_kind_of_block_in_its_paragraph() {
        check_blocks(
            "［＃ここから２字下げ］\n甲\n［＃５字下げ］乙\n丙\n［＃ここで字下げ終わり］",
            3,
            &[
                (&[0, 2], &["aozora-indent-2"]),
                (&[1], &["aozora-indent-5"]),
            ],
        );
        check_blocks(
            "［＃ここから地付き］\n［＃地から１字上げ］甲\n乙\n［＃ここで地付き終わり］",
            3,
            &[(&[1], &["aozora-bottom-0"]), (&[0], &["aozora-bottom-1"])],
        );
        check_blocks(
            "［＃５字下げ］［＃ここから２字下げ］甲\n乙\n［＃ここで字下げ終わり］",
            3,
            &[(&[0], &["aozora-indent-5"]), (&[1], &["aozora-indent-2"])],
        );
        // 種類の違う指定は、どちらも付ける。
        check_blocks(
            "［＃ここから２字下げ］\n［＃地付き］甲\n［＃改丁］乙\n［＃ここで字下げ終わり］",
            4,
            &[
                (&[0, 1], &["aozora-indent-2"]),
                (&[0], &["aozora-bottom-0"]),
                (&[1], &["aozora-break-leaf"]),
            ],
        );
    }

    #[test]
    fn a_line_note_leaves_the_other_styles_listed_in_the_block() {
        let work = check_blocks(
            "［＃ここから４字下げ、罫囲み］\n甲\n［＃１字下げ］乙\n［＃ここで字下げ終わり］",
            3,
            &[
                (&[0], &["aozora-indent-4", "aozora-box"]),
                (&[1], &["aozora-box"]),
                (&[1], &["aozora-indent-1"]),
            ],
        );
        let kinds: Vec<_> = work.marks.iter().map(|mark| mark.kind).collect();
        assert_eq!(kinds, ["indent", "style", "indent"]);
        check_blocks(
            "［＃ここから罫囲み、４字下げ］\n［＃１字下げ］甲\n［＃ここから２字下げ］\n［＃３字下げ］乙\n丙\n［＃ここで字下げ終わり］\n［＃ここで罫囲み終わり］",
            6,
            &[
                (&[0, 1, 2], &["aozora-box"]),
                (&[0], &["aozora-indent-1"]),
                (&[2], &["aozora-indent-2"]),
                (&[1], &["aozora-indent-3"]),
            ],
        );
    }

    #[test]
    fn a_bottom_note_inside_a_line_does_not_replace_the_block() {
        let text = "［＃ここから地付き］\n甲［＃地から１字上げ］乙\n［＃ここで地付き終わり］";
        let work = convert_text(text);
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| (mark.chars.clone(), mark.whole))
            .collect();
        assert_eq!(marks, [(0..2, true), (1..2, false)]);
        check_reports(&work, &[]);
        check_counts(text, [3, 0, 0]);
    }

    #[test]
    fn a_block_whose_paragraphs_all_have_line_notes_has_no_target() {
        let (open, close) = ("［＃ここから２字下げ］", "［＃ここで字下げ終わり］");
        let text = format!("{open}\n［＃５字下げ］甲乙\n{close}");
        let work = convert_text(&text);
        let marks: Vec<_> = work
            .marks
            .iter()
            .map(|mark| (mark.chars.clone(), mark.kind))
            .collect();
        assert_eq!(marks, [(0..1, "note"), (0..2, "indent"), (1..2, "note")]);
        let reason = "範囲の中のどの段落にも、行に付く字下げか地付きがあります";
        check_reports(
            &work,
            &[
                (NO_TARGET, open, reason, 1, 1..12),
                (NO_TARGET, close, reason, 3, 1..13),
            ],
        );
        check_counts(&text, [1, 2, 0]);
    }

    #[test]
    fn breaks_are_attached_to_the_next_paragraph_or_heading() {
        let work = check_blocks(
            "甲\n［＃改丁］\n\n［＃ページの左右中央］\n\n　乙［＃「乙」は大見出し］\n丙",
            3,
            &[
                (&[1], &["aozora-break-leaf"]),
                (&[1], &["aozora-page-middle"]),
            ],
        );
        assert!(work.marks.iter().all(|mark| mark.kind == "break"));
        for text in [
            "甲［＃改見開き］\n\n乙\n丙",
            "甲［＃改見開き］　\n乙",
            "甲［＃改見開き］丁\n乙",
        ] {
            check_blocks(text, 1, &[(&[1], &["aozora-break-spread"])]);
        }
        check_blocks(
            "［＃改段］\n［＃改丁］［＃ページの左右中央］甲",
            3,
            &[
                (&[0], &["aozora-break-column"]),
                (&[0], &["aozora-break-leaf"]),
                (&[0], &["aozora-page-middle"]),
            ],
        );
        check_blocks(
            "［＃改丁］\n［＃改丁］\n甲",
            2,
            &[
                (&[0], &["aozora-break-leaf"]),
                (&[0], &["aozora-break-leaf"]),
            ],
        );
    }

    #[test]
    fn breaks_without_a_paragraph_after_them_are_kept_as_info() {
        let reason = "後ろに段落も見出しもありません";
        let (leaf, middle) = ("［＃改丁］", "［＃ページの左右中央］");
        let work = check_infos(
            &format!("甲\n乙丙{leaf}\n　\n{middle}\n"),
            &[(1, 1..2, "aozora_note", "［＃改丁］［＃ページの左右中央］")],
        );
        check_reports(
            &work,
            &[
                (NO_TARGET, leaf, reason, 2, 3..8),
                (NO_TARGET, middle, reason, 4, 1..12),
            ],
        );
        check_infos(&format!("甲乙\n{leaf}"), &[(0, 1..2, "aozora_note", leaf)]);
        let work = check_infos(leaf, &[]);
        check_reports(&work, &[(NO_TARGET, leaf, reason, 1, 1..6)]);
        check_counts(leaf, [0, 0, 1]);
    }

    #[test]
    fn line_notes_in_a_reading_are_not_attached_to_the_line() {
        for note in ["［＃２字下げ］", "［＃地付き］", "［＃改丁］"] {
            let text = format!("甲《よ{note}》\n乙");
            let work = check_marks(&text, &[(0, 0..1, "ruby"), (0, 0..1, "note")]);
            check_reports(
                &work,
                &[(
                    NO_TARGET,
                    note,
                    "ルビの読みの中の注記は、本文に付けられません",
                    1,
                    4..4 + note.chars().count(),
                )],
            );
        }
    }

    #[test]
    fn blocks_and_text_ranges_are_not_paired() {
        for (open, close) in [
            ("［＃ここから太字］", "［＃太字終わり］"),
            ("［＃太字］", "［＃ここで太字終わり］"),
            ("［＃ここから大見出し］", "［＃大見出し終わり］"),
            ("［＃ここから太字］", "［＃ここで斜体終わり］"),
        ] {
            let work = check_infos(
                &format!("{open}\n甲乙\n{close}"),
                &[
                    (0, 0..1, "aozora_note", open),
                    (0, 1..2, "aozora_note", close),
                ],
            );
            let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
            assert_eq!(codes, [UNPAIRED_NOTE.code; 2]);
        }
    }

    #[test]
    fn a_block_without_a_paragraph_has_no_target() {
        let (open, close) = ("［＃ここから太字］", "［＃ここで太字終わり］");
        for text in [
            format!("甲\n{open}\n\n{close}"),
            format!("甲{open}\n{close}乙"),
            format!("{open}{close}甲"),
            format!("甲{open}乙\n{close}"),
        ] {
            let work = convert_text(&text);
            assert!(work.marks.iter().all(|mark| mark.kind == "note"), "{text}");
            let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
            assert_eq!(codes, [NO_TARGET.code; 2], "{text}");
            check_counts(&text, [0, 2, 0]);
        }
        check_infos(&format!("{open}\n{close}"), &[]);
        check_counts(&format!("{open}\n{close}"), [0, 0, 2]);
        check_counts(&format!("{open}　{close}"), [0, 0, 2]);
    }

    #[test]
    fn a_heading_block_around_one_line_makes_it_a_heading() {
        for (name, level) in [("大見出し", 1), ("中見出し", 2), ("小見出し", 3)] {
            let (open, close) = (
                format!("［＃ここから{name}］"),
                format!("［＃ここで{name}終わり］"),
            );
            for text in [
                format!("{open}\n\n　甲乙\n{close}\n"),
                format!("{open}甲{close}"),
                format!("{open}\n甲{close}"),
            ] {
                let work = check_marks(&text, &[]);
                assert_eq!(work.paragraphs[0].level, level, "{text}");
                check_reports(&work, &[]);
                check_counts(&text, [2, 0, 0]);
            }
        }
        let work = check_marks(
            "甲［＃ここから中見出し］　\n乙\n　［＃ここで中見出し終わり］丙",
            &[],
        );
        let levels: Vec<u8> = work.paragraphs.iter().map(|p| p.level).collect();
        assert_eq!(levels, [0, 2, 0]);
    }

    #[test]
    fn a_heading_block_that_is_not_one_whole_line_is_kept_as_info() {
        let (open, close) = ("［＃ここから中見出し］", "［＃ここで中見出し終わり］");
        for (text, kind) in [
            (format!("{open}\n甲\n乙\n{close}"), UNSUPPORTED_NOTE),
            (format!("{open}甲\n乙{close}"), UNSUPPORTED_NOTE),
            (format!("甲{open}乙{close}"), NO_TARGET),
            (format!("{open}\n甲{close}乙"), NO_TARGET),
        ] {
            let work = convert_text(&text);
            assert!(work.paragraphs.iter().all(|p| p.level == 0), "{text}");
            let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
            assert_eq!(codes, [kind.code; 2], "{text}");
            check_counts(&text, [0, 2, 0]);
        }
    }

    #[test]
    fn a_heading_in_a_block_gets_the_block_style() {
        let work = check_blocks(
            "［＃ここから２字下げ］\n甲［＃「甲」は中見出し］\n乙\n［＃ここで字下げ終わり］",
            3,
            &[(&[0, 1], &["aozora-indent-2"])],
        );
        assert_eq!(work.paragraphs[0].level, 2);
    }

    #[test]
    fn block_notes_in_a_reading_do_not_open_or_close_a_block() {
        let text = "［＃ここから２字下げ］\n甲《よ［＃ここから４字下げ］［＃ここで字下げ終わり］》\n乙\n［＃ここで字下げ終わり］";
        let work = convert_text(text);
        let whole: Vec<_> = work.marks.iter().filter(|mark| mark.whole).collect();
        assert_eq!(whole.len(), 2);
        assert!(whole.iter().all(|mark| mark.source == 0));
        let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
        assert_eq!(codes, [NO_TARGET.code; 2]);
        check_counts(text, [3, 2, 0]);
    }

    #[test]
    fn notes_in_a_reading_do_not_open_or_close_a_range() {
        let text =
            "［＃傍点］甲《よ［＃傍点終わり］［＃太字］み》乙［＃傍点終わり］［＃太字終わり］";
        let work = check_marks(
            text,
            &[
                (0, 0..2, "kenten"),
                (0, 0..1, "ruby"),
                (0, 0..1, "note"),
                (0, 1..2, "note"),
            ],
        );
        let codes: Vec<_> = work.reports.iter().map(|report| report.code).collect();
        assert_eq!(codes, [NO_TARGET.code, NO_TARGET.code, UNPAIRED_NOTE.code]);
        check_counts(text, [3, 3, 0]);
    }

    #[test]
    fn notes_about_a_ruby_are_attached_to_the_nearest_text_with_ruby_before_them() {
        let note = "［＃ルビの「よみ」はママ］";
        for (text, chars) in [
            (format!("甲乙《こう》の丙丁《よみ》を{note}戊《ぼ》"), 3..5),
            (format!("甲乙《こう》丙丁《よみ{note}》"), 2..4),
            (format!("甲乙｜《よみ》{note}丙《へい》"), 1..2),
            (format!("甲乙《》丙{note}"), 0..2),
            (format!("甲乙{note}丙《へい》"), 1..2),
        ] {
            let work = convert_text(&text);
            let mark = work.marks.iter().find(|mark| mark.kind == "remark");
            assert_eq!(mark.unwrap().chars, chars, "{text}");
        }
        let work = convert_text(&format!("甲《こう》\n乙丙{note}"));
        assert_eq!(
            (work.marks[1].paragraph, &work.marks[1].chars),
            (1, &(1..2))
        );
    }

    #[test]
    fn notes_in_a_reading_that_cannot_be_attached_stay_with_the_ruby() {
        let gaiji = "※［＃「口＋世」、21-3］";
        for (text, chars) in [
            (format!("甲折角《|{gaiji}》乙"), 0..3),
            (format!("甲、《{gaiji}》乙"), 1..2),
        ] {
            let work = convert_text(&text);
            let [mark] = &work.marks[..] else {
                panic!("{text}: {:?}", work.marks);
            };
            assert_eq!(mark.chars, chars, "{text}");
            check_counts(&text, [0, 2, 0]);
        }
    }

    #[test]
    fn text_between_unsupported_notes_stays() {
        let work = convert_text("甲［＃割り注］乙［＃改行］丙［＃割り注終わり］丁");
        assert_eq!(work.paragraphs[0].text, "甲乙丙丁");
        assert_eq!(work.reports.len(), 3);
        assert!(
            work.reports
                .iter()
                .all(|report| report.code == UNSUPPORTED_NOTE.code)
        );
    }

    #[test]
    fn notes_are_only_reported_without_any_text() {
        let work = check_infos("［＃謎］\n　［＃「甲」はママ］\n", &[]);
        assert!(work.paragraphs.is_empty());
        check_reports(
            &work,
            &[
                (UNKNOWN_NOTE, "［＃謎］", "書式を読めません", 1, 1..5),
                (
                    NO_TARGET,
                    "［＃「甲」はママ］",
                    "付ける文字が本文にありません",
                    2,
                    2..11,
                ),
            ],
        );
        for report in &work.reports {
            assert!(
                report.message.ends_with("元の書き方は、残せませんでした"),
                "{}",
                report.message
            );
        }
    }

    #[test]
    fn marks_are_returned_in_the_order_of_their_notes() {
        let source = decode("甲".as_bytes()).unwrap();
        let path = ProjectPath::new("a.txt");
        let mut converter = Converter::new(&source, &path);
        // 囲む形の指定は、閉じた順に作られる。
        let mark = |source, paragraph, kind| Mark {
            source,
            paragraph,
            chars: 0..1,
            whole: false,
            kind,
            items: Vec::new(),
        };
        converter.work.marks = vec![
            mark(5, 0, "kenten"),
            mark(0, 0, "style"),
            mark(0, 1, "style"),
        ];
        let order: Vec<(usize, usize)> = converter
            .finish()
            .marks
            .iter()
            .map(|mark| (mark.source, mark.paragraph))
            .collect();
        assert_eq!(order, [(0, 0), (0, 1), (5, 0)]);
    }
}
