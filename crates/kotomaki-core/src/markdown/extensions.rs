//! 拡張の記法：波括弧の記法、対応する本文のない脚注の参照、裸の URL を読み、脚注の参照を本文に結びつける。

use std::collections::{BTreeMap, BTreeSet};

use pulldown_cmark::{Options, Parser};

use super::{Container, Draft, DraftBlock, Fragment, FragmentKind};
use crate::model::{
    Attribute, AttributeScope, Block, BlockId, BlockKind, FixedId, InlineKind, SourceSpan,
    SyntaxNote, SyntaxNoteKind,
};

/// 波括弧の中の項目を区切る空白。
const BLANKS: [char; 2] = [' ', '\t'];

/// 「指示」に当たる属性の名前。本文には書けない。
const INSTRUCTIONS: [&str; 7] = ["class", "ruby", "kenten", "tcy", "nobreak", "index", "abbr"];

/// 裸の URL の始まり。
const SCHEMES: [&str; 2] = ["http://", "https://"];

/// 下書きの断片の列の上で、拡張の記法を読む。URL は、波括弧の記法と脚注の参照を読んで残った文字から読む。
pub(super) fn read(source: &str, draft: &mut Draft) {
    for block in &mut draft.blocks {
        if block.text.is_none() {
            continue;
        }
        let written = &source[block.source.start..block.source.end];
        if written.contains('{') || written.contains("[^") {
            read_symbols(source, block);
        }
        if SCHEMES.iter().any(|scheme| written.contains(scheme)) {
            read_urls(source, block);
        }
    }
}

/// 波括弧の記法と、対応する本文のない脚注の参照を読む。
fn read_symbols(source: &str, block: &mut DraftBlock) {
    if let Some(text) = &mut block.text {
        let mut reader = Reader {
            source,
            fragments: &text.fragments,
            places: places(&text.fragments),
            grammar: Grammar::new(source, block.source),
            in_table: block.kind == BlockKind::TableCell,
            slots: Vec::new(),
            containers: Vec::new(),
            links: Vec::new(),
            brackets: Vec::new(),
            word: None,
            braces: Vec::new(),
            slips: Vec::new(),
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
        let Reader {
            grammar,
            slots,
            braces,
            slips,
            ..
        } = reader;
        let text_end = text.fragments.last().map_or(0, |last| last.source.end);
        let malformed = malformed(grammar.source, text_end, &slips, &braces);
        text.fragments = joined(slots.into_iter().flatten());
        drop_notes(&mut block.notes, &braces);
        block.notes.extend(malformed);
        block
            .notes
            .extend(braces.into_iter().flat_map(|brace| brace.notes));
    }
}

/// range が `#id` と `.class` の波括弧と空白だけなら、ID を持つ波括弧の範囲と、その固定ID の列を返す。
pub(super) fn ids_in_braces(source: &str, range: SourceSpan) -> Option<Vec<(SourceSpan, FixedId)>> {
    let grammar = Grammar::new(source, range);
    let mut ids = Vec::new();
    let mut at = grammar.skip_blanks(range.start);
    while at < range.end {
        if !grammar.source[at..].starts_with('{') {
            return None;
        }
        let brace = grammar.brace(at, false)?;
        if let Some(id) = brace.id {
            let value = source[id.start..id.end].to_owned();
            ids.push((brace.source, FixedId { value, source: id }));
        }
        at = grammar.skip_blanks(brace.source.end);
    }
    Some(ids)
}

/// 記法として読む波括弧。
struct Brace {
    source: SourceSpan,
    /// `#` を除いた ID の範囲。
    id: Option<SourceSpan>,
    scope: AttributeScope,
    attributes: Vec<Attribute>,
    /// 共通モデルに載せない項目の所見。
    notes: Vec<SyntaxNote>,
}

/// 波括弧の中の1つの項目。
enum Item<'a> {
    /// `#` を除いた ID の範囲。
    Id(SourceSpan),
    Class,
    /// value は、引用符を含めたソースの文字。
    Attribute {
        name: &'a str,
        value: &'a str,
    },
}

/// 1つのブロックの中で、波括弧の中身をソースから読む。
///
/// 値には `{` を書けるので、`[a]{y=[a]{y=…` では、どの `{` から読んでも同じ所を通る。
/// 読んだ所を覚えて、読む時間を長さに比例させる。
struct Grammar<'a> {
    /// ファイルの頭からブロックの終わりまで。
    source: &'a str,
    /// 引用符のない値を終わらせる文字の位置。
    stops: Vec<usize>,
    /// 項目の終わりの位置と、そこまでに ID があるかどうかごとの、`}` の位置か、読めない所の位置。
    ends: BTreeMap<(usize, bool), Result<usize, usize>>,
}

impl<'a> Grammar<'a> {
    fn new(source: &'a str, block: SourceSpan) -> Self {
        Self {
            source: &source[..block.end],
            stops: source[block.start..block.end]
                .match_indices([' ', '\t', '}', '\r', '\n'])
                .map(|(at, _)| block.start + at)
                .collect(),
            ends: BTreeMap::new(),
        }
    }

    fn skip_blanks(&self, at: usize) -> usize {
        self.source.len() - self.source[at..].trim_start_matches(BLANKS).len()
    }

    /// 中身の始まりから `@` を読み、最初の項目の位置と、`@` があるかどうかを返す。
    fn first_item(&self, start: usize) -> Result<(usize, bool), usize> {
        let mut at = self.skip_blanks(start);
        let declares = self.source[at..].starts_with('@');
        if declares {
            let after = self.skip_blanks(at + 1);
            if after == at + 1 {
                return Err(at);
            }
            at = after;
        }
        if self.source[at..].starts_with('}') {
            return Err(at);
        }
        Ok((at, declares))
    }

    /// 項目を1つ読み、その範囲を返す。読めなければ、読むのをやめた位置を返す。
    fn item(&self, at: usize) -> Result<(Item<'a>, SourceSpan), usize> {
        let rest = &self.source[at..];
        let (item, end) = if rest.starts_with(['#', '.']) {
            let end = rest
                .find([' ', '\t', '{', '}', '\r', '\n'])
                .map_or(self.source.len(), |length| at + length);
            let name = SourceSpan { start: at + 1, end };
            // `{...}` は、省略を表す文字として読む。
            if name.start == end || rest.starts_with("..") {
                return Err(at);
            }
            if rest.starts_with('#') {
                (Item::Id(name), end)
            } else {
                (Item::Class, end)
            }
        } else {
            let equal = rest
                .find([' ', '\t', '{', '}', '"', '=', '\r', '\n'])
                .filter(|&equal| {
                    equal > 0 && rest[equal..].starts_with('=') && !rest.starts_with('@')
                })
                .ok_or(at)?;
            let value = at + equal + 1;
            let end = self.value_end(value).ok_or(value)?;
            let item = Item::Attribute {
                name: &rest[..equal],
                value: &self.source[value..end],
            };
            (item, end)
        };
        if self.source[end..].starts_with([' ', '\t', '}']) {
            Ok((item, SourceSpan { start: at, end }))
        } else {
            Err(end)
        }
    }

    fn value_end(&self, start: usize) -> Option<usize> {
        if let Some(quoted) = self.source[start..].strip_prefix('"') {
            let mut escaped = false;
            let length = quoted.find(|c| {
                let ends = matches!(c, '\r' | '\n') || c == '"' && !escaped;
                escaped = c == '\\';
                ends
            })?;
            return quoted[length..]
                .starts_with('"')
                .then_some(start + 1 + length + 1);
        }
        let stop = self.stops.partition_point(|&stop| stop < start);
        self.stops.get(stop).copied().filter(|&end| end > start)
    }

    /// `[語]` の直後の波括弧を中身の始まりから読み、`}` の位置を返す。読めなければ、読むのをやめた位置を返す。
    fn end(&mut self, start: usize) -> Result<usize, usize> {
        let (mut at, _) = self.first_item(start)?;
        let mut has_id = false;
        let mut read = Vec::new();
        let end = loop {
            if let Some(&known) = self.ends.get(&(at, has_id)) {
                break known;
            }
            read.push((at, has_id));
            let next = self.skip_blanks(at);
            if self.source[next..].starts_with('}') {
                break Ok(next);
            }
            match self.item(next) {
                Ok((Item::Id(_), _)) if has_id => break Err(next),
                Ok((item, span)) => {
                    has_id |= matches!(item, Item::Id(_));
                    at = span.end;
                }
                Err(stopped) => break Err(stopped),
            }
        };
        self.ends.extend(read.into_iter().map(|key| (key, end)));
        end
    }

    /// 波括弧を `{` の位置から読む。`[語]` の直後でなければ、`#id` と `.class` だけを読む。
    fn brace(&self, start: usize, after_word: bool) -> Option<Brace> {
        let (mut at, declares) = self.first_item(start + 1).ok()?;
        if declares && !after_word {
            return None;
        }
        let mut id = None;
        let mut attributes = Vec::new();
        let mut notes = Vec::new();
        let mut names = BTreeSet::new();
        while !self.source[at..].starts_with('}') {
            let (item, source) = self.item(at).ok()?;
            let mut note = |kind| notes.push(SyntaxNote { kind, source });
            match item {
                Item::Id(name) => {
                    if id.replace(name).is_some() {
                        return None;
                    }
                }
                Item::Class => note(SyntaxNoteKind::ClassSpec),
                Item::Attribute { .. } if !after_word => return None,
                Item::Attribute { name, value } => {
                    let repeated = !names.insert(name);
                    if repeated {
                        note(SyntaxNoteKind::MalformedAttributes);
                    }
                    let name = name.to_owned();
                    if INSTRUCTIONS.contains(&name.as_str()) {
                        note(SyntaxNoteKind::InstructionAttribute { name });
                    } else if !repeated {
                        attributes.push(Attribute {
                            name,
                            value: unquoted(value),
                            source,
                        });
                    }
                }
            }
            at = self.skip_blanks(source.end);
        }
        Some(Brace {
            source: SourceSpan { start, end: at + 1 },
            id,
            scope: if declares {
                AttributeScope::Word
            } else {
                AttributeScope::Place
            },
            attributes,
            notes,
        })
    }
}

