//! 複数のファイルを1つの文書にまとめた結果の確認：ブロックの順、節、場面、メタデータ、脚注の結びつき、固定ID、参照、語の宣言、段落の同一性の情報、ソースの位置との行き来。

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::{
    BlockId, BlockKind, BlockRef, CODE_PLACEHOLDER, Document, FileId, IdOwner, InlineKind,
    MetaValue, ParsedFile, ReferenceState, SourceSpan, TextHit, TextSpan, suggest_unused_id,
};
use kotomaki_core::report::{LineIndex, TextRange};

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

/// ID を書いた箇所を、`ファイル:ブロック 持つもの ソースの文字` の行にする。
fn sites(document: &Document, id: &str) -> Vec<String> {
    document
        .ids()
        .get(id)
        .iter()
        .map(|site| {
            let source = document.file(site.at.file).source_text();
            let written = &source[site.source.start..site.source.end];
            let (file, block) = (site.at.file.0, site.at.block.0);
            format!("{file}:{block} {:?} {written}", site.owner)
        })
        .collect()
}

fn reference_states(document: &Document) -> Vec<(&str, ReferenceState)> {
    document
        .references()
        .iter()
        .map(|reference| (reference.id.as_str(), reference.state))
        .collect()
}

/// 文字を持つブロックを、`順番 文字 | 前の固定ID | 後の固定ID` の行にする。
fn identities(document: &Document) -> Vec<String> {
    document
        .blocks()
        .filter_map(|at| {
            let hints = document.identity_hints(at)?;
            Some(format!(
                "{} {} | {} | {}",
                hints.ordinal,
                text(document, at),
                hints.previous_id.as_deref().unwrap_or("なし"),
                hints.next_id.as_deref().unwrap_or("なし"),
            ))
        })
        .collect()
}

#[test]
fn finds_every_owner_of_a_fixed_id() {
    let document = technical(&[(
        "a.md",
        "# 題[語]{#mid}と{#head}\n\n段落{#here}\n\n![](a.png){#fig}\n図の題{#cap}\n\n\
         > - 項{#deep}\n\n| 表{#cell} |\n|---|\n\n注[^n]\n\n[^n]: 脚注{#note}\n",
    )]);
    let found: Vec<_> = document.ids().iter().map(|(id, _)| id).collect();
    assert_eq!(
        found,
        ["cap", "cell", "deep", "fig", "head", "here", "mid", "note"]
    );
    assert_eq!(sites(&document, "head"), ["0:0 Heading head"]);
    assert_eq!(sites(&document, "mid"), ["0:0 Anchor {#mid}"]);
    assert_eq!(sites(&document, "here"), ["0:1 Anchor {#here}"]);
    assert_eq!(sites(&document, "fig"), ["0:2 Figure fig"]);
    assert_eq!(sites(&document, "cap"), ["0:3 Anchor {#cap}"]);
    for id in ["deep", "cell", "note"] {
        let [site] = document.ids().get(id) else {
            panic!("{id}");
        };
        assert_eq!(site.owner, IdOwner::Anchor);
        assert!(document.block(site.at).parent.is_some());
    }
}

#[test]
fn compares_ids_exactly_as_written() {
    let document = technical(&[(
        "a.md",
        "# 甲 {#Intro}\n\n# 乙 {#intro}\n\n\u{304C}{#\u{304C}}\n\n\u{304B}\u{3099}{#\u{304B}\u{3099}}\n\n\
         [](#Intro)[](#intro)[](#INTRO)[](#\u{304B}\u{3099})\n",
    )]);
    assert_eq!(sites(&document, "Intro"), ["0:0 Heading Intro"]);
    assert_eq!(sites(&document, "intro"), ["0:1 Heading intro"]);
    assert_eq!(document.ids().get("\u{304C}").len(), 1);
    assert_eq!(document.ids().get("\u{304B}\u{3099}").len(), 1);
    assert!(document.ids().get("INTRO").is_empty());
    assert!(document.ids().get("").is_empty());
    assert_eq!(
        reference_states(&document),
        [
            ("Intro", ReferenceState::Resolved),
            ("intro", ReferenceState::Resolved),
            ("INTRO", ReferenceState::Missing),
            ("\u{304B}\u{3099}", ReferenceState::Resolved),
        ]
    );
}

