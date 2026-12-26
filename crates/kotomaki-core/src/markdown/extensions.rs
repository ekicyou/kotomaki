//! 拡張の記法：波括弧の記法、対応する本文のない脚注の参照、裸の URL を読み、脚注の参照を本文に結びつける。

use super::{Container, Draft, Fragment, FragmentKind};
use crate::model::{Block, BlockKind, FixedId, InlineKind, SourceSpan, SyntaxNote, SyntaxNoteKind};

/// 波括弧の中の項目を区切る空白。
const BLANKS: [char; 2] = [' ', '\t'];

/// 下書きの断片の列の上で、拡張の記法を読む。
pub(super) fn read(source: &str, draft: &mut Draft) {
    for block in &mut draft.blocks {
        let Some(text) = &mut block.text else {
            continue;
        };
        if !source[block.source.start..block.source.end].contains('{') {
            continue;
        }
        let mut reader = Reader {
            source,
            fragments: &text.fragments,
            slots: Vec::new(),
            containers: Vec::new(),
            links: Vec::new(),
            brackets: Vec::new(),
            word: None,
            braces: Vec::new(),
            last_id: None,
        };
        reader.read();
        if let BlockKind::Heading { id, .. } = &mut block.kind
            && let Some((slot, last_id)) = reader.last_id.take()
        {
            *id = Some(FixedId {
                value: source[last_id.start..last_id.end].to_owned(),
                source: last_id,
            });
            reader.slots[slot] = None;
            reader.trim_end();
        }
        let Reader { slots, braces, .. } = reader;
        text.fragments = joined(slots);
        drop_notes(&mut block.notes, &braces);
        block.notes.extend(
            braces
                .into_iter()
                .flat_map(|brace| brace.classes)
                .map(|source| SyntaxNote {
                    kind: SyntaxNoteKind::ClassSpec,
                    source,
                }),
        );
    }
}

/// 記法として読む波括弧。
struct Brace {
    source: SourceSpan,
    /// `#` を除いた ID の範囲。
    id: Option<SourceSpan>,
    /// `.` を含めたクラスの範囲。
    classes: Vec<SourceSpan>,
}

/// `#id` と `.class` だけからなる波括弧を、`{` の位置から読む。
fn read_brace(source: &str, start: usize) -> Option<Brace> {
    let mut id = None;
    let mut classes = Vec::new();
    let mut at = start + 1;
    loop {
        let rest = source[at..].trim_start_matches(BLANKS);
        at = source.len() - rest.len();
        if rest.starts_with('}') {
            break;
        }
        let end = at + rest.find([' ', '\t', '{', '}', '\r', '\n'])?;
        let item = SourceSpan { start: at, end };
        let name = SourceSpan { start: at + 1, end };
        match rest.as_bytes()[0] {
            b'#' if name.start < end && id.is_none() => id = Some(name),
            // `{...}` は、省略を表す文字として読む。
            b'.' if name.start < end && !rest[1..].starts_with('.') => classes.push(item),
            _ => return None,
        }
        at = end;
    }
    (id.is_some() || !classes.is_empty()).then_some(Brace {
        source: SourceSpan { start, end: at + 1 },
        id,
        classes,
    })
}

/// 断片の列を頭から読み、波括弧の記法を除いた列を作る。
struct Reader<'a> {
    source: &'a str,
    fragments: &'a [Fragment],
    /// 読んだ断片。`None` は、捨てたものと、アンカーを置くかもしれない場所。
    slots: Vec<Option<Fragment>>,
    /// 開いている入れ物。外側から。
    containers: Vec<OpenContainer>,
    /// 開いているリンク。外側から。
    links: Vec<OpenLink>,
    /// 対になっていない `[`。
    brackets: Vec<OpenBracket>,
    /// 最後に読み終えた `[語]`。
    word: Option<Word>,
    /// 記法として読んだ波括弧。
    braces: Vec<Brace>,
    /// 末尾の波括弧にある ID の範囲と、そのアンカーの場所。
    last_id: Option<(usize, SourceSpan)>,
}