fn unquoted(value: &str) -> String {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .map_or_else(|| value.to_owned(), |value| value.replace("\\\"", "\""))
}

/// `[語]` の直後にあって、記法として読まなかった波括弧。
struct Slip {
    /// `{` の位置。
    start: usize,
    /// 読むのをやめた位置。
    stopped: usize,
}

/// 書き損じの所見。text_end は、ブロックの中身の終わり。
///
/// 範囲は `{` から、読むのをやめた位置より後ろの最初の `}` まで。その前に次の `{` か行の終わりがあれば、閉じる `}` を書き忘れたとみなし、行の終わりまでとする。
/// 記法として読んだ波括弧の中の記号は数えない。
fn malformed(source: &str, text_end: usize, slips: &[Slip], braces: &[Brace]) -> Vec<SyntaxNote> {
    let Some(first) = slips.first() else {
        return Vec::new();
    };
    let outside = |symbols: &[char]| -> Vec<usize> {
        source[first.start..text_end]
            .match_indices(symbols)
            .map(|(at, _)| first.start + at)
            .filter(|&at| {
                let after = braces.partition_point(|brace| brace.source.end <= at);
                braces
                    .get(after)
                    .is_none_or(|brace| at <= brace.source.start)
            })
            .collect()
    };
    let next = |positions: &[usize], from: usize| {
        let after = positions.partition_point(|&at| at < from);
        positions.get(after).copied()
    };
    let stops = outside(&['{', '}', '\r', '\n']);
    let equals = outside(&['=', '＝']);
    let lines: Vec<_> = source[first.start..text_end]
        .match_indices(['\r', '\n'])
        .map(|(at, _)| first.start + at)
        .chain([text_end])
        .map(|end| (end, source[..end].trim_end_matches(BLANKS).len()))
        .collect();
    slips
        .iter()
        .filter_map(|slip| {
            let inside = source[slip.start + 1..text_end].trim_start_matches(BLANKS);
            let closing =
                next(&stops, slip.stopped).filter(|&stop| source[stop..].starts_with('}'));
            let (looks_written, end) = if let Some(closing) = closing {
                let looks_written = inside.starts_with(['#', '@'])
                    || inside.starts_with('.') && !inside.starts_with("..")
                    || next(&equals, slip.start).is_some_and(|equal| equal < closing);
                (looks_written, closing + 1)
            } else {
                let line = lines.partition_point(|&(end, _)| end < slip.start);
                (begins_with_item(inside), lines.get(line)?.1)
            };
            looks_written.then_some(SyntaxNote {
                kind: SyntaxNoteKind::MalformedAttributes,
                source: SourceSpan {
                    start: slip.start,
                    end,
                },
            })
        })
        .collect()
}

/// 閉じていない波括弧の中身が、記法の項目を書こうとしたものに見えるかどうか。
fn begins_with_item(inside: &str) -> bool {
    let is_name = |name: &str| !name.is_empty() && !name.starts_with([' ', '\t', '{', '\r', '\n']);
    let item = match inside.strip_prefix('@') {
        Some(declared) if declared.starts_with(BLANKS) => declared.trim_start_matches(BLANKS),
        Some(declared) => return is_name(declared),
        None => inside,
    };
    if let Some(id) = item.strip_prefix('#') {
        return is_name(id);
    }
    if let Some(class) = item.strip_prefix('.') {
        return is_name(class) && !class.starts_with('.');
    }
    item.find([' ', '\t', '{', '}', '"', '=', '＝', '\r', '\n'])
        .is_some_and(|end| {
            end > 0 && item[end..].starts_with(['=', '＝']) && !item.starts_with('@')
        })
}

/// 入れ物の始めと終わりでない断片の場所。
struct Place {
    /// 断片の番号。
    index: usize,
    source: SourceSpan,
    /// 断片を囲む最も内側のリンクの、始めの断片の番号。
    link: Option<usize>,
}

fn places(fragments: &[Fragment]) -> Vec<Place> {
    let mut links: Vec<usize> = Vec::new();
    let mut places = Vec::new();
    for (index, fragment) in fragments.iter().enumerate() {
        match fragment.kind {
            FragmentKind::Open(Container::Inline(_)) => links.push(index),
            FragmentKind::Open(Container::Mark(_)) => {}
            FragmentKind::Close => {
                links.pop_if(|link| fragments[*link].source == fragment.source);
            }
            _ => places.push(Place {
                index,
                source: fragment.source,
                link: links.last().copied(),
            }),
        }
    }
    places
}

/// 断片の列を頭から読み、波括弧の記法を除いた列を作る。
struct Reader<'a> {
    source: &'a str,
    fragments: &'a [Fragment],
    places: Vec<Place>,
    grammar: Grammar<'a>,
    in_table: bool,
    /// 読んだ断片。`None` は、捨てたものと、アンカーや属性の始めを置くかもしれない場所。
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
    /// `[語]` の直後にあって、記法として読まなかった波括弧。
    slips: Vec<Slip>,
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
    /// リンクの前に空けた2つの場所の、最初のもの。
    head: usize,
    /// リンクが始まったときの、対になっていない `[` の数。
    brackets: usize,
}

struct OpenBracket {
    at: usize,
    /// `[` の前に空けた場所。
    head: usize,
}

