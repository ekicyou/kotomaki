//! ブロックとメタデータの条件。
// 照合の準備をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::iter;

use kotomaki_core::model::{BlockKind, BlockRef, Document, IdOwner, MetaValue};

use crate::model::{Atom, AttributeTest, Condition, Definition, Item, Sequence};
use crate::overlay::{DefinitionList, EntryId, Target};

use super::plan::is_placeholder;

/// ブロックの全体を選ぶ定義か。番号は一覧と同じ。
///
/// 組み込みの `body.block` と、マッチがそのような定義への参照1つだけの定義で真になる。
/// `order` は `Plan::order` にする。ここにない定義では偽になる。
pub(super) fn block_selectors(list: &DefinitionList, order: &[EntryId]) -> Vec<bool> {
    let mut selectors = vec![false; list.entries.len()];
    for &EntryId(at) in order {
        let entry = &list.entries[at as usize];
        let definition = &entry.definition.definition;
        selectors[at as usize] = if is_placeholder(entry) {
            definition.name.as_str() == "body.block"
        } else if is_only_reference(definition) {
            // 参照の並びは、マッチの参照から始まる。
            matches!(entry.references[0].target, Target::Entry(EntryId(used)) if selectors[used as usize])
        } else {
            false
        };
    }
    selectors
}

/// マッチの全体が、繰り返しのない参照1つか。余分な括弧、ラベル、属性の条件はあってよい。
fn is_only_reference(definition: &Definition) -> bool {
    let mut pattern = definition.pattern.as_ref();
    while let Some(inner) = pattern {
        let [Sequence { items }] = inner.branches.as_slice() else {
            return false;
        };
        let [
            Item {
                atom, repeat: None, ..
            },
        ] = items.as_slice()
        else {
            return false;
        };
        pattern = match atom {
            Atom::Reference { .. } => return true,
            Atom::Group(inner) => Some(inner),
            Atom::Text(_) | Atom::Regex(_) | Atom::Quote { .. } => None,
        };
    }
    false
}

/// ブロックが `block`・`level`・`anchor`・`meta` の条件をすべて満たすか。ほかの条件は見ない。
///
/// `selects_blocks` は、定義の `block_selectors` の値である。真なら、入れているブロックと、属する見出しを見ない。
pub(super) fn satisfies(
    conditions: &[Condition],
    document: &Document,
    at: BlockRef,
    selects_blocks: bool,
) -> bool {
    let depth = if selects_blocks { 1 } else { usize::MAX };
    let any = |test: &dyn Fn(BlockRef) -> bool| enclosing(document, at).take(depth).any(test);
    conditions.iter().all(|condition| match condition {
        Condition::Block(name) => any(&|at| document.block(at).kind.name() == *name),
        Condition::Level(level) => any(
            &|at| matches!(&document.block(at).kind, BlockKind::Heading { level: own, .. } if own == level),
        ),
        Condition::Anchor(id) => any(&|at| {
            has_id(document, at, id) || !selects_blocks && is_under_heading(document, at, id)
        }),
        Condition::Meta(tests) => tests.iter().all(|test| has_metadata(document, at, test)),
        _ => true,
    })
}

/// ブロック自身と、それを入れているブロック。内側から順。
fn enclosing(document: &Document, at: BlockRef) -> impl Iterator<Item = BlockRef> {
    iter::successors(Some(at), |&at| {
        let block = document.block(at).parent?;
        Some(BlockRef { block, ..at })
    })
}

/// ブロックそのものに固定ID が書いてあるか。
fn has_id(document: &Document, at: BlockRef, id: &str) -> bool {
    let sites = document.ids().get(id);
    sites.binary_search_by_key(&at, |site| site.at).is_ok()
}

/// 同じブロックに直接入っている見出しのうち、固定ID が `id` のものの範囲に、ブロックが入っているか。
fn is_under_heading(document: &Document, at: BlockRef, id: &str) -> bool {
    let kind = |at| &document.block(at).kind;
    let has_heading_id = |kind: &BlockKind| matches!(kind, BlockKind::Heading { id: Some(own), .. } if own.value == id);
    let Some(parent) = document.block(at).parent else {
        let headings = document.context(at).headings.iter();
        // 文脈の見出しは、前のファイルから続くことがある。
        return headings
            .filter(|heading| heading.file == at.file)
            .any(|&heading| has_heading_id(kind(heading)));
    };
    // 前のブロックをたどるのは、同じブロックの中に、その見出しがあるときだけにする。
    let is_candidate = document.ids().get(id).iter().any(|site| {
        site.owner == IdOwner::Heading
            && site.at.file == at.file
            && site.at < at
            && document.block(site.at).parent == Some(parent)
    });
    if !is_candidate {
        return false;
    }
    // shortcut: 見出しの後の数に比例する。1つの引用に数万のブロックを入れた本文で遅ければ、見出しの範囲を文書ごとに覚える。
    let siblings = &document.file(at.file).block(parent).children;
    let before = siblings.partition_point(|&sibling| sibling < at.block);
    let mut inner = match *kind(at) {
        BlockKind::Heading { level, .. } => level,
        _ => u8::MAX,
    };
    for &block in siblings[..before].iter().rev() {
        let kind = kind(BlockRef { block, ..at });
        if let BlockKind::Heading { level, .. } = *kind
            && level < inner
        {
            if has_heading_id(kind) {
                return true;
            }
            inner = level;
        }
    }
    false
}

