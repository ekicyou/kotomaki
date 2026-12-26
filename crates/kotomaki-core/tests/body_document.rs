//! 複数のファイルを1つの文書にまとめた結果の確認：ブロックの順、節、場面、メタデータ、脚注の結びつき、固定ID、参照、語の宣言、段落の同一性の情報。

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::{
    BlockId, BlockKind, BlockRef, CODE_PLACEHOLDER, Document, FileId, IdOwner, InlineKind,
    MetaValue, ParsedFile, ReferenceState, suggest_unused_id,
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