struct OpenContainer {
    /// 始めの断片の場所。波括弧の中で始まったものは `None`。
    slot: Option<usize>,
    /// 強調などの記号のバイト数。
    symbol: usize,
}

struct OpenLink {
    source: SourceSpan,
    /// リンクの前に空けた場所。
    head: usize,
}

struct OpenBracket {
    at: usize,
    slot: usize,
}

/// 直後に波括弧を書ける `[語]`。
struct Word {
    end: usize,
    /// 語の頭のアンカーを置く場所。角括弧の語では `[` の場所。
    head: usize,
    /// 角括弧の語の `]` の場所。
    closing: Option<usize>,
}

impl Reader<'_> {
    fn read(&mut self) {
        let fragments = self.fragments;
        let mut index = 0;
        let mut from = 0;
        while let Some(fragment) = fragments.get(index) {
            if !matches!(fragment.kind, FragmentKind::Verbatim) || self.in_autolink() {
                self.keep(fragment);
                index += 1;
                continue;
            }
            let SourceSpan { start, end } = fragment.source;
            let start = start.max(from);
            let Some(before) = self.source[start..end].find(['[', ']', '{']) else {
                self.push_verbatim(start, end);
                index += 1;
                continue;
            };
            let at = start + before;
            self.push_verbatim(start, at);
            from = at + 1;
            if self.source.as_bytes()[at] == b'{'
                && let Some((brace, last)) = self.brace(index, at)
            {
                from = brace.source.end;
                self.accept(brace, &fragments[index..=last]);
                let rest = &self.source[from..fragments[last].source.end];
                if last + 1 < fragments.len() || !rest.trim_start_matches(BLANKS).is_empty() {
                    self.last_id = None;
                }
                index = last;
                continue;
            }
            match self.source.as_bytes()[at] {
                b'[' => self.brackets.push(OpenBracket {
                    at,
                    slot: self.slots.len(),
                }),
                b']' => self.close_bracket(at),
                _ => {}
            }
            self.push_verbatim(at, from);
        }
    }

    /// `<https://…>` の中かどうか。URL の文字は、エスケープもできないので記法として読まない。
    fn in_autolink(&self) -> bool {
        self.links
            .last()
            .is_some_and(|link| self.source[link.source.start..].starts_with('<'))
    }

    /// 記法として読める波括弧と、その `}` がある断片の番号。index は `{` がある断片の番号。
    ///
    /// `}` がコードなどの要素の途中にあるときと、波括弧の片方の端だけがリンクの中にあるときは読まない。
    /// 残りの文字に対応する断片を作れないためである。
    fn brace(&self, index: usize, start: usize) -> Option<(Brace, usize)> {
        let brace = read_brace(self.source, start)?;
        let end = brace.source.end;
        if self.links.last().is_some_and(|link| link.source.end < end) {
            return None;
        }
        for (last, fragment) in self.fragments.iter().enumerate().skip(index) {
            let span = fragment.source;
            match fragment.kind {
                FragmentKind::Open(Container::Inline(_)) if span.end > end => return None,
                FragmentKind::Open(_) | FragmentKind::Close => {}
                FragmentKind::Verbatim if span.start < end && end <= span.end => {
                    return Some((brace, last));
                }
                _ if end <= span.end => return None,
                _ => {}
            }
        }
        None
    }

    /// 波括弧を記法として読み、中の断片を捨てる。
    ///
    /// 強調などの片方の記号だけが波括弧の中にあるときは、強調として読まず、外にある記号を文字に戻す。
    fn accept(&mut self, brace: Brace, inside: &[Fragment]) {
        for fragment in inside {
            match &fragment.kind {
                FragmentKind::Open(container) => self.containers.push(OpenContainer {
                    slot: None,
                    symbol: self.symbol(container, fragment.source),
                }),
                FragmentKind::Close => {
                    if let Some(open) = self.containers.pop()
                        && let Some(slot) = open.slot
                        && let Some(mark) = &mut self.slots[slot]
                    {
                        mark.source.end = mark.source.start + open.symbol;
                        mark.kind = FragmentKind::Verbatim;
                    }
                }
                _ => {}
            }
        }
        let head = match self.word.take() {
            Some(word) if word.end == brace.source.start => {
                self.slots[word.head] = None;
                if let Some(closing) = word.closing {
                    self.slots[closing] = None;
                }
                word.head
            }
            _ => {
                self.slots.push(None);
                self.slots.len() - 1
            }
        };
        self.last_id = brace.id.map(|id| (head, id));
        if let Some(id) = brace.id {
            self.slots[head] = Some(Fragment {
                source: brace.source,
                kind: FragmentKind::Atom(InlineKind::Anchor {
                    id: self.source[id.start..id.end].to_owned(),
                }),
            });
        }
        self.braces.push(brace);
    }

    fn keep(&mut self, fragment: &Fragment) {
        match &fragment.kind {
            FragmentKind::Open(container) => {
                if matches!(container, Container::Inline(_)) {
                    self.links.push(OpenLink {
                        source: fragment.source,
                        head: self.slots.len(),
                    });
                    self.slots.push(None);
                }
                self.containers.push(OpenContainer {
                    slot: Some(self.slots.len()),
                    symbol: self.symbol(container, fragment.source),
                });
            }
            FragmentKind::Close => {
                if let Some(OpenContainer { slot: None, symbol }) = self.containers.pop() {
                    let end = fragment.source.end;
                    self.push_verbatim(end - symbol, end);
                    return;
                }
                if let Some(link) = self.links.pop_if(|link| link.source == fragment.source) {
                    self.word = Some(Word {
                        end: link.source.end,
                        head: link.head,
                        closing: None,
                    });
                }
            }
            _ => {}
        }
        self.slots.push(Some(fragment.clone()));
    }

    fn close_bracket(&mut self, at: usize) {
        let Some(open) = self.brackets.pop() else {
            return;
        };
        if !is_footnote_reference(&self.source[open.at + 1..at]) {
            self.word = Some(Word {
                end: at + 1,
                head: open.slot,
                closing: Some(self.slots.len()),
            });
        }
    }

    fn symbol(&self, container: &Container, span: SourceSpan) -> usize {
        match container {
            Container::Inline(_) => 0,
            Container::Mark(SyntaxNoteKind::Strong) => 2,
            Container::Mark(SyntaxNoteKind::Strikethrough)
                if self.source[span.start..].starts_with("~~") =>
            {
                2
            }
            Container::Mark(_) => 1,
        }
    }

    fn push_verbatim(&mut self, start: usize, end: usize) {
        if start < end {
            self.slots.push(Some(Fragment {
                source: SourceSpan { start, end },
                kind: FragmentKind::Verbatim,
            }));
        }
    }

    /// 論理テキストの末尾になる空白を除く。
    fn trim_end(&mut self) {
        for slot in self.slots.iter_mut().rev() {
            let Some(fragment) = slot else {
                continue;
            };
            let span = &mut fragment.source;
            let written = match &fragment.kind {
                FragmentKind::Verbatim => &self.source[span.start..span.end],
                FragmentKind::Replaced(value) => value,
                FragmentKind::Break { hard: true }
                | FragmentKind::Atom(InlineKind::Code { .. }) => {
                    return;
                }
                _ => continue,
            };
            let kept = written.trim_end_matches(BLANKS).len();
            if kept > 0 {
                if matches!(fragment.kind, FragmentKind::Verbatim) {
                    span.end = span.start + kept;
                }
                return;
            }
            *slot = None;
        }
    }
}

