//! 複数のファイルを1つの文書にまとめた結果の確認：ブロックの順、節、場面、メタデータ、脚注の結びつき。

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::{
    BlockId, BlockKind, BlockRef, Document, FileId, InlineKind, MetaValue, ParsedFile,
};

fn read(profile: BodyProfile, files: &[(&str, &str)]) -> Vec<ParsedFile> {
    files
        .iter()
        .map(|(path, text)| {
            let input = FileInput {
                path,
                bytes: text.as_bytes(),
            };
            read_file(input, &ReadOptions { profile })
        })
        .collect()
}

fn document(profile: BodyProfile, files: &[(&str, &str)]) -> Document {
    Document::assemble(read(profile, files))
}

fn technical(files: &[(&str, &str)]) -> Document {
    document(BodyProfile::Technical, files)
}

fn novel(files: &[(&str, &str)]) -> Document {
    document(BodyProfile::Novel, files)
}

fn at(file: u32, block: u32) -> BlockRef {
    BlockRef {
        file: FileId(file),
        block: BlockId(block),
    }
}

fn text(document: &Document, at: BlockRef) -> &str {
    document.block(at).text.as_ref().map_or("", |t| t.as_str())
}

/// すべてのブロックを、`種類 文字 | 節の見出し | 場面` の行にする。
fn outline(document: &Document) -> Vec<String> {
    document
        .blocks()
        .map(|at| {
            let context = document.context(at);
            let headings: Vec<_> = context
                .headings
                .iter()
                .map(|&heading| text(document, heading))
                .collect();
            format!(
                "{} {} | {} | {}",
                document.block(at).kind.name(),
                text(document, at),
                headings.join(">"),
                context.scene
            )
        })
        .collect()
}

#[test]
fn keeps_the_received_files_and_their_order() {
    let files = read(
        BodyProfile::Technical,
        &[
            ("本文/020.md", "後\n\n> 引用\n"),
            ("本文/010.md", "前\n"),
            ("本文/020.md", "同じパス\n"),
        ],
    );
    let document = Document::assemble(files.clone());
    assert_eq!(document.files(), files);
    let refs: Vec<_> = document.blocks().collect();
    assert_eq!(refs, [at(0, 0), at(0, 1), at(0, 2), at(1, 0), at(2, 0)]);
    let found: Vec<_> = refs
        .iter()
        .map(|&at| (document.file(at.file).path(), text(&document, at)))
        .collect();
    assert_eq!(
        found,
        [
            ("本文/020.md", "後"),
            ("本文/020.md", ""),
            ("本文/020.md", "引用"),
            ("本文/010.md", "前"),
            ("本文/020.md", "同じパス"),
        ]
    );
}

#[test]
fn assembles_a_document_without_files_or_blocks() {
    let empty = Document::assemble(Vec::new());
    assert!(empty.files().is_empty());
    assert_eq!(empty.blocks().count(), 0);

    let blank = technical(&[("a.md", ""), ("b.md", "\n\n")]);
    assert_eq!(blank.files().len(), 2);
    assert_eq!(blank.blocks().count(), 0);
}

#[test]
fn continues_sections_over_files_without_blocks() {
    let mut files = read(
        BodyProfile::Technical,
        &[
            ("a.md", "# 章\n"),
            ("b.md", ""),
            ("c.md", "---\ntitle: 題\n---\n"),
        ],
    );
    let broken = FileInput {
        path: "d.md",
        bytes: b"# \xFF\n",
    };
    files.push(read_file(broken, &ReadOptions::default()));
    files.extend(read(BodyProfile::Technical, &[("e.md", "本文\n")]));
    let document = Document::assemble(files);
    let last = document.blocks().last().unwrap();
    assert_eq!(last, at(4, 0));
    assert_eq!(document.context(last).headings, [at(0, 0)]);
    assert!(document.file(FileId(3)).utf8_failure().is_some());
}

#[test]
fn makes_sections_from_headings_and_continues_them_over_files() {
    let document = technical(&[
        ("a.md", "前書き\n\n# 一\n\n甲\n\n## 一の一\n\n乙\n"),
        ("b.md", "丙\n\n## 一の二\n\n丁\n\n# 二\n\n戊\n"),
    ]);
    assert_eq!(
        outline(&document),
        [
            "paragraph 前書き |  | 0",
            "heading 一 |  | 0",
            "paragraph 甲 | 一 | 0",
            "heading 一の一 | 一 | 0",
            "paragraph 乙 | 一>一の一 | 0",
            "paragraph 丙 | 一>一の一 | 0",
            "heading 一の二 | 一 | 0",
            "paragraph 丁 | 一>一の二 | 0",
            "heading 二 |  | 0",
            "paragraph 戊 | 二 | 0",
        ]
    );
    assert_eq!(
        document.context(at(1, 0)).headings,
        [at(0, 1), at(0, 3)],
        "the headings point back into the earlier file"
    );
}

#[test]
fn closes_only_the_sections_of_the_same_or_a_deeper_level() {
    let document = technical(&[(
        "a.md",
        "### 深い\n\n甲\n\n# 一\n\n#### 飛ばし\n\n乙\n\n### 戻り\n\n丙\n\n## 上\n\n丁\n",
    )]);
    assert_eq!(
        outline(&document),
        [
            "heading 深い |  | 0",
            "paragraph 甲 | 深い | 0",
            "heading 一 |  | 0",
            "heading 飛ばし | 一 | 0",
            "paragraph 乙 | 一>飛ばし | 0",
            "heading 戻り | 一 | 0",
            "paragraph 丙 | 一>戻り | 0",
            "heading 上 | 一 | 0",
            "paragraph 丁 | 一>上 | 0",
        ]
    );
}

