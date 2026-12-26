//! front matter：ファイルの先頭の YAML を、文書のメタデータにする。

use std::collections::{BTreeMap, BTreeSet};

use saphyr::Scalar;
use saphyr_parser::{Event, Marker, Parser, Span};

use super::{Draft, DraftBlock};
use crate::model::{BlockKind, MetaValue, Metadata, SourceSpan, SyntaxNote, SyntaxNoteKind};

/// 一番外側の表を1段目と数えた、入れ子の深さの上限。
const MAX_DEPTH: usize = 32;
/// キーと値を合わせた数の上限。エイリアスで写した分も数える。
const MAX_NODES: usize = 10_000;
/// エイリアスで写してよい文字のバイト数。
const MAX_COPIED_BYTES: usize = 1 << 20;

const SYNTAX: &str = "YAML の書き方が正しくありません。";
const SECOND_DOCUMENT: &str = "2つ目の YAML の文書が始まっています。1つにまとめてください。";
const NOT_A_TABLE: &str = "一番外側が、キーと値の組ではありません。";
const REPEATED_KEY: &str = "同じキーが2回あります。";
const COMPLEX_KEY: &str = "キーに、値の並びや表は書けません。";
const UNREADABLE_VALUE: &str =
    "値を読み取れません。`!!` で書いた型か、`*` で書いた参照が正しくありません。";
const TOO_DEEP: &str = "入れ子が深すぎます。32段までにしてください。";
const TOO_MANY_NODES: &str =
    "キーと値が多すぎます。`*` の参照で写した分も含めて、1万個までにしてください。";
const TOO_MUCH_COPIED: &str = "`*` の参照で写した文字が多すぎます。";

/// ソースの start から始まる front matter を下書きに入れ、その後ろの本文が始まる位置を返す。なければ start を返す。
pub(super) fn read(source: &str, start: usize, draft: &mut Draft) -> usize {
    let Some(found) = find(source, start) else {
        return start;
    };
    let (entries, notes) = match parse(&source[found.yaml.start..found.yaml.end]) {
        Ok(entries) => (entries, Vec::new()),
        Err(fault) => {
            let at = found.yaml.start + fault.at;
            let note = SyntaxNote {
                kind: SyntaxNoteKind::FrontMatterInvalid {
                    detail: fault.detail.to_owned(),
                },
                source: SourceSpan {
                    start: at,
                    end: at + char_len(&source[at..]),
                },
            };
            (Vec::new(), vec![note])
        }
    };
    let id = draft.add(DraftBlock {
        kind: BlockKind::Metadata,
        source: found.whole,
        children: Vec::new(),
        text: None,
        notes,
    });
    draft.roots.push(id);
    draft.metadata = Some(Metadata {
        entries,
        source: found.whole,
    });
    found.body_start
}

/// 先頭の文字の長さ。行末とファイルの終わりでは 0。
fn char_len(rest: &str) -> usize {
    rest.chars()
        .next()
        .filter(|char| !matches!(char, '\n' | '\r'))
        .map_or(0, char::len_utf8)
}

struct Found {
    /// 開く行から閉じる行まで。最後の改行を含まない。
    whole: SourceSpan,
    /// 開く行と閉じる行のあいだ。
    yaml: SourceSpan,
    body_start: usize,
}

fn find(source: &str, start: usize) -> Option<Found> {
    let (first, yaml_start) = line(source, start);
    if first != "---" {
        return None;
    }
    let mut at = yaml_start;
    while at < source.len() {
        let (text, next) = line(source, at);
        if matches!(text, "---" | "...") {
            return Some(Found {
                whole: SourceSpan {
                    start,
                    end: at + text.len(),
                },
                yaml: SourceSpan {
                    start: yaml_start,
                    end: at,
                },
                body_start: next,
            });
        }
        at = next;
    }
    None
}

/// at から始まる行の、改行を除いた文字と、次の行の始まり。
fn line(source: &str, at: usize) -> (&str, usize) {
    let rest = &source[at..];
    let len = rest.find(['\n', '\r']).unwrap_or(rest.len());
    let newline = if rest[len..].starts_with("\r\n") {
        2
    } else {
        usize::from(len < rest.len())
    };
    (&rest[..len], at + len + newline)
}