/// 角括弧の中身が、脚注の参照の `^名前` かどうか。
fn is_footnote_reference(inside: &str) -> bool {
    let Some(label) = inside.strip_prefix('^') else {
        return false;
    };
    let mut escaped = false;
    !label.trim_ascii().is_empty()
        && label.bytes().all(|byte| {
            let ends = matches!(byte, b'\r' | b'\n') || !escaped && matches!(byte, b'[' | b']');
            escaped = !escaped && byte == b'\\';
            !ends
        })
}

/// 残った断片の列。ソースで続いている文字は1つの断片にする。
fn joined(slots: Vec<Option<Fragment>>) -> Vec<Fragment> {
    let mut fragments: Vec<Fragment> = Vec::new();
    for fragment in slots.into_iter().flatten() {
        match fragments.last_mut() {
            Some(last)
                if last.kind == FragmentKind::Verbatim
                    && fragment.kind == FragmentKind::Verbatim
                    && last.source.end == fragment.source.start =>
            {
                last.source.end = fragment.source.end;
            }
            _ => fragments.push(fragment),
        }
    }
    fragments
}

/// 端が波括弧の中にある所見を除く。波括弧の全体を含む所見は残す。braces は書かれた順。
fn drop_notes(notes: &mut Vec<SyntaxNote>, braces: &[Brace]) {
    let inside = |at: usize| {
        let after = braces.partition_point(|brace| brace.source.end <= at);
        braces
            .get(after)
            .is_some_and(|brace| brace.source.start < at)
    };
    notes.retain(|note| !inside(note.source.start) && !inside(note.source.end));
}