/// 直後に波括弧を書ける `[語]`。
struct Word {
    /// 角括弧かリンクの全体の範囲。
    source: SourceSpan,
    /// 語の頭のアンカーを置く場所。次の場所には、属性の始めを置く。角括弧の語では、次が `[` の場所になる。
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
                && let Some((brace, last)) = self.brace(at)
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
            if self.source.as_bytes()[at] == b'['
                && let Some((reference, last)) = self.footnote_reference(at)
            {
                from = reference.source.end;
                self.drop_inside(&fragments[index..=last]);
                self.slots.push(Some(reference));
                index = last;
                continue;
            }
            match self.source.as_bytes()[at] {
                b'[' => {
                    self.brackets.push(OpenBracket {
                        at,
                        head: self.slots.len(),
                    });
                    self.slots.push(None);
                }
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

    /// 記法として読める波括弧と、その `}` がある断片の番号。start は `{` の位置。
    fn brace(&mut self, start: usize) -> Option<(Brace, usize)> {
        let after_word = matches!(&self.word, Some(word) if word.source.end == start);
        if !after_word {
            let brace = self.grammar.brace(start, false)?;
            let last = self.last_fragment(brace.source)?;
            return Some((brace, last));
        }
        let end = self.grammar.end(start + 1);
        if let Ok(closing) = end
            && let Some(last) = self.last_fragment(SourceSpan {
                start,
                end: closing + 1,
            })
        {
            return Some((self.grammar.brace(start, true)?, last));
        }
        self.slips.push(Slip {
            start,
            stopped: end.unwrap_or_else(|stopped| stopped),
        });
        None
    }

    /// 脚注の参照と、その `]` がある断片の番号。start は `[` の位置。
    ///
    /// 本文があればパーサーが参照として読むものだけを、参照とする。
    fn footnote_reference(&self, start: usize) -> Option<(Fragment, usize)> {
        let rest = self.grammar.source[start..].strip_prefix("[^")?;
        let (label, length) = scan_label(rest, self.in_table, false)?;
        let source = SourceSpan {
            start,
            end: start + "[^".len() + length,
        };
        if self.starts_with_link_label(source.end) {
            return None;
        }
        let last = self.last_fragment(source)?;
        let kind = FragmentKind::Atom(InlineKind::FootnoteRef {
            label,
            target: None,
        });
        Some((Fragment { source, kind }, last))
    }

    /// `[^名前]` の後ろが `[名前]` かどうか。パーサーは、このときの `[^名前]` を参照リンクの文字列として読む。
    fn starts_with_link_label(&self, at: usize) -> bool {
        let rest = &self.grammar.source[at..];
        // パーサーは、`\[` の `\` を読み飛ばして `[` から読む。
        let Some(inside) = rest.strip_prefix('\\').unwrap_or(rest).strip_prefix('[') else {
            return false;
        };
        let is_footnote = inside
            .strip_prefix('^')
            .is_some_and(|label| scan_label(label, self.in_table, false).is_some());
        !is_footnote && scan_label(inside, self.in_table, true).is_some()
    }

    /// 波括弧の `}` か脚注の参照の `]` がある断片の番号。
    ///
    /// 終わりの記号がコードなどの要素の途中にあるときと、片方の端だけがリンクの中にあるときは `None`。
    /// 残りの文字に対応する断片を作れないためである。
    fn last_fragment(&self, brace: SourceSpan) -> Option<usize> {
        let place = |at: usize| {
            let index = self.places.partition_point(|place| place.source.end <= at);
            self.places.get(index)
        };
        let first = place(brace.start)?;
        let last = place(brace.end - 1)?;
        let written = matches!(self.fragments[last.index].kind, FragmentKind::Verbatim)
            && last.source.start < brace.end;
        (written && first.link == last.link).then_some(last.index)
    }

    /// 記法として読んだ範囲の中の断片を捨てる。
    ///
    /// 強調などの片方の記号だけが範囲の中にあるときは、強調として読まず、外にある記号を文字に戻す。
    fn drop_inside(&mut self, inside: &[Fragment]) {
        for fragment in inside {
            match &fragment.kind {
                FragmentKind::Open(container) => self.containers.push(OpenContainer {
                    slot: None,
                    symbol: symbol(self.source, container, fragment.source),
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
    }

    /// 波括弧を記法として読み、中の断片を捨てる。
    fn accept(&mut self, mut brace: Brace, inside: &[Fragment]) {
        self.drop_inside(inside);
        let head = match self.word.take() {
            Some(word) if word.source.end == brace.source.start => {
                self.slots[word.head + 1] = None;
                if let Some(closing) = word.closing {
                    self.slots[closing] = None;
                }
                if !brace.attributes.is_empty() {
                    let source = SourceSpan {
                        start: word.source.start,
                        end: brace.source.end,
                    };
                    let kind = InlineKind::Attributes {
                        scope: brace.scope,
                        entries: std::mem::take(&mut brace.attributes),
                    };
                    self.slots[word.head + 1] = Some(Fragment {
                        source,
                        kind: FragmentKind::Open(Container::Inline(kind)),
                    });
                    self.slots.push(Some(Fragment {
                        source,
                        kind: FragmentKind::Close,
                    }));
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
                        brackets: self.brackets.len(),
                    });
                    self.slots.extend([None, None]);
                }
                self.containers.push(OpenContainer {
                    slot: Some(self.slots.len()),
                    symbol: symbol(self.source, container, fragment.source),
                });
            }
            FragmentKind::Close => {
                if let Some(OpenContainer { slot: None, symbol }) = self.containers.pop() {
                    let end = fragment.source.end;
                    self.push_verbatim(end - symbol, end);
                    return;
                }
                if let Some(link) = self.links.pop_if(|link| link.source == fragment.source) {
                    self.brackets.truncate(link.brackets);
                    self.word = Some(Word {
                        source: link.source,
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
        // 波括弧の中の角括弧を捨てると、リンクの中に対のない角括弧が残ることがある。
        let outer = self.links.last().map_or(0, |link| link.brackets);
        if self.brackets.len() <= outer {
            return;
        }
        let Some(open) = self.brackets.pop() else {
            return;
        };
        self.word = Some(Word {
            source: SourceSpan {
                start: open.at,
                end: at + 1,
            },
            head: open.head,
            closing: Some(self.slots.len()),
        });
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

/// 入れ物の始めと終わりの、それぞれの記号のバイト数。
fn symbol(source: &str, container: &Container, span: SourceSpan) -> usize {
    match container {
        Container::Inline(_) => 0,
        Container::Mark(SyntaxNoteKind::Strong) => 2,
        Container::Mark(SyntaxNoteKind::Strikethrough)
            if source[span.start..].starts_with("~~") =>
        {
            2
        }
        Container::Mark(_) => 1,
    }
}

/// 脚注か参照リンクの名前を、始まりから読む。空白を1つにまとめた名前と、`]` までの長さを返す。
///
/// パーサーと同じ規則で読む。パーサーは、長さの上限を超える名前を読まない。
/// multi_line は、名前の中に改行を書けるかどうか。脚注の名前には書けない。
fn scan_label(text: &str, in_table: bool, multi_line: bool) -> Option<(String, usize)> {
    const LIMIT: usize = 1000;
    let bytes = text.as_bytes();
    let is_blank = |byte: &u8| matches!(byte, b'\t'..=b'\r' | b' ');
    let mut label = String::new();
    let mut copied = 0;
    let mut at = 0;
    let mut length = 0;
    loop {
        if length >= LIMIT {
            return None;
        }
        match *bytes.get(at)? {
            b'[' => return None,
            b']' => break,
            b'|' if in_table && text[..at].ends_with('\\') => {
                label.push_str(&text[copied..at - 1]);
                label.push('|');
                at += 1;
                copied = at;
            }
            b'\\' if in_table && bytes.get(at + 1) == Some(&b'|') => {
                label.push_str(&text[copied..at]);
                label.push('|');
                at += 2;
                length += 1;
                copied = at;
            }
            b'\\' if bytes.get(at + 1)?.is_ascii_punctuation() => {
                at += 2;
                length += 2;
            }
            byte if is_blank(&byte) => {
                let start = at;
                let mut line_start = false;
                while let Some(byte) = bytes.get(at)
                    && (is_blank(byte) || line_start && *byte == b'>')
                {
                    line_start |= matches!(byte, b'\r' | b'\n');
                    at += 1;
                }
                if line_start && !multi_line {
                    return None;
                }
                length += at - start;
                label.push_str(&text[copied..start]);
                label.push(' ');
                copied = at;
            }
            byte => {
                at += 1;
                length += usize::from(!byte.is_ascii());
            }
        }
    }
    label.push_str(&text[copied..at]);
    let label = label.trim_matches(' ');
    (!label.is_empty()).then(|| (label.to_owned(), at + 1))
}

/// 残った断片の列。ソースで続いている文字は1つの断片にする。
fn joined(rest: impl IntoIterator<Item = Fragment>) -> Vec<Fragment> {
    let mut fragments: Vec<Fragment> = Vec::new();
    for fragment in rest {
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

/// 裸の URL を読んでリンクにする。
fn read_urls(source: &str, block: &mut DraftBlock) {
    let Some(text) = &mut block.text else {
        return;
    };
    let fragments = std::mem::take(&mut text.fragments);
    let urls = Urls::new(source, &fragments);
    let mut read = Vec::new();
    let mut found = Vec::new();
    let mut index = 0;
    let mut from = 0;
    while let Some(fragment) = fragments.get(index) {
        let SourceSpan { start, end } = fragment.source;
        if fragment.kind != FragmentKind::Verbatim || urls.in_link[index] {
            read.push(fragment.clone());
            index += 1;
            continue;
        }
        let start = start.max(from);
        let url = scheme(source, SourceSpan { start, end })
            .map(|(at, after)| (at, after, urls.read(index, at)));
        let Some((at, after, url)) = url else {
            read.extend(verbatim(start, end));
            index += 1;
            continue;
        };
        read.extend(verbatim(start, at));
        from = after;
        // `http://` だけのものは、リンク先にならない。
        if url.end <= after {
            read.extend(verbatim(at, after));
            continue;
        }
        let span = SourceSpan {
            start: at,
            end: url.end,
        };
        read.push(Fragment {
            source: span,
            kind: FragmentKind::Open(Container::Inline(InlineKind::Link {
                destination: url.text,
                title: None,
            })),
        });
        read.extend(url.fragments);
        read.push(Fragment {
            source: span,
            kind: FragmentKind::Close,
        });
        found.push(span);
        index = url.next;
        from = url.end;
    }
    text.fragments = joined(read);
    let inside = |at: usize| {
        let after = found.partition_point(|url| url.end <= at);
        found.get(after).is_some_and(|url| url.start < at)
    };
    block.notes.retain(|note| {
        !(matches!(note.kind, SyntaxNoteKind::UndefinedLinkReference { .. })
            && inside(note.source.start))
    });
}

/// span の中の最初の `http://` か `https://` の範囲。英字の直後にあるものは、別の語の途中とみなす。
fn scheme(source: &str, span: SourceSpan) -> Option<(usize, usize)> {
    source[span.start..span.end]
        .match_indices("http")
        .map(|(at, _)| span.start + at)
        .find_map(|at| {
            let written = &source[at..span.end];
            let scheme = SCHEMES
                .iter()
                .find(|scheme| written.starts_with(**scheme))?;
            (!source[..at].ends_with(|c: char| c.is_ascii_alphabetic()))
                .then_some((at, at + scheme.len()))
        })
}

fn verbatim(start: usize, end: usize) -> Option<Fragment> {
    (start < end).then_some(Fragment {
        source: SourceSpan { start, end },
        kind: FragmentKind::Verbatim,
    })
}

/// URL に使う文字かどうか。半角の片仮名は、和文の文字なので使わない。
fn is_url_char(c: char) -> bool {
    c.is_ascii_graphic() && c != '<'
}

/// URL の終わりを探すための、断片ごとの情報。
struct Urls<'a> {
    source: &'a str,
    fragments: &'a [Fragment],
    /// リンクの中にあるかどうか。
    in_link: Vec<bool>,
    /// 組になる `Open` か `Close` の断片の番号。入れ物でなければ、自分の番号。
    pairs: Vec<usize>,
    /// 記号を除いた、入れ物の中身の側の端。入れ物でなければ使わない。
    edges: Vec<usize>,
    /// この断片から後ろへ、全体が URL の文字でソースの上で続いているあいだを読んだときの、次の断片の番号。
    stops: Vec<usize>,
}

/// 読んだ URL。
struct Url {
    text: String,
    /// 論理テキストに入れる断片。
    fragments: Vec<Fragment>,
    /// ソースの終わり。
    end: usize,
    /// 続きを読む断片の番号。
    next: usize,
}

impl<'a> Urls<'a> {
    fn new(source: &'a str, fragments: &'a [Fragment]) -> Self {
        let mut in_link = Vec::with_capacity(fragments.len());
        let mut pairs: Vec<_> = (0..fragments.len()).collect();
        let mut edges = vec![0; fragments.len()];
        let mut open: BTreeMap<SourceSpan, usize> = BTreeMap::new();
        let mut links = 0;
        for (index, Fragment { source: span, kind }) in fragments.iter().enumerate() {
            match kind {
                FragmentKind::Open(container) => {
                    open.insert(*span, index);
                    edges[index] = span.start + symbol(source, container, *span);
                    links += usize::from(is_link(container));
                }
                FragmentKind::Close => {
                    if let Some(opening) = open.remove(span)
                        && let FragmentKind::Open(container) = &fragments[opening].kind
                    {
                        pairs[opening] = index;
                        pairs[index] = opening;
                        edges[index] = span.end - symbol(source, container, *span);
                        links -= usize::from(is_link(container));
                    }
                }
                _ => {}
            }
            in_link.push(links > 0);
        }
        let mut urls = Self {
            source,
            fragments,
            in_link,
            pairs,
            edges,
            stops: vec![0; fragments.len()],
        };
        for index in (0..fragments.len()).rev() {
            let runs_on =
                index + 1 < fragments.len() && urls.span(index).end == urls.span(index + 1).start;
            urls.stops[index] = match (urls.is_url(index), runs_on) {
                (false, _) => index,
                (true, false) => index + 1,
                (true, true) => urls.stops[index + 1],
            };
        }
        urls
    }

    /// 論理テキストになる文字か、入れ物の記号の範囲。
    fn span(&self, index: usize) -> SourceSpan {
        let source = self.fragments[index].source;
        match self.fragments[index].kind {
            FragmentKind::Open(_) => SourceSpan {
                end: self.edges[index],
                ..source
            },
            FragmentKind::Close => SourceSpan {
                start: self.edges[index],
                ..source
            },
            _ => source,
        }
    }

    /// 断片の全体が URL の文字かどうか。
    fn is_url(&self, index: usize) -> bool {
        match &self.fragments[index].kind {
            FragmentKind::Verbatim | FragmentKind::Open(Container::Mark(_)) => {
                let SourceSpan { start, end } = self.span(index);
                self.source[start..end].chars().all(is_url_char)
            }
            FragmentKind::Replaced(value) => value.chars().all(is_url_char),
            FragmentKind::Close => matches!(
                self.fragments[self.pairs[index]].kind,
                FragmentKind::Open(Container::Mark(_))
            ),
            _ => false,
        }
    }

    /// index 番目の断片の start から始まる URL を読む。
    ///
    /// 両方の記号が URL の中にある強調などは、強調として読まずに文字に戻す。片方だけが中にあるものは強調のままにし、その記号の前で終える。
    fn read(&self, index: usize, start: usize) -> Url {
        let mut text = String::new();
        // 断片の番号、text の中の始まり、ソースの範囲。
        let mut pieces: Vec<(usize, usize, SourceSpan)> = Vec::new();
        let mut end = start;
        for at in index..self.fragments.len() {
            let mut span = self.span(at);
            span.start = span.start.max(start);
            if span.start != end {
                break;
            }
            let written = &self.source[span.start..span.end];
            let value = match &self.fragments[at].kind {
                FragmentKind::Verbatim => {
                    let length = written.find(|c| !is_url_char(c)).unwrap_or(written.len());
                    span.end = span.start + length;
                    &written[..length]
                }
                FragmentKind::Replaced(value) if self.is_url(at) => value,
                FragmentKind::Open(Container::Mark(_)) if self.pairs[at] < self.stops[at] => {
                    written
                }
                FragmentKind::Close if self.is_url(at) && self.pairs[at] > index => written,
                _ => break,
            };
            pieces.push((at, text.len(), span));
            text.push_str(value);
            end = span.end;
        }
        text.truncate(url_length(&text));
        while pieces.pop_if(|(_, at, _)| *at >= text.len()).is_some() {}
        if let Some((at, from, span)) = pieces.last_mut()
            && matches!(self.fragments[*at].kind, FragmentKind::Verbatim)
        {
            span.end = span.start + text.len() - *from;
        }
        let (last, _, SourceSpan { end, .. }) = pieces[pieces.len() - 1];
        let fragments = pieces
            .into_iter()
            .map(|(at, _, source)| Fragment {
                source,
                kind: match &self.fragments[at].kind {
                    FragmentKind::Replaced(value) => FragmentKind::Replaced(value.clone()),
                    _ => FragmentKind::Verbatim,
                },
            })
            .collect();
        let next = match self.fragments[last].kind {
            FragmentKind::Verbatim => last,
            _ => last + 1,
        };
        Url {
            text,
            fragments,
            end,
            next,
        }
    }
}

fn is_link(container: &Container) -> bool {
    matches!(
        container,
        Container::Inline(InlineKind::Link { .. } | InlineKind::Reference { .. })
    )
}

/// 末尾の句読点と、対になる `(` のない `)`、対になる `[` のない `]` を除いた長さ。
fn url_length(url: &str) -> usize {
    let mut paired = BTreeSet::new();
    for (opening, closing) in [(b'(', b')'), (b'[', b']')] {
        let mut open = 0_usize;
        for (at, byte) in url.bytes().enumerate() {
            if byte == opening {
                open += 1;
            } else if byte == closing && open > 0 {
                open -= 1;
                paired.insert(at);
            }
        }
    }
    url.bytes()
        .enumerate()
        .rposition(|(at, byte)| match byte {
            b'.' | b',' | b':' | b';' | b'!' | b'?' | b'"' | b'\'' => false,
            b')' | b']' => paired.contains(&at),
            _ => true,
        })
        .map_or(0, |last| last + 1)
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

/// 脚注の参照を、同じファイルの脚注のブロックに結びつける。同じ名前の本文が2つ以上あれば、最初のものを使う。
///
/// パーサーは、大文字と小文字を Unicode の規則で同じとみなして名前を比べる。その規則は外から使えない。
/// 参照リンクの定義の名前も同じ規則で比べ、最初の定義を使うので、脚注を定義に置き換えて読ませる。リンク先は、ブロックの番号とする。
pub(super) fn bind_footnotes(blocks: &mut [Block]) {
    let definitions: String = blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| match &block.kind {
            // `[^甲\ ]` の名前は `甲\` なので、空白がないと `]` がエスケープになる。
            BlockKind::Footnote { label } if label.ends_with('\\') => {
                Some(format!("[^{label} ]: {index}\n"))
            }
            BlockKind::Footnote { label } => Some(format!("[^{label}]: {index}\n")),
            _ => None,
        })
        .collect();
    if definitions.is_empty() {
        return;
    }
    let parser = Parser::new_ext(&definitions, Options::empty());
    let bodies = parser.reference_definitions();
    let references = blocks
        .iter_mut()
        .filter_map(|block| block.text.as_mut())
        .flat_map(|text| &mut text.inlines);
    for inline in references {
        if let InlineKind::FootnoteRef { label, target } = &mut inline.kind {
            *target = bodies
                .get(&format!("^{label}"))
                .and_then(|body| body.dest.parse().ok())
                .map(BlockId);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use crate::model::AttributeScope;
    use crate::model::{BlockId, LogicalText, ParsedFile, SyntaxNoteKind, TextHit, TextSpan};
    use AttributeScope::{Place, Word};
    use SyntaxNoteKind::{ClassSpec, Emphasis, MalformedAttributes, Strong};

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
            ("前[^a]{#b}後", "前<b>後"),
            ("前[^a b]{#b}後", "前<b>後"),
            ("前[^a\\[]{#b}後", "前<b>後"),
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
        let file = parse("前![x{#a}y{.b}](u)");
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

    /// 語の範囲の文字・効く範囲・`名前=値` の組。
    type Attributes = (String, AttributeScope, Vec<(String, String)>);

    fn attributes(source: &str) -> Vec<Attributes> {
        texts(&parse(source))
            .into_iter()
            .flat_map(|text| {
                text.inlines().iter().filter_map(|inline| {
                    let InlineKind::Attributes { scope, entries } = &inline.kind else {
                        return None;
                    };
                    let word = text.as_str()[inline.range.start..inline.range.end].to_owned();
                    let entries = entries
                        .iter()
                        .map(|entry| (entry.name.clone(), entry.value.clone()))
                        .collect();
                    Some((word, *scope, entries))
                })
            })
            .collect()
    }

    fn attribute(word: &str, scope: AttributeScope, entries: &[(&str, &str)]) -> Attributes {
        let entries = entries
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        (word.to_owned(), scope, entries)
    }

    fn instruction(name: &str, written: &str) -> (SyntaxNoteKind, String) {
        let name = name.to_owned();
        note(SyntaxNoteKind::InstructionAttribute { name }, written)
    }

    #[test]
    fn attributes_belong_to_the_word_before_them() {
        for (source, text, scope, entries) in [
            (
                "前[岡本]{読み=おかもと}は",
                "前岡本は",
                Place,
                vec![("読み", "おかもと")],
            ),
            (
                "前[岡本]{@ 読み=おかもと 分類=人物 説明=\"元は 会社員\"}は",
                "前岡本は",
                Word,
                vec![
                    ("読み", "おかもと"),
                    ("分類", "人物"),
                    ("説明", "元は 会社員"),
                ],
            ),
            (
                "前[岡本]{ \t@\t a=b \t c=d\t}は",
                "前岡本は",
                Word,
                vec![("a", "b"), ("c", "d")],
            ),
            ("前[岡本]{#x a=b}は", "前岡本は", Place, vec![("a", "b")]),
            ("前[岡本]{a=b #x}は", "前岡本は", Place, vec![("a", "b")]),
        ] {
            assert_eq!(strings(source), [text], "{source}");
            assert_eq!(
                attributes(source),
                [attribute("岡本", scope, &entries)],
                "{source}"
            );
            assert!(notes(source).is_empty(), "{source}");
        }
        assert_eq!(marked("前[岡本]{@ a=b #x c=d}は"), ["前<x>岡本は"]);
        assert_eq!(
            inlines("前[岡本]{#x a=b}は"),
            [
                ("attributes", "岡本".to_owned(), "[岡本]{#x a=b}".to_owned()),
                ("anchor", String::new(), "{#x a=b}".to_owned()),
            ]
        );
    }

    #[test]
    fn a_word_is_a_pair_of_square_brackets_or_a_link() {
        for (written, text, word) in [
            ("[*語*字]", "語字", "語字"),
            ("[`c`語]", "\u{FFFC}語", "\u{FFFC}語"),
            ("[日\n本]", "日本", "日本"),
            ("[a\nb]", "a b", "a b"),
            ("[語[x]y]", "語[x]y", "語[x]y"),
            ("[a\\]&amp;]", "a]&", "a]&"),
            ("[]", "", ""),
            ("[語](u)", "語", "語"),
            ("[*語*](#u)", "語", "語"),
            ("[](#u)", "", ""),
            ("[[語](u)]", "語", "語"),
            ("<https://a.b>", "https://a.b", "https://a.b"),
            ("[語][参]", "語", "語"),
            ("[参][]", "参", "参"),
            ("[参]", "参", "参"),
            ("[語][無]", "[語]無", "無"),
            ("[^]", "^", "^"),
            ("![語]", "!語", "語"),
        ] {
            let source = format!("前{written}{{読み=x}}後\n\n[参]: u\n");
            assert_eq!(strings(&source), [format!("前{text}後")], "{source}");
            assert_eq!(
                attributes(&source),
                [attribute(word, Place, &[("読み", "x")])],
                "{source}"
            );
        }
        for written in [
            "語",
            "[語] ",
            "\\[語]",
            "語]",
            "[^注]",
            "![語](u)",
            "`c`",
            "*[語]*",
        ] {
            let source = format!("前{written}{{読み=x}}後");
            assert!(strings(&source)[0].ends_with("{読み=x}後"), "{source}");
            assert!(attributes(&source).is_empty(), "{source}");
            assert!(
                notes(&source).iter().all(|(kind, _)| *kind == Emphasis),
                "{source}"
            );
        }
        let footnote = "前[^注]{読み=x}後\n\n[^注]: 文\n";
        assert_eq!(strings(footnote), ["前{読み=x}後", "文"]);
        assert!(notes(footnote).is_empty());
    }

    #[test]
    fn a_value_is_kept_as_written() {
        for (written, value) in [
            ("a", "a"),
            ("お\u{3000}か", "お\u{3000}か"),
            ("a=b", "a=b"),
            ("#a.b@c", "#a.b@c"),
            ("a\"b\"", "a\"b\""),
            ("a{b", "a{b"),
            ("*a*b_c_", "*a*b_c_"),
            ("&amp;\\*", "&amp;\\*"),
            ("[a](b)[c][d]", "[a](b)[c][d]"),
            ("a`b`<b>", "a`b`<b>"),
            ("か\u{3099}", "か\u{3099}"),
            ("\"\"", ""),
            ("\" a  b\tc \"", " a  b\tc "),
            ("\"\\\"a\\\" b\"", "\"a\" b"),
            ("\"a\\\\b\\*\"", "a\\\\b\\*"),
            ("\"a{b}c\"", "a{b}c"),
            ("\"}\"", "}"),
            ("\"{#b}{.c}\"", "{#b}{.c}"),
            ("\"[x]{y=z}\"", "[x]{y=z}"),
            (
                "\"*a* `}` <b> [a](}) [a][b] # .c @ ]\"",
                "*a* `}` <b> [a](}) [a][b] # .c @ ]",
            ),
        ] {
            let source = format!("前[語]{{読み={written} z=1}}後");
            assert_eq!(strings(&source), ["前語後"], "{source}");
            assert_eq!(
                attributes(&source),
                [attribute("語", Place, &[("読み", value), ("z", "1")])],
                "{source}"
            );
            assert_eq!(inlines(&source).len(), 1, "{source}");
            assert!(notes(&source).is_empty(), "{source}");
        }
    }

    #[test]
    fn each_attribute_has_its_own_position() {
        let source = "\u{FEFF}> 前\n> [語]{@ 読み=ご  説明=\"a \\\"b\\\"\" #x}\n";
        let file = parse(source);
        let inline = &texts(&file)[0].inlines()[0];
        assert_eq!(
            &source[inline.source.start..inline.source.end],
            "[語]{@ 読み=ご  説明=\"a \\\"b\\\"\" #x}"
        );
        let InlineKind::Attributes { entries, .. } = &inline.kind else {
            panic!("{inline:?}");
        };
        let written: Vec<_> = entries
            .iter()
            .map(|entry| &source[entry.source.start..entry.source.end])
            .collect();
        assert_eq!(written, ["読み=ご", "説明=\"a \\\"b\\\"\""]);
    }

    #[test]
    fn words_can_be_nested_and_can_follow_each_other() {
        assert_eq!(
            attributes("[[a]{x=1}b]{y=2}[c]{z=3}"),
            [
                attribute("ab", Place, &[("y", "2")]),
                attribute("a", Place, &[("x", "1")]),
                attribute("c", Place, &[("z", "3")]),
            ]
        );
        let source = "*甲[a*b]{x=1}[*c]{y=2}乙*";
        assert_eq!(strings(source), ["甲abc乙"]);
        assert_eq!(
            attributes(source),
            [
                attribute("ab", Place, &[("x", "1")]),
                attribute("c", Place, &[("y", "2")]),
            ]
        );
        assert_eq!(
            notes(source),
            [note(Emphasis, "*甲[a*"), note(Emphasis, "*c]{y=2}乙*")]
        );
        assert_eq!(
            attributes("*[語*字]{x=1}"),
            [attribute("語字", Place, &[("x", "1")])]
        );
        assert_eq!(strings("[a]{x=1}{y=2}"), ["a{y=2}"]);
        assert!(notes("[a]{x=1}{y=2}").is_empty());
    }

    #[test]
    fn a_word_does_not_cross_the_end_of_a_link() {
        let source = "x[a[b{#]}c](u)d]{y=1}";
        assert_eq!(marked(source), ["xa[b<]>cd]{y=1}"]);
        assert!(attributes(source).is_empty());
        let source = "[x [a{#[}b]c](u)]{y=1}";
        assert_eq!(marked(source), ["x a<[>b]c"]);
        assert_eq!(
            attributes(source),
            [attribute("x ab]c", Place, &[("y", "1")])]
        );
    }

    #[test]
    fn instructions_leave_only_a_note() {
        for name in ["class", "ruby", "kenten", "tcy", "nobreak", "index", "abbr"] {
            let source = format!("[語]{{{name}=\"a b\"}}");
            assert_eq!(strings(&source), ["語"]);
            assert!(inlines(&source).is_empty());
            let written = format!("{name}=\"a b\"");
            assert_eq!(notes(&source), [instruction(name, &written)]);
        }
        let source = "[語]{@ .c 読み=ご ruby=1 Ruby=2 #x}";
        assert_eq!(marked(source), ["<x>語"]);
        assert_eq!(
            attributes(source),
            [attribute("語", Word, &[("読み", "ご"), ("Ruby", "2")])]
        );
        assert_eq!(
            notes(source),
            [note(ClassSpec, ".c"), instruction("ruby", "ruby=1")]
        );
    }

    #[test]
    fn a_repeated_name_keeps_the_first_value() {
        let source = "[語]{a=1 b=2 a=3 a=\"4 5\"}";
        assert_eq!(strings(source), ["語"]);
        assert_eq!(
            attributes(source),
            [attribute("語", Place, &[("a", "1"), ("b", "2")])]
        );
        assert_eq!(
            notes(source),
            [
                note(MalformedAttributes, "a=3"),
                note(MalformedAttributes, "a=\"4 5\"")
            ]
        );
        assert_eq!(
            notes("[語]{ruby=1 ruby=2}"),
            [
                instruction("ruby", "ruby=1"),
                note(MalformedAttributes, "ruby=2"),
                instruction("ruby", "ruby=2"),
            ]
        );
    }

    #[test]
    fn a_slip_after_a_word_stays_as_text_with_a_note() {
        for braces in [
            "{@読み=x}",
            "{@}",
            "{@ }",
            "{@ @ a=b}",
            "{a=b @}",
            "{a=b @ c=d}",
            "{@ a}",
            "{#}",
            "{.}",
            "{# a}",
            "{ #a b}",
            "{#a #b}",
            "{#a x=y #b}",
            "{.a b}",
            "{.a ...}",
            "{... a=b}",
            "{a =b}",
            "{a= b}",
            "{a=}",
            "{=a}",
            "{a b=c}",
            "{a=b c}",
            "{a=b\u{3000}c d=e f}",
            "{a=\"b}",
            "{a=\"b\"c}",
            "{a=\"b\"c=\"d\"}",
            "{a=\"}\" b}",
            "{a=\"b\\\"}",
            "{a\"b=c}",
            "{読み＝x a=b}",
            "{読み＝x}",
            "{ 読み＝x 分類＝y }",
            "{a b＝c}",
            "{＝}",
            "{..a＝b}",
        ] {
            let source = format!("前[語]{braces}後");
            assert_eq!(notes(&source), [note(MalformedAttributes, braces)]);
            assert_eq!(strings(&source)[0].replace("\\\"", "\""), {
                source.replace("\\\"", "\"")
            });
            assert!(inlines(&source).is_empty(), "{source}");
        }
        for (link, text) in [("[語](u)", "語"), ("<https://a.b>", "https://a.b")] {
            let source = format!("{link}{{@a=b}}");
            assert_eq!(strings(&source), [format!("{text}{{@a=b}}")]);
            assert_eq!(notes(&source), [note(MalformedAttributes, "{@a=b}")]);
        }
    }

    #[test]
    fn braces_after_a_word_that_do_not_look_like_attributes_are_not_reported() {
        assert_plain(&[
            "[語]{name}",
            "[語]{}",
            "[語]{ }",
            "[語]{...}",
            "[語]{..}",
            "[語]{ ... }",
            "[語]{a b}",
            "[語]{a #b}",
            "[語]{\u{3000}#a}",
            "[語]｛a=b｝",
            "[語]{name} a=b}",
            "[語]{name} ＝",
            "語{@ a=b}",
            "語{a=\"b}",
            "語{#a #b}",
        ]);
        for source in ["[語]\\{a=b}", "[語]&#123;a=b}", "`[語]{@a=b}`"] {
            assert!(notes(source).is_empty(), "{source}");
            assert!(attributes(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn braces_after_a_word_with_an_end_in_another_place_are_reported() {
        for (source, text, written) in [
            ("[語]{a=b\nc=d}後", "[語]{a=b c=d}後", "{a=b"),
            ("> [語]{@ a=b\n> }後", "[語]{@ a=b }後", "{@ a=b"),
            ("[語]{a=`b}`後}", "[語]{a=\u{FFFC}後}", "{a=`b}"),
            ("[語]{a=C:\\}後", "[語]{a=C:}後", "{a=C:\\}"),
            ("[[語]{a=\"b](c)\"}後", "[語]{a=\"b\"}後", "{a=\"b](c)\"}"),
        ] {
            let found = notes(source);
            assert_eq!(strings(source), [text], "{source}");
            assert_eq!(found, [note(MalformedAttributes, written)], "{source}");
            assert!(attributes(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn a_brace_after_a_word_without_an_end_is_reported_to_the_end_of_its_line() {
        for (source, written) in [
            ("[語]{読み=x", "{読み=x"),
            ("[語]{読み=", "{読み="),
            ("[語]{読み＝x", "{読み＝x"),
            ("[語]{読み=\"x は", "{読み=\"x は"),
            ("[語]{#a", "{#a"),
            ("[語]{.a", "{.a"),
            ("[語]{@読み", "{@読み"),
            ("[語]{@ 読み=x", "{@ 読み=x"),
            ("[語]{@ 読み＝x", "{@ 読み＝x"),
            ("[語]{@ #a", "{@ #a"),
            ("[語]{ \t読み=x は \t", "{ \t読み=x は"),
            ("[語]{読み=x は  \n続き", "{読み=x は"),
            ("[語]{読み=x は、[語]{", "{読み=x は、[語]{"),
            ("[語]{#a{b}後", "{#a{b}後"),
            ("[語]{a=b {c}後", "{a=b {c}後"),
            ("[語]{a=b {#c} d=e}後", "{a=b {#c} d=e}後"),
            ("[語](u){a=b", "{a=b"),
            ("*[語]{a=b*", "{a=b*"),
            ("# [語]{読み=x ##", "{読み=x"),
            ("題[語]{読み=x\n===", "{読み=x"),
            ("> [語]{読み=x\n> 続き}", "{読み=x"),
            ("|[語]{読み=x |\n|-|", "{読み=x"),
            ("[語]{読み=x\r続き}", "{読み=x"),
        ] {
            for source in [source.to_owned(), source.replace('\n', "\r\n")] {
                let mut found = notes(&source);
                found.retain(|(kind, _)| *kind == MalformedAttributes);
                assert_eq!(found, [note(MalformedAttributes, written)], "{source:?}");
                assert!(strings(&source)[0].contains('{'), "{source:?}");
            }
        }
        let source = "[岡本]{読み=x は、[東京]{読み=y}へ";
        assert_eq!(strings(source), ["[岡本]{読み=x は、東京へ"]);
        assert_eq!(
            attributes(source),
            [attribute("東京", Place, &[("読み", "y")])]
        );
        assert_eq!(
            notes(source),
            [note(MalformedAttributes, "{読み=x は、[東京]{読み=y}へ")]
        );
        let source = "[a]{x= [b]{@y= と\n[c]{z=1 後\n";
        assert_eq!(
            notes(source),
            [
                note(MalformedAttributes, "{x= [b]{@y= と"),
                note(MalformedAttributes, "{@y= と"),
                note(MalformedAttributes, "{z=1 後"),
            ]
        );
    }

    #[test]
    fn an_ordinary_brace_without_an_end_is_not_reported() {
        assert_plain(&[
            "[a]{",
            "[a]{ b",
            "[a]{ b = c",
            "[a]{b c=d",
            "[a]{b [c]{d}",
            "[a]{b{c=d}",
            "[a]{#",
            "[a]{# b",
            "[a]{.",
            "[a]{..a",
            "[a]{...",
            "[a]{... b=c",
            "[a]{@",
            "[a]{@ b",
            "[a]{=b",
            "[a]{＝b",
            "[a]{\"b=c",
            "a{b=c",
            "{#a b",
        ]);
        for source in [
            "[a]\\{b=c",
            "[a\\]{b=c",
            "[a]&#123;b=c",
            "`[a]{b=c`",
            "<b title=\"[a]{b=c\">",
            "<!-- [a]{b=c -->",
            "<https://a.b/[a]{b=c>",
            "[x](u[a]{b=c)",
            "[x](u \"[a]{b=c\")",
            "![[a]{b=c](u)",
            "[a]{\nb=c",
            "[a]{b\nc=d}",
        ] {
            assert_eq!(notes(source), [], "{source}");
        }
    }

    #[test]
    fn a_slip_does_not_take_the_end_of_another_brace() {
        for (source, text, found) in [
            ("[a]{x [b]{y=1}", "[a]{x b", vec![]),
            ("[a]{x [b]{y=1} z}", "[a]{x b z}", vec![]),
            (
                "[a]{x=\"b c [d]{y=1} e}",
                "[a]{x=\"b c d e}",
                vec!["{x=\"b c [d]{y=1} e}"],
            ),
            ("[a]{x=\"{#b}\" y}", "[a]{x=\"\" y}", vec!["{x=\"{#b}\" y}"]),
            (
                "[a]{b c=1} [d]{e f=2}",
                "[a]{b c=1} [d]{e f=2}",
                vec!["{b c=1}", "{e f=2}"],
            ),
        ] {
            assert_eq!(strings(source), [text], "{source}");
            let found: Vec<_> = found
                .into_iter()
                .map(|written| note(MalformedAttributes, written))
                .collect();
            assert_eq!(notes(source), found, "{source}");
        }
    }

    #[test]
    fn notes_and_elements_inside_a_value_are_dropped() {
        for value in [
            "\"[a][b]\"",
            "\"*a* **b** ~c~\"",
            "\"![*a*](b)\"",
            "\"{.b}\"",
            "\"[a]{@b=c}\"",
        ] {
            let source = format!("前[語]{{読み={value}}}後");
            assert_eq!(strings(&source), ["前語後"], "{source}");
            assert!(notes(&source).is_empty(), "{source}");
            assert_eq!(inlines(&source).len(), 1, "{source}");
        }
        let source = "前*甲[語]{読み=\"b*c\"}乙*後";
        assert_eq!(strings(source), ["前*甲語乙*後"]);
        assert!(notes(source).is_empty());
    }

    #[test]
    fn a_word_at_the_end_of_a_heading_has_attributes_and_the_heading_has_the_id() {
        for (source, heading, word) in [
            ("# 題 [語]{読み=ご} {#a}", "a: 題 語", "語"),
            ("# 題 [語]{読み=ご #a}", "a: 題 語", "語"),
            ("# 題 [語 ]{#a 読み=ご} #", "a: 題 語", "語"),
            ("# 題 [語]{読み=ご #a} 後", "題 <a>語 後", "語"),
            ("# 題 [語]{読み=ご}", "題 語", "語"),
        ] {
            assert_eq!(marked(source), [heading], "{source}");
            assert_eq!(
                attributes(source),
                [attribute(word, Place, &[("読み", "ご")])],
                "{source}"
            );
        }
    }

    #[test]
    fn a_value_does_not_leave_its_table_cell() {
        let source = "| [a]{x=\"b\\|c\"} | [d]{y=e \\| z=1} | [f]{x=g | h} |\n|-|-|-|-|\n";
        assert_eq!(strings(source), ["a", "[d]{y=e | z=1}", "[f]{x=g", "h}"]);
        assert_eq!(
            attributes(source),
            [attribute("a", Place, &[("x", "b\\|c")])]
        );
        assert_eq!(
            notes(source),
            [
                note(MalformedAttributes, "{y=e \\| z=1}"),
                note(MalformedAttributes, "{x=g"),
            ]
        );
    }

    #[test]
    fn line_ends_do_not_change_attributes() {
        let source = "甲[a\nb]{読み=\"c d\"}\n[乙]{@ x=1}\n[丙]{x=1\ny=2}\n[丁]{x=\"1\ny=2\"}\n";
        let crlf = source.replace('\n', "\r\n");
        assert_eq!(strings(source), strings(&crlf));
        assert_eq!(attributes(source), attributes(&crlf));
        assert_eq!(attributes(source).len(), 2);
        let lf_notes: Vec<_> = notes(&crlf)
            .into_iter()
            .map(|(kind, written)| (kind, written.replace("\r\n", "\n")))
            .collect();
        assert_eq!(notes(source), lf_notes);
        assert_eq!(lf_notes.len(), 2);
    }

    #[test]
    fn reads_long_runs_of_attributes() {
        for unit in [
            "[a]{y=",
            "[a]{y=[a]{y=1 z=1 ",
            "[a]{#b y=",
            "[a]{y=\"",
            "[a]{y=\"{",
            "[a]{y=\\\"",
            "[a]{y=\"\\",
            "[a]{y=\" z=\"",
            "[a]{x ",
            "[a]{x= ",
            "[a]{x＝",
            "[a]{x= {",
            "[a]{#x ",
            "[a]{x= [b]{y=1}",
            "[a]{x}",
            "[a]{x=1}",
            "[a]{x=*b}*",
            "[a]{x=`}`",
            "[a]{@ ",
            "[[a]{x=1}]{y=",
        ] {
            let run = unit.repeat(60_000 / unit.len());
            let blanks = " ".repeat(20_000);
            let pairs = "z=1 ".repeat(5_000);
            for source in [
                format!("{run}\n"),
                format!("{run}}}\n"),
                format!("{run}`}}`\n"),
                format!("{run}{blanks}z=1 {pairs}`}}`\n"),
                format!("{run} {pairs}#a #b}}\n"),
                format!("{run}{blanks}\n{blanks}\n"),
                format!("| {} |\n|-|\n", run.replace("}", "} | ")),
            ] {
                assert!(!parse(&source).blocks().is_empty());
            }
        }
    }

    /// 脚注の参照の位置に `<名前>` を入れた論理テキスト。本文と結びついた参照は `<名前=本文のソースの行の番号>`。
    fn referenced(source: &str) -> Vec<String> {
        let file = parse(source);
        texts(&file)
            .into_iter()
            .map(|text| {
                let mut marked = text.as_str().to_owned();
                for inline in text.inlines().iter().rev() {
                    if let InlineKind::FootnoteRef { label, target } = &inline.kind {
                        assert_eq!(inline.range.start, inline.range.end);
                        let written = &source[inline.source.start..inline.source.end];
                        assert!(written.starts_with("[^") && written.ends_with(']'));
                        let target = target.map_or(String::new(), |id| {
                            let body = &file.blocks()[id.0 as usize];
                            assert!(matches!(body.kind, BlockKind::Footnote { .. }));
                            let line = source[..body.source.start].matches('\n').count();
                            format!("={line}")
                        });
                        marked.insert_str(inline.range.start, &format!("<{label}{target}>"));
                    }
                }
                marked
            })
            .collect()
    }

    fn assert_referenced(cases: &[(&str, &str)]) {
        for (source, expected) in cases {
            assert_eq!(referenced(source)[0], *expected, "{source:?}");
        }
    }

    #[test]
    fn every_reference_points_to_the_first_body_of_its_name_in_the_file() {
        for (source, expected) in [
            ("甲[^a]乙[^a]。\n\n[^a]: 注\n", "甲<a=2>乙<a=2>。"),
            ("甲[^a]\n\n[^a]: 一\n\n[^a]: 二\n", "甲<a=2>"),
            ("甲[^b][^a]\n\n[^a]: 一\n[^b]: 二\n", "甲<b=3><a=2>"),
            ("甲[^a]\n\n> - [^a]: 一\n\n[^a]: 二\n", "甲<a=2>"),
            ("甲[^a]\n\n[^b]: 外\n\n    [^a]: 内\n", "甲<a=4>"),
            ("# 甲[^a]\n\n[^a]: 注\n", "甲<a=2>"),
            ("*甲[^a]*\n\n[^a]: 注\n", "甲<a=2>"),
            ("|甲[^a]|\n|-|\n\n[^a]: 注\n", "甲<a=3>"),
            ("甲![^a]\n\n[^a]: 注\n", "甲!<a=2>"),
        ] {
            assert_referenced(&[(source, expected)]);
        }
        assert_eq!(
            referenced("[^a]: 注[^a][^b]\n\n甲[^a]\n"),
            ["注<a=0><b>", "甲<a=0>"]
        );
    }

    #[test]
    fn names_are_compared_as_the_parser_compares_them() {
        for (reference, body) in [
            ("Note", "nOTE"),
            ("Ä", "ä"),
            ("Σς", "σσ"),
            ("Straße", "STRASSE"),
            ("ẞ", "ss"),
            ("a  b", "A b"),
            (" a ", "a"),
            ("a\\]", "a\\]"),
            ("a: b", "a: b"),
            ("a\\ ", "a\\ "),
            ("a\\\\", "a\\\\"),
        ] {
            let source = format!("甲[^{reference}]\n\n[^{body}]: 注\n");
            let [Some(target)] = targets(&source)[..] else {
                panic!("{source}");
            };
            assert_eq!(target, BlockId(1), "{source}");
        }
        for (reference, body) in [
            ("Ａ", "A"),
            ("が", "か\u{3099}"),
            ("ı", "i"),
            ("a\\_", "a_"),
        ] {
            let source = format!("甲[^{reference}]\n\n[^{body}]: 注\n");
            assert_eq!(targets(&source), [None], "{source}");
        }
        assert_eq!(
            referenced("|甲[^a\\|b]|\n|-|\n\n[^a|b]: 注\n")[0],
            "甲<a|b=3>"
        );
    }

    fn targets(source: &str) -> Vec<Option<BlockId>> {
        texts(&parse(source))
            .into_iter()
            .flat_map(LogicalText::inlines)
            .filter_map(|inline| match &inline.kind {
                InlineKind::FootnoteRef { target, .. } => Some(*target),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reference_without_a_body_has_no_target() {
        assert_referenced(&[
            ("前[^a]後", "前<a>後"),
            ("前[^a][^b]後", "前<a><b>後"),
            ("前![^a]後", "前!<a>後"),
            ("前[^a b]後", "前<a b>後"),
            ("前[^ a \t b ]後", "前<a b>後"),
            ("前[^a\\]b]後", "前<a\\]b>後"),
            ("前[^a`]後", "前<a`>後"),
            ("前[^a`b`]後", "前<a`b`>後"),
            ("前[^*a*]後", "前<*a*>後"),
            ("前[^a&amp;b]後", "前<a&amp;b>後"),
            ("前[^a<b>]後", "前<a<b>>後"),
            ("前[^a{#b}]後", "前<a{#b}>後"),
            ("前[^a(b)]後", "前<a(b)>後"),
            ("前[^a](後", "前<a>(後"),
            ("前[^a][]後", "前<a>[]後"),
            ("前[^a][ ]後", "前<a>[ ]後"),
            ("前[^a]: 後", "前<a>: 後"),
            ("[[^a]]", "[<a>]"),
            ("[甲[^a]](u)", "甲<a>"),
            ("*甲[^a]*", "甲<a>"),
            ("前*甲[^a*b]後", "前*甲<a*b>後"),
            ("前[^a*b]後*", "前<a*b>後*"),
            ("# 甲[^a]", "甲<a>"),
            ("|甲[^a\\|b]|\n|-|\n", "甲<a|b>"),
            ("a[^a]\nb", "a<a> b"),
            ("甲[^a]\nb", "甲<a>b"),
            ("a\n[^a]b", "a <a>b"),
        ]);
        assert_eq!(
            inlines("前[^ a ]後"),
            [("footnote-ref", String::new(), "[^ a ]".to_owned())]
        );
        assert_eq!(notes("*甲[^a]*"), [note(Emphasis, "*甲[^a]*")]);
        assert!(notes("前[^*a*]後").is_empty());
    }

    #[test]
    fn what_the_parser_never_reads_as_a_reference_stays_as_it_is() {
        assert_referenced(&[
            ("前\\[^a]後", "前[^a]後"),
            ("前[^a\\]後", "前[^a]後"),
            ("前[\\^a]後", "前[^a]後"),
            ("前`[^a]`後", "前\u{FFFC}後"),
            ("前[^a`]`後", "前[^a\u{FFFC}後"),
            ("前[^a](u)後", "前^a後"),
            ("前[^a][b]後", "前[^a][b]後"),
            ("前[^a][b\nc]後", "前[^a][b c]後"),
            ("前[^]後", "前[^]後"),
            ("前[^ ]後", "前[^ ]後"),
            ("前[^a\nb]後", "前[^a b]後"),
            ("前[^a[b]]後", "前[^a[b]]後"),
            ("前[^a", "前[^a"),
            ("前［^a］後", "前［^a］後"),
            ("前[＾a]後", "前[＾a]後"),
            ("<https://a.b/[^a]>", "https://a.b/[^a]"),
            ("前<b title=\"[^a]\">後", "前後"),
        ]);
        let long = format!("前[^{}]後", "注".repeat(334));
        assert_eq!(referenced(&long), [long]);
        let file = parse("前![甲[^a]](u)");
        let [inline] = texts(&file)[0].inlines() else {
            panic!("{file:?}");
        };
        assert!(matches!(&inline.kind, InlineKind::Image(image) if image.alt == "甲[^a]"));
    }

    #[test]
    fn a_reference_without_a_body_is_where_the_parser_reads_one_with_a_body() {
        for written in [
            "[^a]",
            "[^a][b]",
            "[^a][]",
            "[^a][^]",
            "[^a][^ ]",
            "[^a][^b]",
            "[^a]\\[b]",
            "[^a]\\[]",
            "[^a] [b]",
            "[^a][\n]",
            "[^a][b\\]",
            "[^a][b`]`]",
            "[b][^a]",
            "[^a]](u)",
            "[^a*b]*",
            "~[^a~]",
            "[^a]{#x}",
            "{#x}[^a]",
            "[^\\a]",
            "[^a\\\\]",
            "[^a\\\\\\]]",
            "[^\u{B}]",
            "![^a]![b]",
        ] {
            let source = format!("前{written}後\n");
            let label = source
                .split("[^")
                .nth(1)
                .unwrap()
                .split(']')
                .next()
                .unwrap();
            let with_body = format!("{source}\n[^a]: 注\n[^b]: 注\n[^{label}]: 注\n");
            assert_eq!(strings(&source)[0], strings(&with_body)[0], "{source}");
            let found = |source: &str| {
                let found = inlines(source).into_iter();
                found.filter(|(name, ..)| *name == "footnote-ref").count()
            };
            assert_eq!(found(&source), found(&with_body), "{source}");
        }
    }

    #[test]
    fn a_reference_after_the_last_braces_of_a_heading_makes_an_anchor() {
        for body in ["", "\n\n[^1]: 注\n"] {
            assert_eq!(marked(&format!("# 題 {{#a}}[^1]{body}"))[0], "題 <a>");
            assert_eq!(marked(&format!("# 題 [^1] {{#a}}{body}"))[0], "a: 題");
            assert_eq!(marked(&format!("# 題[^1]{{#a}}{body}"))[0], "a: 題");
        }
    }

    #[test]
    fn braces_after_a_reference_stay_as_text() {
        for body in ["", "\n\n[^1]: 注\n"] {
            for (written, text) in [
                ("前[^1]{読み=x}後", "前{読み=x}後"),
                ("前[語][^1]{読み=x}後", "前[語]{読み=x}後"),
                ("前[^1]{@読み=x}後", "前{@読み=x}後"),
            ] {
                let source = format!("{written}{body}");
                assert_eq!(strings(&source)[0], text, "{source}");
                assert!(attributes(&source).is_empty(), "{source}");
                assert!(notes(&source).is_empty(), "{source}");
            }
            let word = format!("[語[^1]]{{読み=x}}{body}");
            assert_eq!(
                attributes(&word),
                [attribute("語", Place, &[("読み", "x")])]
            );
            let value = format!("[語]{{読み=[^1]}}{body}");
            assert_eq!(inlines(&value).len(), 1, "{value}");
        }
    }

    #[test]
    fn braces_inside_the_value_of_unreadable_braces_are_read() {
        let source = "[a]{#b y=[c]{x=1 #d}";
        assert_eq!(marked(source), ["[a]{#b y=<d>c"]);
        assert_eq!(attributes(source), [attribute("c", Place, &[("x", "1")])]);
        assert_eq!(
            notes(source),
            [note(MalformedAttributes, "{#b y=[c]{x=1 #d}")]
        );
    }

    /// 裸の URL の範囲を `<` と `>` で囲んだ論理テキスト。リンク先が文字列と違えば止める。
    fn linked(source: &str) -> Vec<String> {
        texts(&parse(source))
            .into_iter()
            .map(|text| {
                let mut marked = text.as_str().to_owned();
                for inline in text.inlines().iter().rev() {
                    if let InlineKind::Link { destination, title } = &inline.kind {
                        let TextSpan { start, end } = inline.range;
                        assert_eq!(text.as_str()[start..end], *destination, "{source:?}");
                        assert_eq!(*title, None);
                        assert!(source[inline.source.start..].starts_with("http"));
                        marked.insert(end, '>');
                        marked.insert(start, '<');
                    }
                }
                marked
            })
            .collect()
    }

    fn assert_linked(cases: &[(&str, &str)]) {
        for (source, expected) in cases {
            assert_eq!(linked(source)[0], *expected, "{source:?}");
        }
    }

    #[test]
    fn a_bare_url_is_a_link_to_itself() {
        assert_linked(&[
            ("https://a.b/c", "<https://a.b/c>"),
            (
                "前http://a.b/c?d=e&f=%20#g後",
                "前<http://a.b/c?d=e&f=%20#g>後",
            ),
            ("https://a https://b", "<https://a> <https://b>"),
            ("# https://a.b", "<https://a.b>"),
            ("|https://a.b|\n|-|\n", "<https://a.b>"),
            ("git+https://a.b", "git+<https://a.b>"),
            ("https://a.b/?u=http://c", "<https://a.b/?u=http://c>"),
            ("https://a.b/c_d_e~f", "<https://a.b/c_d_e~f>"),
        ]);
        assert_eq!(
            inlines("前https://a.b。"),
            [("link", "https://a.b".to_owned(), "https://a.b".to_owned())]
        );
    }

    #[test]
    fn a_url_ends_before_a_blank_a_full_width_character_or_a_tag() {
        for after in [
            " 後",
            "\t後",
            "\u{3000}後",
            "後",
            "。",
            "、",
            "）",
            "」",
            "］",
            "，",
            "　",
            "ｱ",
            "ａ",
            "é",
            "…",
            "\u{A0}",
            "→",
            "\u{200B}",
        ] {
            let source = format!("前https://a.b/c{after}d");
            assert_eq!(linked(&source), [format!("前<https://a.b/c>{after}d")]);
        }
        assert_linked(&[
            ("https://a.b<br>c", "<https://a.b>c"),
            ("https://a.b<c", "<https://a.b><c"),
            ("https://a.b\nc", "<https://a.b> c"),
            ("https://a.b/\\\nc", "<https://a.b/>\nc"),
            ("https://a.b`c`", "<https://a.b>\u{FFFC}"),
            ("https://a.b![c](d)", "<https://a.b>"),
            ("https://a.b/>c", "<https://a.b/>c>"),
        ]);
    }

    #[test]
    fn a_url_does_not_take_the_punctuation_at_its_end() {
        for mark in [
            ".", ",", ":", ";", "!", "?", "\"", "'", ")", "...", ").", "\")", "'),",
        ] {
            for after in ["", " d", "後"] {
                let source = format!("https://a.b/c{mark}{after}");
                assert_eq!(linked(&source), [format!("<https://a.b/c>{mark}{after}")]);
            }
        }
        assert_linked(&[
            (
                "https://a.b/c.d,e:f;g!h?i\"j'k)l",
                "<https://a.b/c.d,e:f;g!h?i\"j'k)l>",
            ),
            ("https://a.b/c_(d)", "<https://a.b/c_(d)>"),
            ("(https://a.b/c_(d))", "(<https://a.b/c_(d)>)"),
            ("https://a.b/(c))).", "<https://a.b/(c)>))."),
            ("https://a.b/)c(d)", "<https://a.b/)c(d)>"),
            ("https://a.b/(c.)", "<https://a.b/(c.)>"),
            ("https://a.b/(", "<https://a.b/(>"),
            ("[x https://a.b/]", "[x <https://a.b/>]"),
            ("[https://a.b]", "[<https://a.b>]"),
            ("[[https://a.b/c]]。", "[[<https://a.b/c>]]。"),
            ("([https://a.b/c].)", "([<https://a.b/c>].)"),
            ("https://a.b/[c]", "<https://a.b/[c]>"),
            ("[https://a.b/[c]]", "[<https://a.b/[c]>]"),
            ("https://a.b/[c]])", "<https://a.b/[c]>])"),
            ("https://a.b/]c[d]", "<https://a.b/]c[d]>"),
            ("https://a.b/[c)]", "<https://a.b/[c)]>"),
            ("https://a.b/(c])", "<https://a.b/(c])>"),
            ("[*https://a.b*]", "[<https://a.b>]"),
        ]);
    }

    #[test]
    fn a_scheme_without_a_host_or_inside_a_word_is_not_a_url() {
        for source in [
            "https://",
            "「https://」で始まる",
            "https://...",
            "https://)",
            "[https://]",
            "https:/a.b",
            "https:a.b",
            "HTTPS://a.b",
            "ftp://a.b",
            "xhttps://a.b",
            "https：//a.b",
        ] {
            assert_eq!(linked(source), [source]);
        }
        assert_linked(&[
            ("https\\://a.b", "https://a.b"),
            ("https:&#47;/a.b", "https://a.b"),
            ("\\https://a.b", "\\<https://a.b>"),
        ]);
    }

    #[test]
    fn a_url_is_not_read_inside_other_elements() {
        for source in [
            "[https://a.b](https://a.b)",
            "[x https://a.b](#y)",
            "<https://a.b>",
            "[*https://a.b*][r]\n\n[r]: u\n",
        ] {
            assert_eq!(inlines(source).len(), 1, "{source}");
        }
        for source in [
            "`https://a.b`",
            "<b title=\"https://a.b\">",
            "![https://a.b](u)",
            "[語]{出典=https://a.b}",
            "{#https://a.b}",
        ] {
            let found = inlines(source);
            assert!(found.iter().all(|(name, ..)| *name != "link"), "{source}");
        }
        assert!(texts(&parse("```\nhttps://a.b\n```\n")).is_empty());
    }

    #[test]
    fn a_url_keeps_escapes_and_marks_written_inside_it() {
        assert_linked(&[
            ("https://a.b/c\\_d", "<https://a.b/c_d>"),
            ("https://a.b/?c&amp;d", "<https://a.b/?c&d>"),
            ("https://a.b/\\.", "<https://a.b/>."),
            ("https://a.b/\\<c", "<https://a.b/><c"),
            ("https://a.b/&#x3042;", "<https://a.b/>あ"),
            ("https://a.b/_c_/d", "<https://a.b/_c_/d>"),
            ("https://a.b/**c*d*e**", "<https://a.b/**c*d*e**>"),
            ("https://a.b/~c~/~~d~~", "<https://a.b/~c~/~~d~~>"),
            ("*https://a.b*", "<https://a.b>"),
            ("**前https://a.b**後", "前<https://a.b>後"),
            ("https://a.b/*c d*", "<https://a.b/>c d"),
            ("https://a.b/*c後*", "<https://a.b/>c後"),
            ("https://a.b/*c<br>*", "<https://a.b/>c"),
        ]);
        assert!(notes("https://a.b/_c_/d").is_empty());
        assert!(notes("https://a.b/[c][d]/e").is_empty());
        assert_eq!(notes("*https://a.b*"), [note(Emphasis, "*https://a.b*")]);
        assert_eq!(notes("https://a.b/*c d*"), [note(Emphasis, "*c d*")]);
        let source = "https://a.b/_c\\__";
        let file = parse(source);
        let text = texts(&file)[0];
        let written: Vec<_> = text
            .segments()
            .iter()
            .map(|segment| &source[segment.source.start..segment.source.end])
            .collect();
        assert_eq!(written, ["https://a.b/_c", "\\_", "_"]);
    }

    #[test]
    fn a_url_ends_where_braces_or_a_reference_is_read() {
        for body in ["", "\n\n[^a]: 注\n"] {
            for (written, text) in [
                ("https://a.b/{#c}d", "<https://a.b/>d"),
                ("https://a.b/{.c}d", "<https://a.b/>d"),
                ("https://a.b[^a]d", "<https://a.b>d"),
                ("https://a.b[^a](後", "<https://a.b>(後"),
                ("https://a.b/{c}/{d=e}", "<https://a.b/{c}/{d=e}>"),
                ("[https://a.b]{読み=c}", "<https://a.b>"),
                ("[https://a.b]{#c}", "<https://a.b>"),
                ("[*https://a.b*]{読み=c}", "<https://a.b>"),
                ("[https://a.b 甲]{読み=c}", "<https://a.b> 甲"),
                ("# https://a.b/ {#c}", "<https://a.b/>"),
            ] {
                let source = format!("{written}{body}");
                assert_eq!(linked(&source)[0], text, "{source}");
            }
        }
        assert_eq!(
            inlines("[https://a.b]{読み=c}"),
            [
                (
                    "attributes",
                    "https://a.b".to_owned(),
                    "[https://a.b]{読み=c}".to_owned()
                ),
                ("link", "https://a.b".to_owned(), "https://a.b".to_owned()),
            ]
        );
        assert_eq!(
            notes("[https://a.b]{c=d e}"),
            [note(MalformedAttributes, "{c=d e}")]
        );
    }

    #[test]
    fn line_ends_do_not_change_references_and_urls() {
        let source = "甲[^a]\n乙https://a.b\nc[^無]\nhttps://d/*e*\\\n[^a\nb]\n\n> [^x][y\n> z] https://a\n\n[^a]: 一\n    二\n";
        let crlf = source.replace('\n', "\r\n");
        assert_eq!(referenced(source), referenced(&crlf));
        assert_eq!(linked(source), linked(&crlf));
        assert_eq!(notes(source).len(), notes(&crlf).len());
    }

    #[test]
    fn reads_long_runs_of_references_and_urls() {
        let bodies = "[^a]: 注\n".repeat(20_000);
        for unit in [
            "[^a]",
            "[^b]",
            "[^b",
            "[^b\\[",
            "[^b][",
            "[^b][c",
            "[^b*]*",
            "*a[^b*]",
            "https://",
            "https://a",
            "https://a ",
            "https://a.) ",
            "https://a/*",
            "https://a/(",
            "https://a/)",
            "https://a/[",
            "https://a/]",
            "[https://a/([)]",
            "https://a/*b*",
            "https://a/{#b}",
            "https://a\\_",
            "https://...",
            "*https://a/ b*",
        ] {
            let run = unit.repeat(200_000 / unit.len());
            for source in [
                format!("{run}\n\n{bodies}"),
                format!("{run} {}\n", "b*".repeat(20_000)),
                format!("{run}{}\n", "b*".repeat(20_000)),
            ] {
                assert!(!parse(&source).blocks().is_empty());
            }
        }
    }
}