#[test]
fn returns_every_site_of_a_duplicated_id_in_document_order() {
    let document = technical(&[
        (
            "b.md",
            "# 前{#a}と[[内]{#a .in}外]{#a .out}と{#a}\n\n![](a.png){#a}\n題{#a .cap}\n",
        ),
        ("a.md", "> 引用{#a .quote}\n\n## 後 {#a}\n"),
    ]);
    assert_eq!(
        sites(&document, "a"),
        [
            "0:0 Anchor {#a}",
            "0:0 Anchor {#a .in}",
            "0:0 Anchor {#a .out}",
            "0:0 Heading a",
            "0:1 Figure a",
            "0:2 Anchor {#a .cap}",
            "1:1 Anchor {#a .quote}",
            "1:2 Heading a",
        ]
    );
}

#[test]
fn resolves_references_over_files() {
    let document = technical(&[
        (
            "a.md",
            "[次へ](#later)と[](#none)と[](#twice)\n\n二{#twice}\n",
        ),
        (
            "b.md",
            "# 後 {#later}\n\n> [](#later)\n\n二{#twice}と[他](a.md#later)と[外](https://example.com/#later)\n",
        ),
    ]);
    assert_eq!(
        reference_states(&document),
        [
            ("later", ReferenceState::Resolved),
            ("none", ReferenceState::Missing),
            ("twice", ReferenceState::Ambiguous),
            ("later", ReferenceState::Resolved),
        ]
    );
    let written: Vec<_> = document
        .references()
        .iter()
        .map(|reference| {
            let inline = &document
                .block(reference.at)
                .text
                .as_ref()
                .unwrap()
                .inlines()[reference.inline];
            assert!(
                matches!(&inline.kind, InlineKind::Reference { id, .. } if *id == reference.id)
            );
            let source = document.file(reference.at.file).source_text();
            (
                reference.at,
                &source[inline.source.start..inline.source.end],
            )
        })
        .collect();
    assert_eq!(
        written,
        [
            (at(0, 0), "[次へ](#later)"),
            (at(0, 0), "[](#none)"),
            (at(0, 0), "[](#twice)"),
            (at(1, 2), "[](#later)"),
        ]
    );
}

#[test]
fn suggests_the_first_unused_number() {
    let used = |ids: &'static [&str]| move |id: &str| ids.contains(&id);
    assert_eq!(suggest_unused_id("a", &used(&["a"])), "a-2");
    assert_eq!(suggest_unused_id("a", &used(&["a", "a-2"])), "a-3");
    assert_eq!(suggest_unused_id("a", &used(&["a", "a-3"])), "a-2");
    assert_eq!(suggest_unused_id("a", &used(&["a", "A-2"])), "a-2");
    assert_eq!(suggest_unused_id("a-2", &used(&["a", "a-2"])), "a-2-2");
    assert_eq!(
        suggest_unused_id("図", &used(&["図", "図-2", "図-3"])),
        "図-4"
    );
}

#[test]
fn lists_unused_ids_that_never_collide() {
    let document = technical(&[(
        "a.md",
        "{#a}\n\n{#a}\n\n{#a}\n\n{#a-3}\n\n{#a-3}\n\n{#a-3-2}\n",
    )]);
    let ids = document.ids();
    let unused = |id| ids.unused_ids(id).take(3).collect::<Vec<_>>();
    assert_eq!(unused("a"), ["a-2", "a-4", "a-5"]);
    assert_eq!(unused("a-3"), ["a-3-3", "a-3-4", "a-3-5"]);
    let used = |id: &str| !ids.get(id).is_empty();
    assert_eq!(suggest_unused_id("a", &used), "a-2");
    assert_eq!(suggest_unused_id("a-3", &used), "a-3-3");
}