/// front matter の誤り。
struct Fault {
    /// YAML の頭から数えたバイト位置。
    at: usize,
    detail: &'static str,
}

type Entries = Vec<(String, MetaValue)>;

/// saphyr の値の木は、再帰で作られて深さの制限もないので使わない。イベントを1つずつ受け取り、上限を超えたら止める。
fn parse(yaml: &str) -> Result<Entries, Fault> {
    let mut reader = Reader::new(yaml);
    for event in Parser::new_from_iter(yaml.chars()) {
        let (event, span) = event.map_err(|error| Fault {
            at: reader.offset(error.marker()),
            detail: SYNTAX,
        })?;
        reader.read(event, span)?;
    }
    reader.finish()
}

#[derive(Clone)]
struct Node {
    value: MetaValue,
    /// 書いたとおりの文字。`1.10` のようなキーを `1.1` にしないために使う。列と表にはない。
    text: Option<String>,
    /// 自分を含めた節の数。捨てたキーの分も数える。
    nodes: usize,
    /// 書いた文字のバイト数の合計。
    bytes: usize,
    /// 列と表の入れ子の深さ。
    depth: usize,
}

/// 閉じていない列か表。
struct Open {
    start: usize,
    anchor: usize,
    items: Items,
    nodes_before: usize,
    bytes_before: usize,
    depth: usize,
}

enum Items {
    Sequence(Vec<MetaValue>),
    Mapping {
        entries: Entries,
        names: BTreeSet<String>,
        /// `1` と `0x1` のように、書き方だけが違うキーを見つけるための、値の表記。
        values: BTreeSet<String>,
        /// 値を待っているキー。
        key: Option<String>,
    },
}

struct Reader<'a> {
    yaml: &'a str,
    /// 文字ごとのバイト位置。
    offsets: Vec<usize>,
    open: Vec<Open>,
    anchors: BTreeMap<usize, Node>,
    /// 一番外側の値の始まり。
    root_start: Option<usize>,
    root: Option<MetaValue>,
    nodes: usize,
    bytes: usize,
    /// YAML としては正しいが、メタデータにできない最初の箇所。書き方の誤りがあれば、そちらを先に知らせる。
    fault: Option<Fault>,
}

impl<'a> Reader<'a> {
    fn new(yaml: &'a str) -> Self {
        Self {
            yaml,
            offsets: yaml.char_indices().map(|(at, _)| at).collect(),
            open: Vec::new(),
            anchors: BTreeMap::new(),
            root_start: None,
            root: None,
            nodes: 0,
            bytes: 0,
            fault: None,
        }
    }

    /// saphyr の桁は BOM を数えないので、行と桁ではなく、文字の数で数えた番号から位置を求める。
    fn offset(&self, marker: &Marker) -> usize {
        self.offsets
            .get(marker.index())
            .copied()
            .unwrap_or(self.yaml.len())
    }

    fn note(&mut self, at: usize, detail: &'static str) {
        if self.fault.as_ref().is_none_or(|fault| at < fault.at) {
            self.fault = Some(Fault { at, detail });
        }
    }

    fn read(&mut self, event: Event<'_>, span: Span) -> Result<(), Fault> {
        let start = self.offset(&span.start);
        match event {
            Event::Scalar(text, style, anchor, tag) => {
                self.start_node(start);
                let tag = tag.filter(|tag| tag.is_yaml_core_schema());
                let scalar =
                    Scalar::parse_from_cow_and_metadata((&*text).into(), style, tag.as_ref());
                if scalar.is_none() {
                    self.note(start, UNREADABLE_VALUE);
                }
                let bytes = text.len();
                self.count(1, bytes)?;
                let node = Node {
                    value: scalar.map_or(MetaValue::Null, scalar_value),
                    text: Some(text.into_owned()),
                    nodes: 1,
                    bytes,
                    depth: 0,
                };
                self.finish_node(node, anchor, start);
            }
            Event::Alias(anchor) => {
                self.start_node(start);
                if let Some(node) = self.anchors.get(&anchor).cloned() {
                    self.count(node.nodes, node.bytes)?;
                    self.check_depth(node.depth, start)?;
                    self.finish_node(node, 0, start);
                } else {
                    // 自分自身の中を指す参照。
                    self.note(start, UNREADABLE_VALUE);
                }
            }
            Event::SequenceStart(anchor, _) => {
                self.open(start, anchor, Items::Sequence(Vec::new()))?;
            }
            Event::MappingStart(anchor, _) => {
                let items = Items::Mapping {
                    entries: Vec::new(),
                    names: BTreeSet::new(),
                    values: BTreeSet::new(),
                    key: None,
                };
                self.open(start, anchor, items)?;
            }
            Event::SequenceEnd | Event::MappingEnd => self.close(),
            _ => {}
        }
        Ok(())
    }