/// 脚注の参照を、同じファイルの脚注のブロックに結びつける。
pub(super) fn bind_footnotes(_blocks: &mut [Block]) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use crate::model::{LogicalText, ParsedFile, SyntaxNoteKind, TextHit};
    use SyntaxNoteKind::{ClassSpec, Emphasis, Strong};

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

    /// アンカーの位置に `<ID>` を入れた論理テキスト。見出しの固定ID は、頭に `ID: ` として付ける。
    fn marked(source: &str) -> Vec<String> {
        parse(source)
            .blocks()
            .iter()
            .filter_map(|block| {
                let text = block.text.as_ref()?;
                let mut marked = text.as_str().to_owned();
                for inline in text.inlines().iter().rev() {
                    if let InlineKind::Anchor { id } = &inline.kind {
                        assert_eq!(inline.range.start, inline.range.end);
                        marked.insert_str(inline.range.start, &format!("<{id}>"));
                    }
                }
                if let BlockKind::Heading { id: Some(id), .. } = &block.kind {
                    assert_eq!(id.value, source[id.source.start..id.source.end]);
                    marked.insert_str(0, &format!("{}: ", id.value));
                }
                Some(marked)
            })
            .collect()
    }

    fn assert_marked(cases: &[(&str, &str)]) {
        for (source, expected) in cases {
            assert_eq!(marked(source), [*expected], "{source:?}");
        }
    }

    fn assert_plain(sources: &[&str]) {
        for source in sources {
            assert_eq!(marked(source), [*source]);
            assert!(notes(source).is_empty(), "{source:?}");
        }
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

    fn note(kind: SyntaxNoteKind, written: &str) -> (SyntaxNoteKind, String) {
        (kind, written.to_owned())
    }

    fn undefined(label: &str, written: &str) -> (SyntaxNoteKind, String) {
        let label = label.to_owned();
        note(SyntaxNoteKind::UndefinedLinkReference { label }, written)
    }

    /// 要素ごとの、種類の名前と、論理テキストの文字と、ソースの文字。
    fn inlines(source: &str) -> Vec<(&'static str, String, String)> {
        texts(&parse(source))
            .into_iter()
            .flat_map(|text| {
                text.inlines().iter().map(|inline| {
                    (
                        inline.kind.name(),
                        text.as_str()[inline.range.start..inline.range.end].to_owned(),
                        source[inline.source.start..inline.source.end].to_owned(),
                    )
                })
            })
            .collect()
    }

    #[test]
    fn an_id_in_a_text_is_an_anchor_without_width() {
        assert_marked(&[
            ("要点である。{#point}次。", "要点である。<point>次。"),
            ("{#頭}文", "<頭>文"),
            ("文{#a}", "文<a>"),
            ("文{#a}{#b}字", "文<a><b>字"),
            ("文 {#a} 字", "文 <a> 字"),
            ("文{ \t#a \t}字", "文<a>字"),
            ("{#a}", "<a>"),
            ("{{#a}}", "{<a>}"),
            ("{x {#a}", "{x <a>"),
            ("a\\\\{#b}", "a\\<b>"),
        ]);
        assert_eq!(
            inlines("文{ #a .b }字"),
            [("anchor", String::new(), "{ #a .b }".to_owned())]
        );
    }

    #[test]
    fn an_id_is_kept_as_written() {
        for id in [
            "a",
            "A-1_b.c",
            "図１",
            "#",
            "a#b",
            "a.b=c",
            "a\u{3000}b",
            "か\u{3099}",
            "*",
            "a*b*c",
            "a__b__",
            "~~a~~",
            "a`b`",
            "a<b>c</b>",
            "&amp;",
            "a\\_b",
            "a\\\\",
            "[a](b)",
            "![a](b)",
            "[a][b]",
            "\"a\"",
            "<http://a.b>",
        ] {
            let source = format!("前{{#{id}}}後\n");
            assert_eq!(marked(&source), [format!("前<{id}>後")]);
            assert!(notes(&source).is_empty(), "{source}");
            assert_eq!(inlines(&source).len(), 1, "{source}");
            let source = format!("# 前 {{#{id}}}\n");
            assert_eq!(marked(&source), [format!("{id}: 前")]);
            assert!(notes(&source).is_empty(), "{source}");
            assert!(inlines(&source).is_empty(), "{source}");
        }
    }

    #[test]
    fn braces_that_are_not_the_notation_stay_as_text() {
        assert_plain(&[
            "{name}",
            "{a=b}",
            "x{a=b}y",
            "[語]{name}",
            "[語]{}",
            "{}",
            "{ }",
            "{...}",
            "{.}",
            "{#}",
            "{# a}",
            "{#a #b}",
            "{#a b}",
            "{#a b=c}",
            "{@ #a}",
            "{@}",
            "{#a{b}",
            "{#a",
            "#a}",
            "{\u{3000}#a}",
            "{#a\u{3000}.b c}",
            "｛#a｝",
            "｛＃a｝",
            "{＃a}",
            "{#a｝",
            "{．a}",
            "{{include a.md}}",
        ]);
        for (source, expected) in [
            ("\\{#a}", "{#a}"),
            ("{\\#a}", "{#a}"),
            ("{#a\\}", "{#a}"),
            ("&#123;#a}", "{#a}"),
            ("{#a&#125;", "{#a}"),
            ("\\[a]\\{.b}", "[a]{.b}"),
            ("{#a\nb}", "{#a b}"),
            ("{#a\n}", "{#a }"),
            ("> {#a\n> .b}", "{#a .b}"),
            ("{#a\\\n}", "{#a\n}"),
        ] {
            assert_eq!(marked(source), [expected], "{source:?}");
            assert!(notes(source).is_empty(), "{source:?}");
        }
    }

    #[test]
    fn a_class_leaves_only_a_note() {
        for (source, text, classes) in [
            ("重要{.red}と", "重要と", vec![".red"]),
            ("a{.b .c-d}", "a", vec![".b", ".c-d"]),
            ("a{.b #c .d}e", "a<c>e", vec![".b", ".d"]),
            ("a{.赤*x*}", "a", vec![".赤*x*"]),
            ("[重要]{.red}と", "重要と", vec![".red"]),
            ("# 題 {#a .b}", "a: 題", vec![".b"]),
            ("# 題{.b}", "題", vec![".b"]),
        ] {
            assert_eq!(marked(source), [text], "{source}");
            let expected: Vec<_> = classes
                .into_iter()
                .map(|class| note(ClassSpec, class))
                .collect();
            assert_eq!(notes(source), expected, "{source}");
        }
    }

    #[test]
    fn an_id_at_the_end_of_a_heading_line_is_its_fixed_id() {
        assert_marked(&[
            ("# 題 {#a}", "a: 題"),
            ("# 題{#a}", "a: 題"),
            ("# 題 \t {#a} \t", "a: 題"),
            ("## 題 {#a} ##", "a: 題"),
            ("## 題 {#a} ##  ", "a: 題"),
            ("# {#a}", "a: "),
            ("題 {#a}\n===", "a: 題"),
            ("題 {#a}  \n---", "a: 題"),
            ("題\n続き {#a}\n===", "a: 題続き"),
            ("題\n{#a}\n===", "a: 題"),
            ("> # 題 {#a}", "a: 題"),
            ("- # 題 {#a}", "a: 題"),
            ("# 題\u{3000}{#a}", "a: 題\u{3000}"),
            ("# 題&#32;{#a}", "a: 題"),
            ("# 題 <b> {#a}", "a: 題"),
            ("# `c` {#a}", "a: \u{FFFC}"),
            ("# 題 {#a} {#b}", "b: 題<a>"),
            ("# 題 {.x} {#b}", "b: 題"),
            ("# [題](u) {#a}", "a: 題"),
            ("# **題** {#a}", "a: 題"),
        ]);
    }

    #[test]
    fn an_id_elsewhere_in_a_heading_is_an_anchor() {
        assert_marked(&[
            ("# 題 {#a} 続き", "題 <a> 続き"),
            ("# 題 {#a}#", "題 <a>#"),
            ("# 題 {#a} \\#", "題 <a> #"),
            ("# *題 {#a}*", "題 <a>"),
            ("# [題 {#a}](u)", "題 <a>"),
            ("# 題 {#a}`c`", "題 <a>\u{FFFC}"),
            ("# 題 {#a}<!-- b -->", "題 <a>"),
            ("題 {#a}\n続き\n===", "題 <a>続き"),
            ("# 題 {#a} {.b}", "題 <a> "),
            ("# 題 {#a} {b}", "題 <a> {b}"),
        ]);
    }

    #[test]
    fn a_heading_without_an_id_does_not_get_one() {
        for source in [
            "# 題\n",
            "# intro\n",
            "題\n===\n",
            "# 題 {name}\n",
            "# 題 \\{#a}\n",
            "# 題 `{#a}`\n",
            "# 題 {.b}\n",
        ] {
            let file = parse(source);
            assert!(
                matches!(file.blocks()[0].kind, BlockKind::Heading { id: None, .. }),
                "{source}"
            );
        }
        assert_eq!(strings("# 題 {name}\n"), ["題 {name}"]);
    }

    #[test]
    fn an_id_after_a_word_goes_to_the_head_of_the_word() {
        assert_marked(&[
            ("前[語]{#a}後", "前<a>語後"),
            ("前[*語*字]{#a}後", "前<a>語字後"),
            ("前 *[語*字]{#a}後", "前 <a>語字後"),
            ("前[日\n本]{#a}後", "前<a>日本後"),
            ("前[語[x]y]{#a}後", "前<a>語[x]y後"),
            ("前[語[x]{#a}y]{#b}後", "前<b>語<a>xy後"),
            ("前[]{#a}後", "前<a>後"),
            ("前[語]{#a}{#b}後", "前<a>語<b>後"),
            ("前[語](u){#a}後", "前<a>語後"),
            ("前[語](#u){#a}後", "前<a>語後"),
            ("前<https://a.b>{#a}後", "前<a>https://a.b後"),
            ("前[[語](u)]{#a}後", "前<a>語後"),
            ("前[語] {#a}後", "前[語] <a>後"),
            ("前[語]\n{#a}後", "前[語]<a>後"),
            ("前 *[語]*{#a}後", "前 [語]<a>後"),
            ("前\\[語]{#a}後", "前[語]<a>後"),
            ("前[語\\]{#a}後", "前[語]<a>後"),
            ("前語]{#a}後", "前語]<a>後"),
            ("前`[語]`{#a}後", "前\u{FFFC}<a>後"),
            ("前![語](u){#a}後", "前<a>後"),
            ("# 題 [語]{#a}", "a: 題 語"),
            ("# 題 [語]{#a}後", "題 <a>語後"),
        ]);
        for written in ["[語][参]", "[参][]", "[参]"] {
            let source = format!("前{written}{{#a}}後\n\n[参]: u\n");
            let word = &written[1..written.find(']').unwrap()];
            assert_eq!(marked(&source), [format!("前<a>{word}後")]);
        }
        assert_eq!(
            inlines("[語](u){#a}"),
            [
                ("link", "語".to_owned(), "[語](u)".to_owned()),
                ("anchor", String::new(), "{#a}".to_owned()),
            ]
        );
    }

    #[test]
    fn a_footnote_reference_is_not_a_word() {
        assert_marked(&[
            ("前[^a]{#b}後", "前[^a]<b>後"),
            ("前[^a b]{#b}後", "前[^a b]<b>後"),
            ("前[^a\\[]{#b}後", "前[^a[]<b>後"),
            ("前[^]{#b}後", "前<b>^後"),
            ("前[^a[x]]{#b}後", "前<b>^a[x]後"),
            ("前[a^b]{#b}後", "前<b>a^b後"),
        ]);
        assert_eq!(marked("前[^a]{#b}後\n\n[^a]: 注\n")[0], "前<b>後");
    }

    #[test]
    fn code_html_and_alternative_texts_are_not_read() {
        for (source, text) in [
            ("`{#a}`", "\u{FFFC}"),
            ("<b title=\"{#a}\">x", "x"),
            ("x<!-- {#a} -->", "x"),
            ("<https://a.b/{#c}>", "https://a.b/{#c}"),
            ("[x](u{#a}v)", "x"),
            ("[x](u \"{#a}\")", "x"),
        ] {
            assert_eq!(marked(source), [text], "{source}");
        }
        let file = parse("![x{#a}y{.b}](u)");
        let [inline] = texts(&file)[0].inlines() else {
            panic!("{file:?}");
        };
        let InlineKind::Image(image) = &inline.kind else {
            panic!("{inline:?}");
        };
        assert_eq!(image.alt, "x{#a}y{.b}");
        assert!(file.notes().is_empty());
        assert!(strings("```\n{#a}\n```\n\n    {#b}\n\n<div>\n{#c}\n</div>\n").is_empty());
    }

    #[test]
    fn what_is_written_around_the_braces_keeps_its_meaning() {
        assert_marked(&[
            ("*甲{#a}乙*", "甲<a>乙"),
            ("[甲{#a}乙](u)", "甲<a>乙"),
            ("[甲{#a}乙][参]\n\n[参]: u", "甲<a>乙"),
            ("甲\\*{#a}\\*乙&amp;", "甲*<a>*乙&"),
            ("甲\n{#a}\n乙", "甲<a>乙"),
            ("a\n{#a}\nb", "a <a>b"),
            ("a{#a}  \nb", "a<a>\nb"),
            ("a{#x}\\\nb", "a<x>\nb"),
        ]);
        assert_eq!(notes("*甲{#a}乙*"), [note(Emphasis, "*甲{#a}乙*")]);
        assert_eq!(
            inlines("[甲{#a}乙](u)")[0],
            ("link", "甲乙".to_owned(), "[甲{#a}乙](u)".to_owned())
        );
        assert_eq!(
            notes("[甲{#a}乙][無い]"),
            [undefined("無い", "[甲{#a}乙][無い]")]
        );
    }

    #[test]
    fn a_mark_with_one_end_inside_the_braces_is_plain_text() {
        for (source, expected, left) in [
            ("{#a*b}c*d", "<a*b>c*d", vec![]),
            ("甲*乙{#a*b}丙", "甲*乙<a*b>丙", vec![]),
            ("{#a**b}c**d", "<a**b>c**d", vec![]),
            ("x __y{#__}z", "x __y<__>z", vec![]),
            ("{#a~~b}c~~d", "<a~~b>c~~d", vec![]),
            ("{#a~b}c~d", "<a~b>c~d", vec![]),
            ("{#a*b}c{#d*e}", "<a*b>c<d*e>", vec![]),
            ("*甲**乙{#a**b}丙*", "甲**乙<a**b>丙", vec![Emphasis]),
            ("***甲{#a*b}乙**", "*甲<a*b>乙", vec![Strong]),
            ("*[語]{#x}*z{#x*y}*", "<x>語*z<x*y>", vec![Emphasis]),
            ("# 題 {#a*b}*", "題 <a*b>*", vec![]),
            ("# *題 {#a*b}", "a*b: *題", vec![]),
        ] {
            assert_eq!(marked(source), [expected], "{source}");
            let found: Vec<_> = notes(source).into_iter().map(|(kind, _)| kind).collect();
            assert_eq!(found, left, "{source}");
        }
    }

    #[test]
    fn braces_that_end_inside_another_element_are_text() {
        for (source, expected, elements) in [
            ("x {#a`b}c`d", "x {#a\u{FFFC}d", vec!["code"]),
            ("x{#a<b title=\"}\">c", "x{#ac", vec!["raw-html"]),
            ("x{#a![b}c](d)e", "x{#ae", vec!["image"]),
            ("x{#a[b}c](d)e", "x{#ab}ce", vec!["link"]),
            ("x{#a[b](c}d)e", "x{#abe", vec!["link"]),
            ("x[y{#a](u)b}z", "xy{#ab}z", vec!["link"]),
            ("x{#a<https://b}c>d", "x{#ahttps://b}cd", vec!["link"]),
            ("x{#a`b}{#c}`d", "x{#a\u{FFFC}d", vec!["code"]),
            ("x{#a`b}c`{#d}", "x{#a\u{FFFC}<d>", vec!["code", "anchor"]),
        ] {
            assert_eq!(marked(source), [expected], "{source}");
            let found: Vec<_> = inlines(source).into_iter().map(|(name, ..)| name).collect();
            assert_eq!(found, elements, "{source}");
        }
    }

    #[test]
    fn notes_inside_the_braces_are_dropped() {
        for source in [
            "甲{#a*b*__c__~d~}乙",
            "甲{#[a][b]}乙",
            "甲{#[a][]}乙",
            "甲{#![*a*](b)}乙",
            "甲[x{#a][b]c}乙",
            "甲{#a[b][c}d]乙",
        ] {
            assert!(notes(source).is_empty(), "{source}: {:?}", notes(source));
            assert_eq!(inlines(source).len(), 1, "{source}");
        }
        assert_eq!(
            notes("[a][b]{#[c][d]}[e][f]"),
            [undefined("b", "[a][b]"), undefined("f", "[e][f]"),]
        );
    }

    #[test]
    fn cells_items_and_quotes_are_read_one_by_one() {
        let source = "| a{#x} | [b]{#y} {.z} | {#a | b} |\n|-|-|-|-|\n| {#p\\|q}c |\n\n\
                      - 項{#i}\n  > 引{#j}用\n  > [続\n  > き]{#k}\n\n[^n]: 注{#l}\n";
        assert_eq!(
            marked(source),
            [
                "a<x>",
                "<y>b ",
                "{#a",
                "b}",
                "<p\\|q>c",
                "",
                "",
                "",
                "項<i>",
                "引<j>用<k>続き",
                "注<l>"
            ]
        );
    }

    #[test]
    fn positions_skip_the_braces() {
        let source = "\u{FEFF}前{#a}後[語]{.b}\n";
        let file = parse(source);
        let text = texts(&file)[0];
        assert_eq!(text.as_str(), "前後語");
        let written: Vec<_> = text
            .segments()
            .iter()
            .map(|segment| &source[segment.source.start..segment.source.end])
            .collect();
        assert_eq!(written, ["前", "後", "語"]);
        let brace = source.find('{').unwrap();
        assert_eq!(text.from_source(brace), TextHit::Outside { next: 3 });
    }

    #[test]
    fn line_ends_do_not_change_the_result() {
        let source = "# 題 {#a}\n\n甲{#b}\n[乙\n丙]{#c .d}\n{#e\nf}\n\n題\n二 {#g*} \n===\n\n> *a{#h*i}\n> b\n";
        let crlf = source.replace('\n', "\r\n");
        assert_eq!(marked(source), marked(&crlf));
        assert_eq!(notes(source)[0], note(ClassSpec, ".d"));
        assert_eq!(notes(source).len(), notes(&crlf).len());
    }

    #[test]
    fn reads_long_runs_of_symbols() {
        for unit in [
            "{",
            "{#a",
            "{#a ",
            "{.a .b ",
            "[",
            "[a",
            "[^a",
            "[a]{",
            "[a]{#b}",
            "{#a} ",
            "{#a*b}*",
            "*a{#b*}",
            "{#a`b}`",
            "{#[a][b]}",
            "[a]{#b*}[c](d)*",
        ] {
            for head in ["", "# "] {
                let source = format!("{head}{}", unit.repeat(100_000 / unit.len()));
                assert!(!parse(&source).blocks().is_empty());
            }
        }
    }
}