#[test]
fn lists_word_declarations_over_files() {
    let document = technical(&[
        (
            "a.md",
            "# [岡本]{@ 読み=おかもと 分類=人物}\n\n[甲]{読み=こう}と[[内]{@ 読み=うち}と*外*]{@ 読み=そと}\n",
        ),
        (
            "b.md",
            "> [岡本]{@ 読み=おかほん}\n\n[折り\n返し]{@ 分類=x}\n",
        ),
    ]);
    let found: Vec<_> = document
        .word_declarations()
        .iter()
        .map(|declaration| {
            let logical = document.block(declaration.at).text.as_ref().unwrap();
            let inline = &logical.inlines()[declaration.inline];
            let InlineKind::Attributes { entries, .. } = &inline.kind else {
                panic!("{inline:?}");
            };
            let entries: Vec<_> = entries
                .iter()
                .map(|entry| format!("{}={}", entry.name, entry.value))
                .collect();
            let source = document.file(declaration.at.file).source_text();
            (
                document.declared_word(declaration),
                entries.join(" "),
                declaration.at,
                &source[inline.source.start..inline.source.end],
            )
        })
        .collect();
    let expected = [
        (
            "岡本",
            "読み=おかもと 分類=人物",
            at(0, 0),
            "[岡本]{@ 読み=おかもと 分類=人物}",
        ),
        (
            "内と外",
            "読み=そと",
            at(0, 1),
            "[[内]{@ 読み=うち}と*外*]{@ 読み=そと}",
        ),
        ("内", "読み=うち", at(0, 1), "[内]{@ 読み=うち}"),
        ("岡本", "読み=おかほん", at(1, 1), "[岡本]{@ 読み=おかほん}"),
        ("折り返し", "分類=x", at(1, 2), "[折り\n返し]{@ 分類=x}"),
    ];
    assert_eq!(
        found,
        expected.map(|(word, entries, at, source)| (word, entries.to_owned(), at, source))
    );
}

#[test]
fn keeps_word_declarations_without_ordinary_characters() {
    let document = technical(&[(
        "a.md",
        "[]{@ 読み=x}と[`code`]{@ 読み=y}と[a`b`]{@ 読み=z}と[語]{@}\n",
    )]);
    let words: Vec<_> = document
        .word_declarations()
        .iter()
        .map(|declaration| document.declared_word(declaration))
        .collect();
    let code = CODE_PLACEHOLDER.to_string();
    assert_eq!(words, ["", &code, &format!("a{code}")]);
}

#[test]
fn returns_the_order_and_the_nearest_ids_of_blocks_with_text() {
    let document = technical(&[
        (
            "a.md",
            "---\ntitle: 題\n---\n\n頭\n\n# 章 {#ch}\n\n甲\n\n---\n\n> 乙{#b1}と{#b2}\n>\n> 丙\n",
        ),
        (
            "b.md",
            "丁\n\n```\nコード\n```\n\n![](a.png){#fig}\n図の題\n\n# 終章 {#end}\n\n尾\n",
        ),
    ]);
    assert_eq!(
        identities(&document),
        [
            "0 頭 | なし | ch",
            "1 章 | なし | b1",
            "2 甲 | ch | b1",
            "3 乙と | ch | fig",
            "4 丙 | b2 | fig",
            "5 丁 | b2 | fig",
            "6 図の題 | fig | end",
            "7 終章 | fig | なし",
            "8 尾 | end | なし",
        ]
    );
    for at in document.blocks() {
        assert_eq!(
            document.identity_hints(at).is_some(),
            document.block(at).text.is_some()
        );
    }
}

#[test]
fn returns_no_ids_around_blocks_of_a_document_without_ids() {
    let document = technical(&[("a.md", "甲\n"), ("b.md", ""), ("c.md", "- 乙\n")]);
    assert_eq!(
        identities(&document),
        ["0 甲 | なし | なし", "1 乙 | なし | なし"]
    );
    assert_eq!(document.ids().iter().count(), 0);
    assert!(document.references().is_empty());
    assert!(document.word_declarations().is_empty());
}