    fn start_node(&mut self, start: usize) {
        if !self.open.is_empty() {
            return;
        }
        if self.root_start.is_some() {
            self.note(start, SECOND_DOCUMENT);
        } else {
            self.root_start = Some(start);
        }
    }

    fn count(&mut self, nodes: usize, bytes: usize) -> Result<(), Fault> {
        self.nodes += nodes;
        self.bytes += bytes;
        let detail = if self.nodes > MAX_NODES {
            TOO_MANY_NODES
        } else if self.bytes > self.yaml.len() * 2 + MAX_COPIED_BYTES {
            TOO_MUCH_COPIED
        } else {
            return Ok(());
        };
        let at = self.root_start.unwrap_or(0);
        Err(Fault { at, detail })
    }

    /// 開いている列と表の中に、深さ depth の値を置けるかどうか。
    fn check_depth(&self, depth: usize, at: usize) -> Result<(), Fault> {
        if self.open.len() + depth > MAX_DEPTH {
            return Err(Fault {
                at,
                detail: TOO_DEEP,
            });
        }
        Ok(())
    }

    fn open(&mut self, start: usize, anchor: usize, items: Items) -> Result<(), Fault> {
        self.start_node(start);
        self.check_depth(1, start)?;
        self.open.push(Open {
            start,
            anchor,
            items,
            nodes_before: self.nodes,
            bytes_before: self.bytes,
            depth: 1,
        });
        self.count(1, 0)
    }

    fn close(&mut self) {
        let Some(open) = self.open.pop() else {
            return;
        };
        let value = match open.items {
            Items::Sequence(values) => MetaValue::Sequence(values),
            Items::Mapping { entries, .. } => MetaValue::Mapping(entries),
        };
        let node = Node {
            value,
            text: None,
            nodes: self.nodes - open.nodes_before,
            bytes: self.bytes - open.bytes_before,
            depth: open.depth,
        };
        self.finish_node(node, open.anchor, open.start);
    }

    /// 読み終えた値を、アンカーの表と、それを含む列か表に入れる。
    fn finish_node(&mut self, node: Node, anchor: usize, start: usize) {
        // 0 はアンカーがないことを表す。
        if anchor != 0 {
            self.anchors.insert(anchor, node.clone());
        }
        let Some(parent) = self.open.last_mut() else {
            self.root.get_or_insert(node.value);
            return;
        };
        parent.depth = parent.depth.max(node.depth + 1);
        let detail = match &mut parent.items {
            Items::Sequence(items) => {
                items.push(node.value);
                None
            }
            Items::Mapping {
                entries,
                names,
                values,
                key,
            } => match (key.take(), node.text) {
                (Some(name), _) => {
                    entries.push((name, node.value));
                    None
                }
                (None, None) => {
                    *key = Some(String::new());
                    Some(COMPLEX_KEY)
                }
                (None, Some(name)) => {
                    let is_new_name = names.insert(name.clone());
                    let is_new_value = values.insert(format!("{:?}", node.value));
                    *key = Some(name);
                    (!is_new_name || !is_new_value).then_some(REPEATED_KEY)
                }
            },
        };
        if let Some(detail) = detail {
            self.note(start, detail);
        }
    }

    fn finish(self) -> Result<Entries, Fault> {
        match (self.fault, self.root) {
            (Some(fault), _) => Err(fault),
            (None, None) => Ok(Vec::new()),
            (None, Some(MetaValue::Mapping(entries))) => Ok(entries),
            (None, Some(_)) => Err(Fault {
                at: self.root_start.unwrap_or(0),
                detail: NOT_A_TABLE,
            }),
        }
    }
}

