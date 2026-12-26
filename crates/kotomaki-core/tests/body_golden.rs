//! 本文を読んだ結果を、コミットした期待する結果と比べる確認と、その比べ方の確認。

#[path = "body/support.rs"]
mod support;

#[path = "body/snapshot.rs"]
mod snapshot;

use std::fs;
use std::path::Path;

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::{
    AlertKind, Attribute, AttributeScope, Block, BlockId, BlockKind, FixedId, Image, ImagePath,
    Inline, InlineKind, LinkDefinition, MetaValue, Metadata, ParsedFile, ResolvedImagePath,
    Segment, SegmentKind, SourceSpan, SyntaxNote, SyntaxNoteKind, TextSpan,
};
use snapshot::{Mode, check, difference};
use support::{Dump, cases, golden_folder};

#[test]
fn golden_inputs_match_their_snapshots() {
    if let Err(message) = check(&golden_folder(), Mode::from_environment()) {
        panic!("{message}");
    }
}

/// ブロックを入れているブロックの、種類の名前とソースの範囲。
type Parent = (&'static str, SourceSpan);

/// 読んだ結果のうち、段落の分け方と場面転換によらない部分。
#[derive(Debug, PartialEq)]
struct Shared {
    /// 段落・場面転換・最上位の区切りのほかのブロックと、その親。
    blocks: Vec<(BlockKind, SourceSpan, Option<Parent>)>,
    /// 段落のほかのブロックの論理テキスト。
    texts: Vec<(String, Vec<Segment>)>,
    /// 段落の文字。行をつなぐ空白を除く。
    paragraph_chars: Vec<(String, SourceSpan, SegmentKind)>,
    /// すべてのブロックのインライン要素。ソースの順。脚注の参照の番号は、脚注の始まりの位置にする。
    inlines: Vec<(SourceSpan, InlineKind, String)>,
    notes: Vec<SyntaxNote>,
    link_definitions: Vec<LinkDefinition>,
    metadata: Option<Metadata>,
}

fn shared(file: &ParsedFile) -> Shared {
    let mut shared = Shared {
        blocks: Vec::new(),
        texts: Vec::new(),
        paragraph_chars: Vec::new(),
        inlines: Vec::new(),
        notes: file.notes().to_vec(),
        link_definitions: file.link_definitions().to_vec(),
        metadata: file.metadata().cloned(),
    };
    let block_at = |id: BlockId| &file.blocks()[id.0 as usize];
    for block in file.blocks() {
        let differs = match block.kind {
            BlockKind::Paragraph | BlockKind::SceneBreak => true,
            BlockKind::ThematicBreak => block.parent.is_none(),
            _ => false,
        };
        if !differs {
            let parent = block.parent.map(block_at);
            shared.blocks.push((
                block.kind.clone(),
                block.source,
                parent.map(|parent| (parent.kind.name(), parent.source)),
            ));
        }
        let Some(text) = &block.text else {
            continue;
        };
        let slice = |span: TextSpan| text.as_str()[span.start..span.end].to_owned();
        if block.kind == BlockKind::Paragraph {
            let written = text
                .segments()
                .iter()
                .filter(|segment| segment.kind != SegmentKind::Inserted);
            shared.paragraph_chars.extend(
                written.map(|segment| (slice(segment.logical), segment.source, segment.kind)),
            );
        } else {
            let segments = text.segments().to_vec();
            shared.texts.push((text.as_str().to_owned(), segments));
        }
        shared.inlines.extend(text.inlines().iter().map(|inline| {
            let mut kind = inline.kind.clone();
            if let InlineKind::FootnoteRef {
                target: Some(target),
                ..
            } = &mut kind
            {
                *target = BlockId(block_at(*target).source.start as u32);
            }
            (inline.source, kind, slice(inline.range))
        }));
    }
    shared
        .inlines
        .sort_by_key(|(source, kind, _)| (*source, kind.name()));
    shared
}

#[test]
fn both_profiles_differ_only_in_paragraphs_and_scene_breaks() {
    let mut compared = Vec::new();
    for name in names(&golden_folder()) {
        if !name.ends_with(".md") {
            continue;
        }
        let bytes = fs::read(golden_folder().join(&name)).unwrap();
        let read = |profile| {
            let input = FileInput {
                path: &name,
                bytes: &bytes,
            };
            read_file(input, &ReadOptions { profile })
        };
        let technical = read(BodyProfile::Technical);
        let novel = read(BodyProfile::Novel);
        // 段落の2行目からの画像だけの行は、小説の設定でだけ図になる。
        let figures = |file: &ParsedFile| {
            let blocks = file.blocks().iter();
            blocks.filter(|block| block.kind.name() == "figure").count()
        };
        // 下線が `-` の見出しは、小説の設定では段落と場面転換になる。
        let has_dash_heading = technical.notes().iter().any(|note| {
            let written = &technical.source_text()[note.source.start..note.source.end];
            note.kind == SyntaxNoteKind::SetextHeading && written.trim_end().ends_with('-')
        });
        if !has_dash_heading && figures(&technical) == figures(&novel) {
            assert_eq!(shared(&technical), shared(&novel), "{name}");
            compared.push(name);
        }
    }
    for name in ["novel-lines.both.md", "novel-scenes.both.md"] {
        assert!(compared.iter().any(|found| found == name), "{compared:?}");
    }
}

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    for (name, content) in files {
        fs::write(temp.path().join(name), content).unwrap();
    }
    temp
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn any_one_character_change_in_a_snapshot_fails() {
    let temp = folder(&[("empty.md", "")]);
    check(temp.path(), Mode::Update).unwrap();
    check(temp.path(), Mode::Compare).unwrap();
    let snapshot = fs::read_to_string(temp.path().join("empty.snap")).unwrap();

    for (at, found) in snapshot.char_indices() {
        let mut changed = snapshot.clone();
        changed.replace_range(at..at + found.len_utf8(), "#");
        fs::write(temp.path().join("empty.snap"), &changed).unwrap();
        let message = check(temp.path(), Mode::Compare).unwrap_err();
        assert!(message.contains("empty.snap"), "{message}");
        assert!(message.contains("\n- "), "{message}");
        assert!(message.contains("\n+ "), "{message}");
    }
}

#[test]
fn a_difference_only_in_line_ends_fails_visibly() {
    let temp = folder(&[("a.md", "")]);
    check(temp.path(), Mode::Update).unwrap();
    let path = temp.path().join("a.snap");
    let snapshot = fs::read_to_string(&path).unwrap();

    fs::write(&path, snapshot.replace('\n', "\r\n")).unwrap();
    let message = check(temp.path(), Mode::Compare).unwrap_err();
    assert!(message.contains("- profile: technical\\r\n"), "{message}");

    fs::write(&path, snapshot.trim_end()).unwrap();
    let message = check(temp.path(), Mode::Compare).unwrap_err();
    assert!(message.contains("（行末に改行がない）"), "{message}");
}

#[test]
fn missing_and_leftover_snapshots_fail_until_updated() {
    let temp = folder(&[("a.md", ""), ("b.both.md", ""), ("old.snap", "x\n")]);
    let message = check(temp.path(), Mode::Compare).unwrap_err();
    for name in [
        "a.snap",
        "b.both.novel.snap",
        "b.both.technical.snap",
        "old.snap",
    ] {
        assert!(message.contains(name), "{name}: {message}");
    }
    assert_eq!(names(temp.path()), ["a.md", "b.both.md", "old.snap"]);

    check(temp.path(), Mode::Update).unwrap();
    assert_eq!(
        names(temp.path()),
        [
            "a.md",
            "a.snap",
            "b.both.md",
            "b.both.novel.snap",
            "b.both.technical.snap",
        ]
    );
    check(temp.path(), Mode::Compare).unwrap();
}

#[test]
fn the_file_name_chooses_the_profile() {
    let temp = folder(&[("a.md", ""), ("b.novel.md", ""), ("c.both.md", "")]);
    let found: Vec<_> = cases(temp.path())
        .into_iter()
        .map(|case| (case.input, case.profile, case.snapshot))
        .collect();
    let expected = [
        ("a.md", BodyProfile::Technical, "a.snap"),
        ("b.novel.md", BodyProfile::Novel, "b.novel.snap"),
        ("c.both.md", BodyProfile::Technical, "c.both.technical.snap"),
        ("c.both.md", BodyProfile::Novel, "c.both.novel.snap"),
    ]
    .map(|(input, profile, snapshot)| (input.to_owned(), profile, snapshot.to_owned()));
    assert_eq!(found, expected);
}

#[test]
#[should_panic(expected = "a.markdown")]
fn a_file_that_is_neither_input_nor_snapshot_stops_the_test() {
    cases(folder(&[("a.md", ""), ("a.markdown", "")]).path());
}

#[test]
#[should_panic(expected = "a.both.novel.snap")]
fn two_inputs_for_one_snapshot_stop_the_test() {
    cases(folder(&[("a.both.md", ""), ("a.both.novel.md", "")]).path());
}

#[test]
#[should_panic(expected = "入力がない")]
fn a_folder_without_inputs_stops_the_test() {
    cases(folder(&[]).path());
}

#[test]
fn a_difference_is_shown_with_the_lines_around_it() {
    let expected = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
    let actual = "1\n2\n3\n4\n5\n6\n7\nx\n8\n9\n10\n11\n";
    assert_eq!(
        difference(expected, actual),
        "\
@@ 期待 5 行目、結果 5 行目
  5
  6
  7
+ x
  8
  9
  10
  11
- 12
"
    );
}

fn source(start: usize, end: usize) -> SourceSpan {
    SourceSpan { start, end }
}

fn logical(start: usize, end: usize) -> TextSpan {
    TextSpan { start, end }
}

fn block(kind: BlockKind, span: SourceSpan, parent: Option<u32>, children: &[u32]) -> Block {
    Block {
        kind,
        source: span,
        parent: parent.map(BlockId),
        children: children.iter().copied().map(BlockId).collect(),
        text: None,
    }
}

fn image() -> Image {
    Image {
        path: ImagePath {
            raw: "a.png".to_owned(),
            resolved: ResolvedImagePath::Relative("golden/a.png".to_owned()),
        },
        alt: "絵".to_owned(),
        title: None,
    }
}

fn dumped(text: &str, write: impl FnOnce(&mut Dump<'_>)) -> String {
    let mut dump = Dump::new(text);
    write(&mut dump);
    dump.finish()
}

#[test]
fn blocks_are_written_as_an_indented_tree_with_every_field() {
    let blocks = [
        block(BlockKind::BlockQuote, source(0, 4), None, &[1, 3]),
        block(
            BlockKind::List {
                ordered: true,
                tight: false,
            },
            source(0, 2),
            Some(0),
            &[2],
        ),
        block(
            BlockKind::ListItem { task: Some(true) },
            source(0, 1),
            Some(1),
            &[],
        ),
        block(
            BlockKind::Alert {
                kind: AlertKind::Tip,
            },
            source(2, 4),
            Some(0),
            &[],
        ),
        block(
            BlockKind::Heading {
                level: 2,
                id: Some(FixedId {
                    value: "g".to_owned(),
                    source: source(6, 7),
                }),
            },
            source(4, 7),
            None,
            &[],
        ),
        block(
            BlockKind::CodeBlock {
                language: None,
                content: "a\n\u{3000}\t\"\\".to_owned(),
            },
            source(7, 8),
            None,
            &[],
        ),
        block(
            BlockKind::Figure {
                image: image(),
                id: None,
            },
            source(8, 8),
            None,
            &[],
        ),
    ];
    let roots = [0, 4, 5, 6].map(BlockId);
    assert_eq!(
        dumped("abcdefgh", |dump| dump.blocks(&roots, &blocks)),
        r##"blocks:
  #0 block-quote 0..4 "abcd"
    #1 list 0..2 "ab"
      ordered: true
      tight: false
      #2 list-item 0..1 "a"
        task: true
    #3 alert 2..4 "cd"
      kind: tip
  #4 heading 4..7 "efg"
    level: 2
    id: "g" 6..7 "g"
  #5 code-block 7..8 "h"
    language: none
    content: "a\n\u{3000}\t\"\\"
  #6 figure 8..8 ""
    path: "a.png" -> relative "golden/a.png"
    alt: "絵"
    title: none
    id: none
"##
    );
}

#[test]
#[should_panic(expected = "親子の番号")]
fn a_parent_that_disagrees_with_the_children_stops_the_test() {
    let blocks = [
        block(BlockKind::BlockQuote, source(0, 1), None, &[1]),
        block(BlockKind::Paragraph, source(0, 1), None, &[]),
    ];
    dumped("a", |dump| dump.blocks(&[BlockId(0)], &blocks));
}

#[test]
#[should_panic(expected = "親子の番号")]
fn a_block_that_no_root_reaches_stops_the_test() {
    let blocks = [block(BlockKind::Paragraph, source(0, 1), None, &[])];
    dumped("a", |dump| dump.blocks(&[], &blocks));
}

#[test]
#[should_panic(expected = "1..2")]
fn a_range_inside_a_character_stops_the_test() {
    let blocks = [block(BlockKind::Paragraph, source(1, 2), None, &[])];
    dumped("あ", |dump| dump.blocks(&[BlockId(0)], &blocks));
}

#[test]
fn logical_text_is_written_with_segments_and_inlines() {
    let text = "あ&\u{FFFC}\n";
    let segments = [
        (logical(0, 3), source(0, 3), SegmentKind::Verbatim),
        (logical(3, 4), source(3, 8), SegmentKind::Replaced),
        (logical(4, 7), source(8, 11), SegmentKind::Replaced),
        (logical(7, 8), source(11, 12), SegmentKind::Inserted),
    ]
    .map(|(logical, source, kind)| Segment {
        logical,
        source,
        kind,
    });
    let inline = |range, source, kind| Inline {
        range,
        source,
        kind,
    };
    let inlines = [
        inline(
            logical(0, 3),
            source(0, 3),
            InlineKind::Attributes {
                scope: AttributeScope::Place,
                entries: vec![Attribute {
                    name: "ルビ".to_owned(),
                    value: "a".to_owned(),
                    source: source(0, 3),
                }],
            },
        ),
        inline(
            logical(4, 7),
            source(8, 11),
            InlineKind::Code {
                content: "x".to_owned(),
            },
        ),
        inline(
            logical(7, 7),
            source(11, 11),
            InlineKind::FootnoteRef {
                label: "n".to_owned(),
                target: Some(BlockId(7)),
            },
        ),
        inline(logical(7, 8), source(11, 12), InlineKind::LineBreak),
    ];
    assert_eq!(
        dumped("あ&amp;`x`\n", |dump| dump
            .logical_text(0, text, &segments, &inlines)),
        r##"text: "あ&\u{FFFC}\n"
segment: verbatim 0..3 "あ" <- 0..3 "あ"
segment: replaced 3..4 "&" <- 3..8 "&amp;"
segment: replaced 4..7 "\u{FFFC}" <- 8..11 "`x`"
segment: inserted 7..8 "\n" <- 11..12 "\n"
inline: attributes 0..3 "あ" <- 0..3 "あ"
  scope: place
  entry: "ルビ" = "a" 0..3 "あ"
inline: code 4..7 "\u{FFFC}" <- 8..11 "`x`"
  content: "x"
inline: footnote-ref 7..7 "" <- 11..11 ""
  label: "n"
  target: #7
inline: line-break 7..8 "\n" <- 11..12 "\n"
"##
    );
}

#[test]
fn metadata_link_definitions_and_notes_are_written_with_every_field() {
    let string = |text: &str| MetaValue::String(text.to_owned());
    let metadata = Metadata {
        entries: vec![
            ("題".to_owned(), string("1")),
            ("n".to_owned(), MetaValue::Integer(1)),
            ("f".to_owned(), MetaValue::Float(1.0)),
            ("空".to_owned(), MetaValue::Null),
            (
                "列".to_owned(),
                MetaValue::Sequence(vec![
                    MetaValue::Bool(true),
                    MetaValue::Mapping(vec![("k".to_owned(), string("v"))]),
                    MetaValue::Sequence(Vec::new()),
                    MetaValue::Mapping(Vec::new()),
                ]),
            ),
        ],
        source: source(0, 1),
    };
    let definitions = [LinkDefinition {
        label: "l".to_owned(),
        destination: "d".to_owned(),
        title: Some("t".to_owned()),
        source: source(1, 2),
    }];
    let notes = [
        SyntaxNote {
            kind: SyntaxNoteKind::Strong,
            source: source(0, 1),
        },
        SyntaxNote {
            kind: SyntaxNoteKind::UnknownAlert {
                name: "MEMO".to_owned(),
            },
            source: source(1, 2),
        },
    ];
    let written = dumped("ab", |dump| {
        dump.metadata(Some(&metadata));
        dump.link_definitions(&definitions);
        dump.notes(&notes);
    });
    assert_eq!(
        written,
        r##"metadata: 0..1 "a"
  "題": string "1"
  "n": integer 1
  "f": float 1.0
  "空": null
  "列": sequence
    - bool true
    - mapping
      "k": string "v"
    - sequence (empty)
    - mapping (empty)
link-definitions:
  "l" 1..2 "b"
    destination: "d"
    title: "t"
notes:
  strong 0..1 "a"
  unknown-alert 1..2 "b"
    name: "MEMO"
"##
    );
}

#[test]
fn a_long_slice_shows_only_its_head_and_tail() {
    let text = format!("始{}終", "あ".repeat(100));
    let blocks = [block(
        BlockKind::Paragraph,
        source(0, text.len()),
        None,
        &[],
    )];
    let head = "あ".repeat(29);
    assert_eq!(
        dumped(&text, |dump| dump.blocks(&[BlockId(0)], &blocks)),
        format!("blocks:\n  #0 paragraph 0..306 \"始{head}\" … \"{head}終\"\n")
    );
}