#[test]
fn handles_many_duplicated_ids_and_references() {
    let count = 50_000;
    let same = "甲{#a}[](#a)[乙]{@ 読み=x}\n\n".repeat(count);
    let numbered: String = (2..count).map(|n| format!("{{#a-{n}}}\n\n")).collect();
    let document = technical(&[("a.md", &same), ("b.md", &numbered)]);
    assert_eq!(document.ids().get("a").len(), count);
    assert_eq!(document.references().len(), count);
    assert_eq!(document.word_declarations().len(), count);
    let suggested = document.ids().unused_ids("a").take(count - 1);
    assert_eq!(suggested.last().unwrap(), format!("a-{}", 2 * count - 2));
    let last = document.blocks().last().unwrap();
    let hints = document.identity_hints(last).unwrap();
    assert_eq!(hints.ordinal, 2 * count - 3);
    assert_eq!(hints.previous_id, Some(format!("a-{}", count - 2)));
}

#[test]
fn handles_deeply_nested_word_declarations() {
    let depth = 20_000;
    let word = "x".repeat(12 * depth);
    let source = format!("{}{word}{}\n", "[".repeat(depth), "]{@ a=b}".repeat(depth));
    let document = technical(&[("a.md", &source)]);
    let logical = document.block(at(0, 0)).text.as_ref().unwrap().as_str();
    assert_eq!(logical, word);
    let declarations = document.word_declarations();
    assert_eq!(declarations.len(), depth);
    for declaration in declarations {
        assert!(std::ptr::eq(document.declared_word(declaration), logical));
    }
}

/// 行・列・バイト位置を持つ範囲を、`行:列(位置)-行:列(位置) ソースの文字` の形にする。
fn written_range(source: &str, range: TextRange) -> String {
    let (start, end) = (range.start, range.end);
    format!(
        "{}:{}({})-{}:{}({}) {}",
        start.line,
        start.column,
        start.offset,
        end.line,
        end.column,
        end.offset,
        source[start.offset..end.offset].escape_debug()
    )
}

/// 論理テキストの範囲に対応するソースの範囲を、[`written_range`] の列にする。
fn located(document: &Document, at: BlockRef, start: usize, end: usize) -> Vec<String> {
    document
        .locate(at, TextSpan { start, end })
        .into_iter()
        .map(|location| {
            assert_eq!(location.file, at.file);
            written_range(document.file(at.file).source_text(), location.range)
        })
        .collect()
}

/// ソースの位置から求めたブロックの番号と、論理テキストの位置。
fn hit(document: &Document, file: u32, offset: usize) -> Option<(u32, Option<TextHit>)> {
    let hit = document.locate_source(FileId(file), offset)?;
    assert_eq!(hit.at.file, FileId(file));
    Some((hit.at.block.0, hit.text))
}

fn inside(block: u32, offset: usize) -> Option<(u32, Option<TextHit>)> {
    Some((block, Some(TextHit::Inside { offset })))
}

fn outside(block: u32, next: usize) -> Option<(u32, Option<TextHit>)> {
    Some((block, Some(TextHit::Outside { next })))
}

fn textless(block: u32) -> Option<(u32, Option<TextHit>)> {
    Some((block, None))
}

/// すべての位置を、続く同じ種類の結果をまとめずに確かめる。
fn assert_hits(document: &Document, file: u32, expected: &[Option<(u32, Option<TextHit>)>]) {
    let source = document.file(FileId(file)).source_text();
    assert_eq!(expected.len(), source.len() + 1, "{source:?}");
    for (offset, &expected) in expected.iter().enumerate() {
        assert_eq!(
            hit(document, file, offset),
            expected,
            "{source:?} at {offset}"
        );
    }
}