fn scalar_value(scalar: Scalar<'_>) -> MetaValue {
    match scalar {
        Scalar::Null => MetaValue::Null,
        Scalar::Boolean(value) => MetaValue::Bool(value),
        Scalar::Integer(value) => MetaValue::Integer(value),
        Scalar::FloatingPoint(value) => MetaValue::Float(value.into_inner()),
        Scalar::String(value) => MetaValue::String(value.into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::DraftId;
    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};

    /// front matter の後ろの位置、メタデータ、所見（範囲の文字列と文）。
    fn read_at(source: &str, start: usize) -> (usize, Option<Metadata>, Vec<(SourceSpan, String)>) {
        let mut draft = Draft::default();
        let next = read(source, start, &mut draft);
        let mut notes = Vec::new();
        match &draft.metadata {
            None => assert_eq!((next, &draft), (start, &Draft::default())),
            Some(metadata) => {
                assert_eq!((draft.blocks.len(), &draft.roots), (1, &vec![DraftId(0)]));
                let block = &draft.blocks[0];
                assert_eq!(block.kind, BlockKind::Metadata);
                assert_eq!(block.source, metadata.source);
                assert_eq!((&block.children, &block.text), (&Vec::new(), &None));
                for note in &block.notes {
                    let SyntaxNoteKind::FrontMatterInvalid { detail } = &note.kind else {
                        panic!("{:?}", note.kind);
                    };
                    notes.push((note.source, detail.clone()));
                }
            }
        }
        (next, draft.metadata, notes)
    }

    fn entries(yaml: &str) -> Vec<(String, MetaValue)> {
        let source = format!("---\n{yaml}\n---\n");
        let (next, metadata, notes) = read_at(&source, 0);
        assert_eq!(notes, [], "{yaml:?}");
        assert_eq!(next, source.len());
        metadata.unwrap().entries
    }

    fn value(yaml: &str) -> MetaValue {
        let mut entries = entries(&format!("k: {yaml}"));
        assert_eq!(entries.len(), 1);
        entries.remove(0).1
    }

    /// 所見の位置を、YAML の中のバイト位置で返す。
    fn invalid(yaml: &str) -> (usize, String, String) {
        let source = format!("---\n{yaml}\n---\n本文。\n");
        let (next, metadata, mut notes) = read_at(&source, 0);
        assert_eq!(&source[next..], "本文。\n", "{yaml:?}");
        assert_eq!(metadata.unwrap().entries, [], "{yaml:?}");
        assert_eq!(notes.len(), 1, "{yaml:?}");
        let (span, detail) = notes.remove(0);
        assert!(!detail.is_ascii(), "{detail}");
        (
            span.start - 4,
            source[span.start..span.end].to_owned(),
            detail,
        )
    }

    fn string(text: &str) -> MetaValue {
        MetaValue::String(text.to_owned())
    }

    fn table(entries: &[(&str, MetaValue)]) -> Vec<(String, MetaValue)> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect()
    }

    #[test]
    fn reads_each_type_of_value() {
        for (yaml, expected) in [
            ("", MetaValue::Null),
            ("~", MetaValue::Null),
            ("null", MetaValue::Null),
            ("true", MetaValue::Bool(true)),
            ("False", MetaValue::Bool(false)),
            ("42", MetaValue::Integer(42)),
            ("-7", MetaValue::Integer(-7)),
            ("0x1F", MetaValue::Integer(31)),
            ("9223372036854775807", MetaValue::Integer(i64::MAX)),
            (
                "9223372036854775808",
                MetaValue::Float(9223372036854775808.0),
            ),
            ("1.5", MetaValue::Float(1.5)),
            ("-.inf", MetaValue::Float(f64::NEG_INFINITY)),
            ("言巻の本", string("言巻の本")),
            ("\"改行\\nと\\u3042\"", string("改行\nとあ")),
            ("'42'", string("42")),
            ("yes", string("yes")),
            ("2026-12-25", string("2026-12-25")),
            (
                "2026-12-25T10:00:00+09:00",
                string("2026-12-25T10:00:00+09:00"),
            ),
            ("すごい!! # 注釈", string("すごい!!")),
            ("|\n  一行目\n  二行目", string("一行目\n二行目\n")),
            (">-\n  a\n  b", string("a b")),
            ("[]", MetaValue::Sequence(Vec::new())),
            ("{}", MetaValue::Mapping(Vec::new())),
            (
                "[甲, 2, [true]]",
                MetaValue::Sequence(vec![
                    string("甲"),
                    MetaValue::Integer(2),
                    MetaValue::Sequence(vec![MetaValue::Bool(true)]),
                ]),
            ),
            (
                "\n  z: 1\n  a:\n  - 乙",
                MetaValue::Mapping(table(&[
                    ("z", MetaValue::Integer(1)),
                    ("a", MetaValue::Sequence(vec![string("乙")])),
                ])),
            ),
        ] {
            assert_eq!(value(yaml), expected, "{yaml:?}");
        }
        assert!(matches!(value(".nan"), MetaValue::Float(number) if number.is_nan()));
    }

    #[test]
    fn keeps_the_entries_in_written_order() {
        let read = entries("題: 一\nz: 1\n著者: 二\na: 2");
        let expected = table(&[
            ("題", string("一")),
            ("z", MetaValue::Integer(1)),
            ("著者", string("二")),
            ("a", MetaValue::Integer(2)),
        ]);
        assert_eq!(read, expected);
    }

    #[test]
    fn ignores_the_name_of_a_tag_and_follows_the_core_types() {
        assert_eq!(value("!ver 3"), MetaValue::Integer(3));
        assert_eq!(
            value("!list [1]"),
            MetaValue::Sequence(vec![MetaValue::Integer(1)])
        );
        assert_eq!(value("!!str 3"), string("3"));
        assert_eq!(value("!!float 3"), MetaValue::Float(3.0));
    }

    #[test]
    fn copies_the_value_of_an_alias() {
        let read = entries("a: &x [1]\nb: *x\nc: [*x, *x]");
        let one = MetaValue::Sequence(vec![MetaValue::Integer(1)]);
        let both = MetaValue::Sequence(vec![one.clone(), one.clone()]);
        assert_eq!(read, table(&[("a", one.clone()), ("b", one), ("c", both)]));
    }

    #[test]
    fn a_key_that_is_not_a_string_is_kept_as_written() {
        let read =
            entries("題: 0\n2024: 1\n1.10 : 2\nTrue: 3\n? 0x1F\n: 4\n: 5\n!!int 7: 6\n&k 8.0: 7");
        let keys: Vec<_> = read.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["題", "2024", "1.10", "True", "0x1F", "", "7", "8.0"]);
        assert_eq!(entries("? \n? 甲")[0].0, "");
        assert_eq!(entries("k: &k 1.10\n表: {*k : 1}")[1].1, {
            MetaValue::Mapping(table(&[("1.10", MetaValue::Integer(1))]))
        });
    }

    #[test]
    fn the_range_leaves_out_the_newline_after_the_closing_line() {
        for (newline, closing) in [("\n", "---"), ("\r\n", "---"), ("\r", "---"), ("\n", "...")] {
            for bom in ["", "\u{FEFF}"] {
                let head = format!("{bom}---{newline}題: 言巻{newline}{closing}");
                for tail in [
                    String::new(),
                    newline.to_owned(),
                    format!("{newline}{newline}# 章{newline}"),
                ] {
                    let source = format!("{head}{tail}");
                    let (next, metadata, notes) = read_at(&source, bom.len());
                    let metadata = metadata.unwrap();
                    assert_eq!(metadata.entries, table(&[("題", string("言巻"))]));
                    let span = SourceSpan {
                        start: bom.len(),
                        end: head.len(),
                    };
                    assert_eq!(metadata.source, span, "{source:?}");
                    assert_eq!(
                        next,
                        head.len() + tail.len().min(newline.len()),
                        "{source:?}"
                    );
                    assert_eq!(notes, []);
                }
            }
        }
    }

    #[test]
    fn closes_at_the_first_closing_line() {
        let source = "---\na: 1\n...\nb: 2\n---\n";
        let (next, metadata, _) = read_at(source, 0);
        assert_eq!(
            metadata.unwrap().entries,
            table(&[("a", MetaValue::Integer(1))])
        );
        assert_eq!(&source[next..], "b: 2\n---\n");
    }

    #[test]
    fn an_empty_front_matter_has_no_entries_and_no_note() {
        for source in [
            "---\n---\n",
            "---\n...",
            "---\n\n---\n",
            "---\n# 注釈だけ\n\n---\n",
        ] {
            let (next, metadata, notes) = read_at(source, 0);
            assert_eq!(next, source.len());
            assert_eq!(metadata.unwrap().entries, []);
            assert_eq!(notes, [], "{source:?}");
        }
    }

    #[test]
    fn only_lines_of_three_hyphens_at_the_top_open_and_close() {
        for source in [
            "",
            "---",
            "---\n",
            "---\na: 1\n",
            "---\na: 1\n--- \n",
            "---\na: 1\n ---\n",
            "---\na: 1\n----\n",
            "---\na: 1\n....\n",
            "--- \na: 1\n---\n",
            " ---\na: 1\n---\n",
            "----\na: 1\n---\n",
            "...\na: 1\n---\n",
            "\n---\na: 1\n---\n",
            "本文。\n\n---\na: 1\n---\n",
        ] {
            assert_eq!(read_at(source, 0), (0, None, Vec::new()), "{source:?}");
        }
    }

    #[test]
    fn notes_the_position_of_a_yaml_error_in_bytes() {
        for (yaml, before, at) in [
            ("題: 全角の 値: 誤り", "題: 全角の 値", ":"),
            ("題: 言巻\n著者: \"一\\q\"", "題: 言巻\n著者: ", "\""),
            ("題: 言巻\r\n著者: @二", "題: 言巻\r\n著者: ", "@"),
            ("題: 言巻\r著者: @二", "題: 言巻\r著者: ", "@"),
            ("題: [一, 二", "題: [一, 二\n", "-"),
            ("a: 1\n\u{FEFF}b: 2", "a: 1\n", "\u{FEFF}"),
            ("a: 𠮷\0", "a: 𠮷", "\0"),
        ] {
            let (start, text, detail) = invalid(yaml);
            assert_eq!(
                (start, text.as_str()),
                (before.len(), at),
                "{yaml:?} {detail}"
            );
            assert_eq!(detail, SYNTAX);
        }
    }

    #[test]
    fn notes_a_repeated_key_at_the_second_one() {
        for (yaml, before) in [
            ("題: 1\n版: 2\n題: 3", "題: 1\n版: 2\n"),
            ("表: {甲: 1, 甲: 2}", "表: {甲: 1, "),
            ("1: a\n'1': b", "1: a\n"),
            ("1: a\n0x1: b", "1: a\n"),
            ("true: a\nTrue: b", "true: a\n"),
            ("? \n? \n? 1", "? \n? \n"),
        ] {
            let (start, _, detail) = invalid(yaml);
            assert_eq!(
                (start, detail.as_str()),
                (before.len(), REPEATED_KEY),
                "{yaml:?}"
            );
        }
    }

    #[test]
    fn notes_front_matter_whose_outermost_value_is_not_a_table() {
        for (yaml, at) in [
            ("# 注釈\n言巻", "言"),
            ("- 一\n- 二", "-"),
            ("42", "4"),
            ("null", "n"),
            ("\n本文。\n", "本"),
        ] {
            let (start, text, detail) = invalid(yaml);
            assert_eq!((start, text.as_str()), (yaml.find(at).unwrap(), at));
            assert_eq!(detail, NOT_A_TABLE);
        }
    }

    #[test]
    fn notes_values_that_the_metadata_cannot_hold() {
        for (yaml, before, expected) in [
            ("全: 1\n? [甲]\n: 2", "全: 1\n? ", COMPLEX_KEY),
            ("? {? [甲] : 1}\n: 2", "? ", COMPLEX_KEY),
            ("全: 1\n? {甲: 1}\n: 2", "全: 1\n? ", COMPLEX_KEY),
            ("全: !!int 甲", "全: ", UNREADABLE_VALUE),
            ("全: [&a [*a]]", "全: [&a [", UNREADABLE_VALUE),
            (
                "全: 1\n表:\n  !!int 甲: 1\n  乙: 2",
                "全: 1\n表:\n  ",
                UNREADABLE_VALUE,
            ),
            ("全: 1\n--- \nb: 2", "全: 1\n--- \n", SECOND_DOCUMENT),
        ] {
            let (start, _, detail) = invalid(yaml);
            assert_eq!(
                (start, detail.as_str()),
                (before.len(), expected),
                "{yaml:?}"
            );
        }
    }

    #[test]
    fn refuses_aliases_that_grow_the_metadata() {
        let mut lists = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();
        let mut keys = "a0: &a0 {x: 1}\n".to_owned();
        for level in 1..14 {
            let below = level - 1;
            let items = vec![format!("*a{below}"); 10].join(", ");
            lists += &format!("a{level}: &a{level} [{items}]\n");
            keys += &format!("a{level}: &a{level} {{? {{? *a{below} : 1}} : *a{below} }}\n");
        }
        for yaml in [lists, keys] {
            assert_eq!(invalid(&yaml).2, TOO_MANY_NODES);
        }
        let long = format!(
            "a: &a {}\nb: [{}]",
            "x".repeat(10_000),
            "*a, ".repeat(1_000)
        );
        assert_eq!(invalid(&long).2, TOO_MUCH_COPIED);
        let keys = format!(
            "a: &a {}\nb: [{}]",
            "0".repeat(10_000),
            "{*a : 1}, ".repeat(1_000)
        );
        assert_eq!(invalid(&keys).2, TOO_MUCH_COPIED);
    }

    #[test]
    fn refuses_deep_nesting_without_running_out_of_stack() {
        let nested = |depth| format!("a: {}{}", "[".repeat(depth), "]".repeat(depth));
        assert_eq!(entries(&nested(MAX_DEPTH - 1)).len(), 1);
        assert_eq!(invalid(&nested(MAX_DEPTH)).2, TOO_DEEP);

        let deep = 100_000;
        let mut stairs = String::new();
        for level in 0..1_000 {
            let indent = " ".repeat(level);
            stairs += &format!("{indent}a:\n");
        }
        for yaml in [
            "- ".repeat(deep),
            "? ".repeat(deep),
            format!("a:\n  {}", "- ".repeat(deep)),
            format!("a: 1\n? {}", ": ".repeat(deep)),
            stairs,
        ] {
            assert_eq!(invalid(&yaml).2, TOO_DEEP, "{:?}", &yaml[..10]);
        }
        for yaml in [
            "[".repeat(deep),
            "[? ".repeat(deep),
            format!("a: 1\r\n\u{FEFF}{}", "-\t".repeat(deep)),
        ] {
            assert_eq!(invalid(&yaml).2, SYNTAX, "{:?}", &yaml[..10]);
        }
    }

    #[test]
    fn refuses_deep_pairs_in_a_flow_sequence() {
        for head in ["[", "a: ["] {
            for pair in [": ", ":\n", ":\n ", "!t : "] {
                for tail in ["", "]"] {
                    let yaml = format!("{head}{}{tail}", pair.repeat(100_000));
                    // 表の中の `[ ]` では、続きの行を字下げしないと、書き方の誤りになる。
                    let expected = match (head, pair) {
                        ("a: [", ":\n") => SYNTAX,
                        _ => TOO_DEEP,
                    };
                    assert_eq!(invalid(&yaml).2, expected, "{head:?} {pair:?} {tail:?}");
                }
            }
        }
    }

    #[test]
    fn counts_the_depth_of_an_alias() {
        let nested = |outer: usize, inner: usize| {
            format!(
                "a: &a {}{}\nb: {}*a{}",
                "[".repeat(inner),
                "]".repeat(inner),
                "[".repeat(outer),
                "]".repeat(outer),
            )
        };
        assert_eq!(entries(&nested(15, 16)).len(), 2);
        assert_eq!(invalid(&nested(16, 16)).2, TOO_DEEP);
        assert_eq!(entries(&nested(31, 0).replace("&a ", "&a 1")).len(), 2);
    }

    #[test]
    fn hyphens_in_a_string_are_not_nesting() {
        let hyphens = "- ".repeat(60);
        let text = hyphens.trim_end();
        assert_eq!(value(&format!("|-\n  {text}")), string(text));
        assert_eq!(
            value(&format!("\"甲\n  {text}\"")),
            string(&format!("甲 {text}"))
        );
    }

    #[test]
    fn reads_the_deepest_front_matter_on_a_small_stack() {
        let read = || {
            let below = MAX_DEPTH - 1;
            let mut stairs = String::new();
            for level in 0..MAX_DEPTH {
                stairs += &format!("{}a:\n", " ".repeat(level));
            }
            for yaml in [
                format!("a: {}{}", "[".repeat(below), "]".repeat(below)),
                format!("a: {}{}", "{a: ".repeat(below), "}".repeat(below)),
                format!("a: [{}{}]", "[: ".repeat(15), "]".repeat(15)),
                format!("a:\n{}", "- ".repeat(below)),
                format!(
                    "a: &a {}{}\nb: [*a]",
                    "[".repeat(below - 1),
                    "]".repeat(below - 1)
                ),
                stairs,
            ] {
                entries(&yaml);
            }
        };
        let thread = std::thread::Builder::new().stack_size(512 * 1024);
        thread.spawn(read).unwrap().join().unwrap();
    }

    #[test]
    fn reads_the_body_after_front_matter() {
        for profile in [BodyProfile::Technical, BodyProfile::Novel] {
            for (yaml, note_count) in [("題: 言巻", 0), ("題: [", 1)] {
                let source =
                    format!("\u{FEFF}---\n{yaml}\n---\n# 章\n\n本文。\n\n---\na: 1\n---\n");
                let input = FileInput {
                    path: "a.md",
                    bytes: source.as_bytes(),
                };
                let file = read_file(input, &ReadOptions { profile });
                let kinds: Vec<_> = file
                    .blocks()
                    .iter()
                    .map(|block| block.kind.name())
                    .collect();
                assert_eq!(kinds[..3], ["metadata", "heading", "paragraph"]);
                assert_eq!(kinds.iter().filter(|kind| **kind == "metadata").count(), 1);
                let heading = file.blocks()[1].source;
                assert_eq!(&source[heading.start..heading.end], "# 章");
                let invalid = file
                    .notes()
                    .iter()
                    .filter(|note| matches!(note.kind, SyntaxNoteKind::FrontMatterInvalid { .. }));
                assert_eq!(invalid.count(), note_count);
                assert_eq!(file.metadata().unwrap().entries.len(), 1 - note_count);
            }
        }
    }

    #[test]
    fn returns_for_any_combination_of_yaml_symbols() {
        const PIECES: [&str; 40] = [
            "- ",
            "? ",
            ": ",
            "a",
            "a: ",
            "&a ",
            "*a",
            "!t ",
            "!!int ",
            "!!",
            "'",
            "\"",
            "\n",
            "\n ",
            "\n  ",
            "\n- ",
            "\r\n",
            "\r",
            "\t",
            " ",
            "[",
            "]",
            "{",
            "}",
            ", ",
            "|",
            ">2-",
            "#",
            "全",
            "𠮷",
            "\u{FEFF}",
            "--- ",
            "... ",
            "%YAML 1.2\n",
            "%TAG ! x\n",
            "\0",
            "\\",
            "\u{2028}",
            "1.0",
            "~",
        ];
        let mut state = 0x2545_F491_4F6C_DD1D_u64;
        let mut pick = |count: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as usize % count
        };
        for _ in 0..20_000 {
            let mut source = "---\n".to_owned();
            for _ in 0..pick(20) {
                source += PIECES[pick(PIECES.len())];
            }
            source += "\n---\n";
            let (_, metadata, notes) = read_at(&source, 0);
            let metadata = metadata.unwrap();
            assert!(notes.is_empty() || metadata.entries.is_empty());
            for (span, _) in notes {
                assert!(source.get(span.start..span.end).is_some(), "{source:?}");
                assert!(span.end <= metadata.source.end, "{source:?}");
            }
        }
    }
}