#[test]
fn gives_nested_blocks_the_context_of_their_top_level_block() {
    let document = novel(&[(
        "a.md",
        "# 章\n\n甲\n\n乙\n\n> ## 中の見出し\n>\n> 丙\n>\n> ---\n>\n> - 丁\n\n- # 項の見出し\n\n戊\n",
    )]);
    assert_eq!(
        outline(&document),
        [
            "heading 章 |  | 0",
            "paragraph 甲 | 章 | 0",
            "scene-break  | 章 | 1",
            "paragraph 乙 | 章 | 1",
            "block-quote  | 章 | 1",
            "heading 中の見出し | 章 | 1",
            "paragraph 丙 | 章 | 1",
            "thematic-break  | 章 | 1",
            "list  | 章 | 1",
            "list-item  | 章 | 1",
            "paragraph 丁 | 章 | 1",
            "list  | 章 | 1",
            "list-item  | 章 | 1",
            "heading 項の見出し | 章 | 1",
            "paragraph 戊 | 章 | 1",
        ]
    );
}

#[test]
fn counts_scenes_over_files_and_restarts_at_every_heading() {
    let document = novel(&[
        ("a.md", "甲\n\n乙\n\n---\n\n丙\n"),
        ("b.md", "丁\n\n戊\n\n# 章\n\n己\n\n庚\n\n## 節\n\n辛\n"),
        ("c.md", "壬\n\n癸\n"),
    ]);
    assert_eq!(
        outline(&document),
        [
            "paragraph 甲 |  | 0",
            "scene-break  |  | 1",
            "paragraph 乙 |  | 1",
            "scene-break  |  | 2",
            "paragraph 丙 |  | 2",
            "paragraph 丁 |  | 2",
            "scene-break  |  | 3",
            "paragraph 戊 |  | 3",
            "heading 章 |  | 0",
            "paragraph 己 | 章 | 0",
            "scene-break  | 章 | 1",
            "paragraph 庚 | 章 | 1",
            "heading 節 | 章 | 0",
            "paragraph 辛 | 章>節 | 0",
            "paragraph 壬 | 章>節 | 0",
            "scene-break  | 章>節 | 1",
            "paragraph 癸 | 章>節 | 1",
        ]
    );
}

#[test]
fn does_not_count_thematic_breaks_as_scenes() {
    let document = technical(&[("a.md", "甲\n\n---\n\n乙\n")]);
    assert_eq!(
        outline(&document),
        [
            "paragraph 甲 |  | 0",
            "thematic-break  |  | 0",
            "paragraph 乙 |  | 0",
        ]
    );
}

#[test]
fn returns_the_metadata_of_each_file_without_merging() {
    let document = technical(&[
        ("a.md", "---\ntitle: 上\nauthor: 甲\n---\n\n一\n"),
        ("b.md", "---\ntitle: 下\n---\n\n二\n"),
        ("c.md", "三\n"),
    ]);
    let string = |key: &str, value: &str| (key.to_owned(), MetaValue::String(value.to_owned()));
    let mut found = Vec::new();
    for at in document.blocks() {
        if document.block(at).kind == BlockKind::Paragraph {
            let metadata = document.file(at.file).metadata();
            found.push((
                text(&document, at),
                metadata.map(|metadata| metadata.entries.clone()),
            ));
        }
    }
    assert_eq!(
        found,
        [
            (
                "一",
                Some(vec![string("title", "上"), string("author", "甲")])
            ),
            ("二", Some(vec![string("title", "下")])),
            ("三", None),
        ]
    );
}

#[test]
fn binds_footnotes_of_the_same_name_inside_each_file() {
    let document = technical(&[
        ("a.md", "甲[^注]\n\n[^注]: 甲の注\n"),
        ("b.md", "前\n\n乙[^注]\n\n[^注]: 乙の注\n"),
        ("c.md", "丙[^注]\n"),
    ]);
    let mut found = Vec::new();
    for at in document.blocks() {
        let Some(logical) = &document.block(at).text else {
            continue;
        };
        for inline in logical.inlines() {
            let InlineKind::FootnoteRef { target, .. } = &inline.kind else {
                continue;
            };
            let note = target.map(|block| {
                let footnote = document.block(BlockRef { block, ..at });
                assert!(matches!(footnote.kind, BlockKind::Footnote { .. }));
                let block = footnote.children[0];
                text(&document, BlockRef { block, ..at })
            });
            found.push((logical.as_str(), note));
        }
    }
    assert_eq!(
        found,
        [("甲", Some("甲の注")), ("乙", Some("乙の注")), ("丙", None)]
    );
}

#[test]
fn assembles_the_same_document_from_the_same_files() {
    let files = [("a.md", "# 章\n\n甲\n\n乙\n"), ("b.md", "丙\n")];
    assert_eq!(novel(&files), novel(&files));
}

#[test]
fn assembles_many_and_deeply_nested_blocks() {
    let many = "# 章\n\n## 節\n\n甲\n\n乙\n\n".repeat(50_000);
    let deep = format!("{}丙\n", "> ".repeat(20_000));
    let files = read(BodyProfile::Novel, &[("a.md", &many), ("b.md", &deep)]);
    let document = Document::assemble(files);
    let last = document.blocks().last().unwrap();
    assert_eq!(document.context(last).headings.len(), 2);
    assert_eq!(document.context(last).scene, 1);
}