#[test]
fn locates_a_range_over_joined_lines_and_markup() {
    let document = technical(&[
        ("a.md", "前\n"),
        ("b.md", "# 題\n\n> 甲**乙**の\n> abc\n> def&amp;`x`\n"),
    ]);
    let block = at(1, 2);
    assert_eq!(text(&document, block), "甲乙のabc def&\u{FFFC}");
    assert_eq!(
        located(&document, block, 0, 20),
        [
            "3:3(9)-3:4(12) 甲",
            "3:6(14)-3:7(17) 乙",
            "3:9(19)-3:10(22) の",
            "4:3(25)-5:1(29) abc\\n",
            "5:3(31)-5:14(42) def&amp;`x`",
        ]
    );
    assert_eq!(located(&document, block, 12, 13), ["4:6(28)-5:1(29) \\n"]);
    assert_eq!(
        located(&document, block, 16, 17),
        ["5:6(34)-5:11(39) &amp;"]
    );
    assert_eq!(located(&document, block, 17, 20), ["5:11(39)-5:14(42) `x`"]);
    assert_eq!(located(&document, at(0, 0), 0, 3), ["1:1(0)-1:2(3) 前"]);
}

#[test]
fn locates_empty_cut_and_oversized_ranges_without_stopping() {
    let document = technical(&[("a.md", "> 甲**乙**\n\n{#a}\n")]);
    let block = at(0, 1);
    assert_eq!(located(&document, block, 0, 0), ["1:3(2)-1:3(2) "]);
    assert_eq!(located(&document, block, 3, 3), ["1:6(7)-1:6(7) "]);
    assert_eq!(located(&document, block, 6, 6), ["1:7(10)-1:7(10) "]);
    assert_eq!(located(&document, block, 4, 5), ["1:6(7)-1:7(10) 乙"]);
    assert_eq!(
        located(&document, block, 2, usize::MAX),
        ["1:3(2)-1:4(5) 甲", "1:6(7)-1:7(10) 乙"]
    );
    assert_eq!(located(&document, block, 9, 1), ["1:7(10)-1:7(10) "]);
    let empty = at(0, 2);
    assert_eq!(text(&document, empty), "");
    assert_eq!(located(&document, empty, 0, 5), ["3:1(14)-3:1(14) "]);
}

#[test]
fn locates_nothing_in_blocks_without_text() {
    let document = technical(&[("a.md", "> 甲\n\n```\nコード\n```\n")]);
    for block in [0, 2] {
        assert_eq!(document.block(at(0, block)).text, None);
        assert!(located(&document, at(0, block), 0, 3).is_empty());
    }
}

#[test]
fn counts_the_bom_and_crlf_only_in_source_positions() {
    let lf = "# 題\n\n𠮷野\nの **a**\nb\n";
    let crlf = format!("\u{FEFF}{}", lf.replace('\n', "\r\n"));
    let document = technical(&[("lf.md", lf), ("crlf.md", &crlf)]);
    let texts = [0, 1].map(|file| [0, 1].map(|block| text(&document, at(file, block))));
    assert_eq!(texts, [["題", "𠮷野の a b"]; 2]);
    assert_eq!(located(&document, at(0, 0), 0, 3), ["1:3(2)-1:4(5) 題"]);
    assert_eq!(located(&document, at(1, 0), 0, 3), ["1:3(5)-1:4(8) 題"]);
    assert_eq!(
        located(&document, at(0, 1), 4, 14),
        [
            "3:2(11)-3:3(14) 野",
            "4:1(15)-4:3(19) の ",
            "4:5(21)-4:6(22) a",
            "4:8(24)-5:2(26) \\nb",
        ]
    );
    assert_eq!(
        located(&document, at(1, 1), 4, 14),
        [
            "3:2(16)-3:3(19) 野",
            "4:1(21)-4:3(25) の ",
            "4:5(27)-4:6(28) a",
            "4:8(30)-5:2(33) \\r\\nb",
        ]
    );

    assert_eq!(hit(&document, 1, 0), None);
    assert_eq!(hit(&document, 1, 2), None);
    assert_eq!(hit(&document, 1, 3), outside(0, 0));
    assert_eq!(hit(&document, 1, 8), outside(0, 3));
    assert_eq!(hit(&document, 1, 9), None);
    assert_eq!(hit(&document, 1, 10), None);
    assert_eq!(hit(&document, 1, 12), inside(1, 0));
    assert_eq!(hit(&document, 1, 20), outside(1, 7));
    assert_eq!(hit(&document, 1, 30), inside(1, 12));
    assert_eq!(hit(&document, 1, 31), inside(1, 12));
    assert_eq!(hit(&document, 1, 33), outside(1, 14));
    assert_eq!(hit(&document, 1, 34), None);
}