/// ブロックのあるファイルのメタデータが、条件を満たすか。
fn has_metadata(document: &Document, at: BlockRef, test: &AttributeTest) -> bool {
    let metadata = document.file(at.file).metadata();
    let entries = metadata.map_or(&[][..], |metadata| &metadata.entries);
    entries.iter().any(|(name, value)| {
        name == test.name.as_str()
            && test.value.as_ref().is_none_or(|text| match value {
                MetaValue::Sequence(items) => items.iter().any(|item| equals(item, text)),
                value => equals(value, text),
            })
    })
}

/// 値1つが、書かれた文字列と等しいか。
fn equals(value: &MetaValue, text: &str) -> bool {
    match value {
        MetaValue::String(value) => value == text,
        MetaValue::Bool(value) => text == if *value { "true" } else { "false" },
        MetaValue::Integer(value) => value.to_string() == text,
        MetaValue::Null | MetaValue::Float(_) | MetaValue::Sequence(_) | MetaValue::Mapping(_) => {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};

    use super::super::plan::plan;
    use super::super::testing::{entry_id, load};
    use super::*;

    fn read(files: &[&str]) -> Document {
        let read = |(at, markdown): (usize, &&str)| {
            let input = FileInput {
                path: &format!("{at}.md"),
                bytes: markdown.as_bytes(),
            };
            let profile = BodyProfile::Technical;
            read_file(input, &ReadOptions { profile })
        };
        Document::assemble(files.iter().enumerate().map(read).collect())
    }

    /// `rules` の定義 `name` の条件を満たすブロック。文字があれば論理テキスト、なければ種類の名前。
    fn kept_by(name: &str, rules: &str, files: &[&str]) -> Vec<String> {
        let (list, _) = load(&[rules], "");
        let selectors = block_selectors(&list, &plan(&list).order);
        let id = entry_id(&list, name).0 as usize;
        let conditions = &list.entries[id].definition.definition.conditions;
        let document = read(files);
        document
            .blocks()
            .filter(|&at| satisfies(conditions, &document, at, selectors[id]))
            .map(|at| {
                let block = document.block(at);
                let text = block.text.as_ref().map(|text| text.as_str());
                text.unwrap_or(block.kind.name()).to_owned()
            })
            .collect()
    }

    /// `pattern` だけの定義の条件を満たすブロック。
    fn kept(pattern: &str, files: &[&str]) -> Vec<String> {
        kept_by("x", &format!("x : {pattern} :"), files)
    }

    #[test]
    fn a_definition_without_place_conditions_keeps_every_block() {
        let kept = kept(
            r#""a" length=1..2 not-in=bracket"#,
            &["# 題\n\n文\n\n---\n"],
        );
        assert_eq!(kept, ["題", "文", "thematic-break"]);
    }

    #[test]
    fn block_and_level_look_at_the_block_and_everything_around_it() {
        let body = "# 一\n\n前\n\n> ## 二\n>\n> - 項目\n>\n>   > 奥\n\n後\n";
        let quote = kept(r#""a" block=block-quote"#, &[body]);
        let inside = ["二", "list", "list-item", "項目", "block-quote", "奥"];
        assert_eq!(quote[0], "block-quote");
        assert_eq!(quote[1..], inside);
        let item = kept(r#""a" block=list-item"#, &[body]);
        assert_eq!(item, inside[2..]);
        assert_eq!(kept(r#""a" block=paragraph"#, &[body]).len(), 4);
        assert_eq!(kept(r#""a" block=heading"#, &[body]), ["一", "二"]);
        assert_eq!(kept(r#""a" block=heading level=2"#, &[body]), ["二"]);
        assert!(kept(r#""a" block=heading level=3"#, &[body]).is_empty());
    }

    #[test]
    fn a_heading_anchor_covers_its_chapter_up_to_the_next_heading_of_its_level() {
        let body =
            "序\n\n# 一 {#第1章}\n\n甲\n\n### 節 {#節}\n\n> 乙\n\n## 次\n\n丙\n\n# 二\n\n丁\n";
        assert_eq!(
            kept(r#""a" anchor="第1章""#, &[body]),
            ["一", "甲", "節", "block-quote", "乙", "次", "丙"]
        );
        assert_eq!(
            kept(r#""a" anchor="節""#, &[body]),
            ["節", "block-quote", "乙"]
        );
        assert!(kept(r#""a" anchor="第１章""#, &[body]).is_empty());
        assert!(kept(r#""a" anchor="章""#, &[body]).is_empty());
    }

    #[test]
    fn a_heading_anchor_ends_with_its_file() {
        let files = ["# 一 {#a}\n\n甲\n", "乙\n\n## 節\n\n丙\n"];
        assert_eq!(kept(r#""a" anchor="a""#, &files), ["一", "甲"]);
        let files = ["甲\n", "# 一 {#a}\n\n乙\n"];
        assert_eq!(kept(r#""a" anchor="a""#, &files), ["一", "乙"]);
    }

    #[test]
    fn a_nested_heading_covers_the_following_blocks_of_the_same_container() {
        let body = "> 前\n>\n> ## 一 {#a}\n>\n> 甲\n>\n> ### 節 {#b}\n>\n> - 乙\n>\n> ## 二\n>\n> 丙\n\n外\n";
        assert_eq!(
            kept(r#""a" anchor="a""#, &[body]),
            ["一", "甲", "節", "list", "list-item", "乙"]
        );
        assert_eq!(
            kept(r#""a" anchor="b""#, &[body]),
            ["節", "list", "list-item", "乙"]
        );
        let body = "> # 一 {#a}\n>\n> 甲\n\n> 乙\n";
        assert_eq!(kept(r#""a" anchor="a""#, &[body]), ["一", "甲"]);
        let body = "- # 一 {#a}\n\n  甲\n- 乙\n";
        assert_eq!(kept(r#""a" anchor="a""#, &[body]), ["一", "甲"]);
    }

    #[test]
    fn each_heading_with_a_repeated_id_has_its_own_scope() {
        for quote in ["", "> "] {
            let lines = [
                "# 一 {#a}",
                "",
                "甲",
                "",
                "## 節 {#a}",
                "",
                "乙",
                "",
                "## 次",
                "",
                "丙",
                "",
                "# 二",
                "",
                "丁",
                "",
                "## 終 {#a}",
                "",
                "戊",
            ];
            let body: String = lines
                .iter()
                .map(|line| format!("{quote}{line}\n"))
                .collect();
            let kept = kept(r#""a" anchor="a""#, &[&body]);
            assert_eq!(
                kept,
                ["一", "甲", "節", "乙", "次", "丙", "終", "戊"],
                "{body}"
            );
        }
    }

    #[test]
    fn anchors_of_figures_and_text_cover_only_their_block() {
        let body = "![絵](a.png){#fig}\n\n甲{#p}\n\n乙\n\n# 題{#h}名\n\n丙\n";
        let document = read(&[body]);
        let figure = document.block(document.ids().get("fig")[0].at).kind.name();
        assert_eq!(figure, "figure");
        assert_eq!(kept(r#""a" anchor="fig""#, &[body])[0], "figure");
        assert!(!kept(r#""a" anchor="fig""#, &[body]).contains(&"甲".to_owned()));
        assert_eq!(kept(r#""a" anchor="p""#, &[body]), ["甲"]);
        assert_eq!(kept(r#""a" anchor="h""#, &[body]), ["題名"]);
    }

    #[test]
    fn all_place_conditions_must_hold() {
        let body = "# 一 {#a}\n\n甲\n\n> 乙\n\n# 二\n\n> 丙\n";
        let expected = ["block-quote", "乙"];
        assert_eq!(
            kept(r#""a" block=block-quote anchor="a""#, &[body]),
            expected
        );
        assert_eq!(
            kept(r#""a" anchor="a" block=block-quote"#, &[body]),
            expected
        );
        assert!(kept(r#""a" anchor="a" meta=[x]"#, &[body]).is_empty());
    }

    #[test]
    fn a_definition_that_selects_blocks_looks_only_at_the_selected_block() {
        let body = "# 一 {#a}\n\n甲\n\n> 乙\n>\n> ## 二\n\n---\n";
        let block = |rest: &str| kept(&format!("body.block {rest}"), &[body]);
        assert_eq!(block("block=block-quote"), ["block-quote"]);
        assert_eq!(block("block=paragraph"), ["甲", "乙"]);
        assert_eq!(block("block=heading level=2"), ["二"]);
        assert_eq!(block("block=thematic-break"), ["thematic-break"]);
        assert_eq!(block(r#"anchor="a""#), ["一"]);
        assert_eq!(kept("body.block{1,1} block=block-quote", &[body]).len(), 3);
    }

    #[test]
    fn definitions_that_select_blocks_are_found_through_single_references() {
        let selects = |rules: &str, name: &str| {
            let (list, _) = load(&[rules], "");
            let selectors = block_selectors(&list, &plan(&list).order);
            selectors[entry_id(&list, name).0 as usize]
        };
        for pattern in [
            "body.block",
            "body.block$p",
            "((body.block$p))$q",
            "body.block[a]",
            r#"body.block block=heading in="a""#,
        ] {
            assert!(selects(&format!("x : {pattern} :"), "x"), "{pattern}");
            assert!(
                selects(&format!("y : x :\nx : {pattern} :"), "y"),
                "{pattern}"
            );
        }
        for pattern in [
            "body.block{1,1}",
            "(body.block{1,1})",
            "body.block | bracket",
            r#"body.block "a""#,
            "bracket",
            "any",
            r#""a" in=body.block"#,
            r"/[^\s\S]/",
        ] {
            assert!(!selects(&format!("x : {pattern} :"), "x"), "{pattern}");
            assert!(
                !selects(&format!("y : x :\nx : {pattern} :"), "y"),
                "{pattern}"
            );
        }

        let narrowed = "body.block : body.block block=block-quote :\nx : body.block :";
        assert!(selects(narrowed, "body.block"));
        assert!(selects(narrowed, "x"));
        let body = "> 甲\n";
        assert_eq!(kept_by("body.block", narrowed, &[body]), ["block-quote"]);
        let replaced = "body.block : \"犯人\" block=block-quote :\nx : body.block :";
        assert!(!selects(replaced, "body.block"));
        assert!(!selects(replaced, "x"));
        assert_eq!(
            kept_by("body.block", replaced, &[body]),
            ["block-quote", "甲"]
        );
        assert!(!selects("body.block ::\nx : body.block :", "x"));
    }

    #[test]
    fn a_long_chain_of_references_still_selects_blocks() {
        let mut rules = "x0 : body.block :\n".to_owned();
        for at in 1..20_000 {
            rules.push_str(&format!("x{at} : x{} :\n", at - 1));
        }
        let (list, _) = load(&[&rules], "");
        let selectors = block_selectors(&list, &plan(&list).order);
        assert!(selectors[entry_id(&list, "x19999").0 as usize]);
    }

    #[test]
    fn metadata_values_are_compared_by_kind() {
        let front = "---\n文: Ａb\n空: ''\n真: true\n偽: false\n数: -42\n十六: 0x1F\n字: '007'\n小数: 1.5\nなし:\n並び: [甲, 2, true, 1.5, [奥], {鍵: 値}]\n無: []\n表: {鍵: 値}\n---\n\n本文\n";
        let holds = |tests: &str| {
            let kept = kept(&format!(r#""a" meta=[{tests}]"#), &[front]);
            assert!(kept.is_empty() || kept.len() == 2, "{kept:?}");
            !kept.is_empty()
        };
        for tests in [
            r#"文="Ａb""#,
            r#"空="""#,
            r#"真="true""#,
            r#"偽="false""#,
            r#"数="-42""#,
            r#"十六="31""#,
            r#"字="007""#,
            r#"並び="甲""#,
            r#"並び="2""#,
            r#"並び="true""#,
            "文",
            "空",
            "偽",
            "小数",
            "なし",
            "並び",
            "無",
            "表",
            r#"文="Ａb" 真="true" なし"#,
        ] {
            assert!(holds(tests), "{tests}");
        }
        for tests in [
            r#"文="Ab""#,
            r#"文="Ａ""#,
            r#"真="True""#,
            r#"真="1""#,
            r#"数="−42""#,
            r#"数="-042""#,
            r#"十六="0x1F""#,
            r#"字="7""#,
            r#"小数="1.5""#,
            r#"なし="""#,
            r#"なし="null""#,
            r#"並び="1.5""#,
            r#"並び="奥""#,
            r#"並び="値""#,
            r#"無="""#,
            r#"表="値""#,
            r#"表="鍵""#,
            "鍵",
            "別",
            r#"文="Ａb" 別"#,
            r#"文="Ａb" 真="false""#,
        ] {
            assert!(!holds(tests), "{tests}");
        }
    }

    #[test]
    fn metadata_comes_from_the_file_of_the_block() {
        let files = ["---\na: 1\n---\n\n甲\n", "---\na: 2\n---\n\n乙\n", "丙\n"];
        assert_eq!(kept(r#""a" meta=[a="1"]"#, &files), ["metadata", "甲"]);
        assert_eq!(kept(r#"body.block meta=[a="2"]"#, &files)[1..], ["乙"]);
        assert_eq!(kept(r#""a" meta=[a]"#, &files).len(), 4);
    }
}