#[test]
fn attaches_lines_and_columns_to_blocks_and_inlines() {
    let source = "\u{FEFF}前\r\n\r\n> [𠮷](#a)と\r\n> 後\r\n";
    let document = technical(&[("a.md", source)]);
    let range = |span| written_range(source, document.source_range(FileId(0), span));
    assert_eq!(
        range(document.block(at(0, 1)).source),
        "3:1(10)-4:4(32) > [𠮷](#a)と\\r\\n> 後"
    );
    let inlines = document.block(at(0, 2)).text.as_ref().unwrap().inlines();
    assert_eq!(range(inlines[0].source), "3:3(12)-3:10(22) [𠮷](#a)");
    let whole = SourceSpan {
        start: 0,
        end: usize::MAX,
    };
    let expected = LineIndex::new(source).range(0..source.len());
    assert_eq!(document.source_range(FileId(0), whole), expected);
}

#[test]
fn finds_the_text_position_inside_markup() {
    let document = technical(&[("a.md", "# 題 {#a}\n\nx\\*&lt;[y]{読み=わい}**z**\nw\n")]);
    assert_eq!(text(&document, at(0, 0)), "題");
    assert_eq!(text(&document, at(0, 1)), "x*<yz w");
    let mut expected = vec![outside(0, 0); 2];
    expected.extend([inside(0, 0), inside(0, 1), inside(0, 2)]);
    expected.extend([outside(0, 3); 6]);
    expected.push(None);
    expected.push(inside(1, 0));
    expected.extend([inside(1, 1); 2]);
    expected.extend([inside(1, 2); 4]);
    expected.extend([outside(1, 3), inside(1, 3)]);
    expected.extend([outside(1, 4); 18]);
    expected.push(inside(1, 4));
    expected.extend([outside(1, 5); 2]);
    expected.extend([inside(1, 5), inside(1, 6), outside(1, 7), None]);
    assert_hits(&document, 0, &expected);
}

#[test]
fn finds_the_innermost_block_of_a_source_position() {
    let document = technical(&[("a.md", "> - a\n>\n>   b\n> - c\n\nd\n")]);
    let kinds: Vec<_> = document
        .blocks()
        .map(|at| document.block(at).kind.name())
        .collect();
    assert_eq!(
        kinds,
        [
            "block-quote",
            "list",
            "list-item",
            "paragraph",
            "paragraph",
            "list-item",
            "paragraph",
            "paragraph",
        ]
    );
    let expected = [
        textless(0),
        textless(0),
        textless(2),
        textless(2),
        inside(3, 0),
        outside(3, 1),
        textless(2),
        textless(2),
        textless(2),
        textless(2),
        textless(2),
        textless(2),
        inside(4, 0),
        outside(4, 1),
        textless(1),
        textless(1),
        textless(5),
        textless(5),
        inside(6, 0),
        outside(6, 1),
        None,
        inside(7, 0),
        outside(7, 1),
        None,
    ];
    assert_hits(&document, 0, &expected);
}

#[test]
fn finds_blocks_without_text() {
    let document = technical(&[(
        "a.md",
        "---\nk: 1\n---\n\n```\nc\n```\n---\n\n![z](a.png)\nt\n",
    )]);
    let mut expected = vec![textless(0); 13];
    expected.push(None);
    expected.extend([textless(1); 10]);
    expected.extend([textless(2); 4]);
    expected.push(None);
    expected.extend([textless(3); 12]);
    expected.extend([inside(4, 0), outside(4, 1), None]);
    assert_hits(&document, 0, &expected);
}

#[test]
fn finds_table_cells_and_the_bars_between_them() {
    let document = technical(&[("a.md", "|a||\n|-|-|\n")]);
    let row = document.block(at(0, 1));
    let cells: Vec<_> = row.children.iter().map(|id| id.0).collect();
    assert_eq!(cells, [2, 3]);
    let mut expected = vec![textless(1), inside(2, 0), outside(2, 1)];
    expected.extend([outside(3, 0), textless(1)]);
    expected.extend([textless(0); 6]);
    expected.push(None);
    assert_hits(&document, 0, &expected);
}

#[test]
fn prefers_the_next_block_where_a_scene_break_ends() {
    let document = novel(&[("a.md", "a\n\nb\nc\n\n\nd\n")]);
    let expected = [
        inside(0, 0),
        outside(0, 1),
        textless(1),
        inside(2, 0),
        outside(2, 1),
        inside(3, 0),
        outside(3, 1),
        textless(4),
        textless(4),
        inside(5, 0),
        outside(5, 1),
        None,
    ];
    assert_hits(&document, 0, &expected);
}

#[test]
fn finds_the_end_of_a_file_without_a_last_line_break() {
    let document = technical(&[("a.md", "甲\n\n> 乙**丙**")]);
    let end = document.file(FileId(0)).source_text().len();
    assert_eq!(hit(&document, 0, end), outside(2, 6));
    assert_eq!(hit(&document, 0, 8), inside(2, 1));
    assert_eq!(hit(&document, 0, end + 1), None);
    assert_eq!(hit(&document, 0, usize::MAX), None);
}

#[test]
fn finds_no_block_in_files_without_blocks() {
    let mut files = read(
        BodyProfile::Technical,
        &[("a.md", ""), ("b.md", "\u{FEFF}\n\n")],
    );
    let broken = FileInput {
        path: "c.md",
        bytes: b"# \xFF\n",
    };
    files.push(read_file(broken, &ReadOptions::default()));
    files.extend(read(BodyProfile::Technical, &[("d.md", "d\n")]));
    let document = Document::assemble(files);
    for file in 0..3 {
        for offset in 0..8 {
            assert_eq!(hit(&document, file, offset), None);
        }
    }
    assert_eq!(hit(&document, 3, 0), inside(0, 0));
}

#[test]
fn returns_to_the_same_character_from_every_source_position() {
    let source =
        "# 題*名*\r\n\r\n- 甲[乙](u)\r\n  a\r\n  b\\*\r\n\r\n| `c` | &amp;丁 |\r\n|---|---|\r\n";
    let document = technical(&[("a.md", source)]);
    let mut characters = 0;
    for block in document.blocks() {
        for (start, character) in text(&document, block).char_indices() {
            let end = start + character.len_utf8();
            let locations = document.locate(block, TextSpan { start, end });
            assert_eq!(locations.len(), 1);
            let found = document.locate_source(block.file, locations[0].range.start.offset);
            let found = found.map(|hit| (hit.at, hit.text));
            assert_eq!(
                found,
                Some((block, Some(TextHit::Inside { offset: start })))
            );
            characters += 1;
        }
    }
    assert_eq!(characters, 11);
}

#[test]
fn finds_blocks_in_a_long_or_deeply_nested_file() {
    let count = 100_000;
    let long = "- 甲\n\n".repeat(count);
    let depth = 20_000;
    let deep = format!("{}乙\n\n丙\n", "> ".repeat(depth));
    let document = technical(&[("a.md", &long), ("b.md", &deep)]);
    for item in 0..count {
        let paragraph = 2 * item as u32 + 2;
        assert_eq!(hit(&document, 0, 7 * item + 2), inside(paragraph, 0));
    }
    let innermost = depth as u32;
    assert_eq!(hit(&document, 1, 2 * depth + 3), outside(innermost, 3));
    assert_eq!(hit(&document, 1, 2 * depth + 4), None);
    assert_eq!(hit(&document, 1, 2 * depth - 1), textless(innermost - 1));
}
