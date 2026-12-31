//! 引き継ぎを含む属性の一覧と、属性の条件。
// 照合の準備をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::collections::HashSet;
use std::iter;
use std::mem::{Discriminant, discriminant};

use kotomaki_core::model::TextSpan;

use crate::model::{AttributeName, AttributeTest, ContentItem, Instruction, Name};
use crate::overlay::{DefinitionList, EntryId};

use super::region::{Region, RegionId};

/// 領域に付く属性。
#[derive(Clone, PartialEq, Debug)]
pub struct Attribute<'a> {
    /// 属性の中身。
    pub value: AttributeValue<'a>,
    /// 属性に書かれたラベル。なければ、一致の全体に付く属性である。
    pub label: Option<&'a Name>,
    /// 属性を付ける範囲。
    pub range: TextSpan,
    /// この属性が書かれている定義。引き継いだ属性では、前の定義になる。
    pub written_in: EntryId,
}

/// 属性の中身。指示の値の `None` は、値を省いたことを表す。
#[derive(Clone, PartialEq, Debug)]
pub enum AttributeValue<'a> {
    /// 指示。
    Instruction(&'a Instruction),
    /// 情報の名前と値。
    Info {
        /// 情報の名前。
        name: &'a AttributeName,
        /// 書かれた値。
        value: &'a str,
    },
}

/// 1つの定義に1つしか付かない、属性の名前。
#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    Instruction(Discriminant<Instruction>),
    Info(&'a AttributeName),
}

/// 領域に付く属性。書いた行の属性、引き継いだ属性、`Region::info` の順。
pub(super) fn attributes<'a>(
    list: &'a DefinitionList,
    region: &'a Region,
) -> impl Iterator<Item = Attribute<'a>> {
    let mut seen = HashSet::new();
    let written = written(list, region.entry).filter_map(move |(written_in, item)| {
        let (key, value, label) = match item {
            ContentItem::Instruction {
                instruction,
                target,
            } => (
                Key::Instruction(discriminant(instruction)),
                AttributeValue::Instruction(instruction),
                target,
            ),
            ContentItem::Info {
                name,
                value,
                target,
            } => (
                Key::Info(name),
                AttributeValue::Info { name, value },
                target,
            ),
            ContentItem::Inherit | ContentItem::Priority(_) => return None,
        };
        // 範囲のないラベルの属性も、引き継いだ同じ名前の属性を隠す。
        if !seen.insert(key) {
            return None;
        }
        let range = match label {
            Some(label) => {
                region
                    .labels
                    .iter()
                    .find(|part| part.label == *label)?
                    .range
            }
            None => region.range,
        };
        Some(Attribute {
            value,
            label: label.as_ref(),
            range,
            written_in,
        })
    });
    let info = region.info.iter().map(|(name, value)| Attribute {
        value: AttributeValue::Info { name, value },
        label: None,
        range: region.range,
        written_in: region.entry,
    });
    written.chain(info)
}

/// 領域が、属性の条件をすべて満たすか。`lookup` は `Region::same_range` の領域を引く。
pub(super) fn satisfies<'r>(
    list: &DefinitionList,
    region: &'r Region,
    filter: &[AttributeTest],
    lookup: impl Fn(RegionId) -> &'r Region,
) -> bool {
    filter.iter().all(|test| {
        let mut seen = HashSet::new();
        let mut pending = vec![region];
        while let Some(region) = pending.pop() {
            match own_answer(list, region, test) {
                Some(true) => return true,
                Some(false) => {}
                None => {
                    let parts = region.same_range.iter();
                    pending.extend(parts.filter(|id| seen.insert(**id)).map(|&id| lookup(id)));
                }
            }
        }
        false
    })
}

/// 領域の全体に付く、条件の名前の情報が、条件を満たすか。その名前の情報がなければ `None`。
fn own_answer(list: &DefinitionList, region: &Region, test: &AttributeTest) -> Option<bool> {
    let written = written(list, region.entry).find_map(|(_, item)| match item {
        ContentItem::Info {
            name,
            value,
            target,
        } if *name == test.name => Some((value, target)),
        _ => None,
    });
    let written = written.and_then(|(value, target)| target.is_none().then_some(value));
    let info = region.info.iter().filter(|(name, _)| *name == test.name);
    info.map(|(_, value)| value)
        .chain(written)
        .map(|value| test.value.as_ref().is_none_or(|expected| expected == value))
        .reduce(|one, other| one || other)
}

/// 定義の注釈内容と、引き継いだ注釈内容。定義し直した行が先になり、同じ名前の属性では先のものが効く。
///
/// 定義ごとに複製すると、属性を足す定義し直しの数の2乗のメモリを使うので、`Entry::previous` をたどる。
fn written(list: &DefinitionList, at: EntryId) -> impl Iterator<Item = (EntryId, &ContentItem)> {
    let entry = |EntryId(at)| &list.entries[at as usize];
    let lines = iter::successors(Some(at), move |&at| {
        let inherits = entry(at).definition.definition.content.inherits();
        inherits.then_some(entry(at).previous).flatten()
    });
    lines.flat_map(move |at| {
        let items = entry(at).definition.definition.content.items.iter();
        items.map(move |item| (at, item))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::matching::region::LabelledPart;
    use crate::matching::testing::{entry_id, load};
    use crate::model::Atom;

    const RANGE: TextSpan = TextSpan { start: 3, end: 12 };

    fn list(rules: &[&str]) -> Arc<DefinitionList> {
        load(rules, "").0
    }

    fn region(list: &DefinitionList, name: &str, same_range: &[u32]) -> Region {
        Region {
            entry: entry_id(list, name),
            range: RANGE,
            labels: Vec::new(),
            same_range: same_range.iter().copied().map(RegionId).collect(),
            info: Vec::new(),
        }
    }

    fn info(name: &str, value: &str) -> (AttributeName, String) {
        (AttributeName::new(name).unwrap(), value.to_owned())
    }

    /// 属性を `名前=値$ラベル@始まり..終わり 行の番号` の形にしたもの。
    fn show(list: &DefinitionList, region: &Region) -> Vec<String> {
        let found = attributes(list, region);
        let show = found.map(|attribute| {
            let value = match attribute.value {
                AttributeValue::Instruction(instruction) => format!("{instruction:?}"),
                AttributeValue::Info { name, value } => format!("{}={value}", name.as_str()),
            };
            let label = attribute.label.map(|label| format!("${}", label.as_str()));
            let line = list.entries[attribute.written_in.0 as usize].origin.line;
            let TextSpan { start, end } = attribute.range;
            format!("{value}{}@{start}..{end} {line}", label.unwrap_or_default())
        });
        show.collect()
    }

    /// 注釈ファイルの書き方の `[…]` を読んだ条件。
    fn filter(tests: &str) -> Vec<AttributeTest> {
        let (list, _) = load(&[&format!("a : \"a\" :\nx : a{tests} :")], "");
        let entry = list.effective("x").unwrap();
        let pattern = entry.definition.definition.pattern.as_ref().unwrap();
        let Atom::Reference { filter, .. } = &pattern.branches[0].items[0].atom else {
            panic!("{tests}");
        };
        filter.clone()
    }

    /// `regions` の先頭の領域が、条件を満たすか。
    fn satisfies(list: &DefinitionList, regions: &[Region], tests: &str) -> bool {
        let lookup = |id: RegionId| &regions[id.0 as usize];
        super::satisfies(list, &regions[0], &filter(tests), lookup)
    }

    #[test]
    fn written_attributes_come_in_order_without_priority_and_omitted_values_stay_omitted() {
        let list = list(&["a : \"a\" : ruby 分類=\"Ａ\" priority=3 index abbr=\"x\" kenten"]);
        assert_eq!(
            show(&list, &region(&list, "a", &[])),
            [
                "Ruby(None)@3..12 1",
                "分類=Ａ@3..12 1",
                "Index(None)@3..12 1",
                "Abbr(Some(\"x\"))@3..12 1",
                "Kenten@3..12 1",
            ]
        );
    }

    #[test]
    fn empty_content_and_priority_alone_give_no_attribute() {
        let list = list(&["a : \"a\" :\nb : \"b\" : priority=1"]);
        assert!(show(&list, &region(&list, "a", &[])).is_empty());
        assert!(show(&list, &region(&list, "b", &[])).is_empty());
    }

    #[test]
    fn labelled_attributes_take_the_range_of_the_part_or_are_left_out() {
        let list =
            list(&["a : \"a\"$p | \"b\"$q : ruby$p=\"え\" 種類$q=\"b\" 分類=\"人\" nobreak$p"]);
        let mut region = region(&list, "a", &[]);
        region.labels = vec![LabelledPart {
            label: Name::new("p").unwrap(),
            range: TextSpan { start: 6, end: 9 },
            regions: Vec::new(),
        }];
        assert_eq!(
            show(&list, &region),
            [
                "Ruby(Some([\"え\"]))$p@6..9 1",
                "分類=人@3..12 1",
                "Nobreak$p@6..9 1",
            ]
        );
    }

    #[test]
    fn inherited_attributes_follow_the_own_ones_and_keep_where_they_were_written() {
        let list = list(&[
            "a : \"a\" scope=chapter : ruby=\"い\" 分類=\"人\" 種類=\"x\" priority=5\n\
             a : \"b\" : 種類=\"y\" a kenten\n\
             a : \"c\"$p : a class=\"k\" ruby$p",
        ]);
        let mut last = region(&list, "a", &[]);
        assert_eq!(
            show(&list, &last),
            [
                "Class([\"k\"])@3..12 3",
                "種類=y@3..12 2",
                "Kenten@3..12 2",
                "分類=人@3..12 1",
            ]
        );
        last.entry = list.entries[last.entry.0 as usize].previous.unwrap();
        assert_eq!(
            show(&list, &last),
            [
                "種類=y@3..12 2",
                "Kenten@3..12 2",
                "Ruby(Some([\"い\"]))@3..12 1",
                "分類=人@3..12 1",
            ]
        );
    }

    #[test]
    fn nothing_is_inherited_without_writing_it_or_from_a_disabled_definition() {
        let list = list(&["a : \"a\" : 分類=\"人\"\na : a : 種類=\"x\"\n\
             b : \"b\" : 分類=\"人\"\nb : :\nb : \"c\" : b 種類=\"x\""]);
        assert_eq!(show(&list, &region(&list, "a", &[])), ["種類=x@3..12 2"]);
        assert_eq!(show(&list, &region(&list, "b", &[])), ["種類=x@3..12 5"]);
    }

    #[test]
    fn information_of_the_region_comes_last_and_belongs_to_its_definition() {
        let list = list(&["a : \"a\" : 分類=\"人\""]);
        let mut region = region(&list, "a", &[]);
        region.info = vec![info("kind", "「」")];
        assert_eq!(
            show(&list, &region),
            ["分類=人@3..12 1", "kind=「」@3..12 1"]
        );
        assert!(satisfies(&list, &[region], "[kind=\"「」\" 分類]"));
    }

    #[test]
    fn a_filter_compares_the_written_value_and_requires_every_test() {
        let list = list(&["a : \"a\" : 分類=\"敵\" 番号=\"１\"\na : \"b\" : a 種類=\"x\""]);
        let regions = [region(&list, "a", &[])];
        for (tests, expected) in [
            ("[分類=\"敵\"]", true),
            ("[分類=\"味方\"]", false),
            ("[分類]", true),
            ("[読み]", false),
            ("[番号=\"１\"]", true),
            ("[番号=\"1\"]", false),
            ("[分類=\"敵\" 種類=\"x\"]", true),
            ("[分類=\"敵\" 種類=\"y\"]", false),
            ("[分類=\"敵\" 分類=\"敵\"]", true),
            ("[分類=\"敵\" 分類=\"味方\"]", false),
            ("", true),
        ] {
            assert_eq!(satisfies(&list, &regions, tests), expected, "{tests}");
        }
    }

    #[test]
    fn a_filter_ignores_instructions_and_labelled_information() {
        let list = list(&["a : \"a\"$p : ruby=\"え\" kenten 分類$p=\"敵\""]);
        let regions = [region(&list, "a", &[])];
        for tests in ["[ruby]", "[ruby=\"え\"]", "[kenten]", "[分類]"] {
            assert!(!satisfies(&list, &regions, tests), "{tests}");
        }
    }

    #[test]
    fn a_filter_falls_back_to_regions_of_the_same_range() {
        let list = list(&["人物.勇者岡本 : \"岡本\" : 分類=\"味方\"\n\
             人物.魔王 : \"魔王\" : 分類=\"敵\"\n\
             人物 : 人物.勇者岡本 | 人物.魔王 :\n\
             登場 : 人物 : 種類=\"人\"\n\
             中立 : 人物 : 分類=\"中立\"\n\
             付箋 : 人物$p : 分類$p=\"付箋\""]);
        let hero = region(&list, "人物.勇者岡本", &[]);
        let enemy = region(&list, "人物.魔王", &[]);
        let check = |name, same_range: &[u32], tests| {
            let regions = [
                region(&list, name, same_range),
                hero.clone(),
                enemy.clone(),
                region(&list, "人物", &[2]),
            ];
            satisfies(&list, &regions, tests)
        };
        assert!(check("人物", &[2], "[分類=\"敵\"]"));
        assert!(!check("人物", &[1], "[分類=\"敵\"]"));
        assert!(!check("人物", &[], "[分類]"));
        assert!(check("人物", &[1, 2], "[分類=\"敵\"]"));
        assert!(check("人物", &[1, 2], "[分類=\"敵\" 分類=\"味方\"]"));
        assert!(check("登場", &[3], "[分類=\"敵\" 種類=\"人\"]"));
        assert!(!check("中立", &[3], "[分類=\"敵\"]"));
        assert!(check("付箋", &[3], "[分類=\"敵\"]"));
        // 途中の領域に値があれば、その先は見ない。
        let regions = [
            region(&list, "人物", &[1]),
            region(&list, "中立", &[2]),
            enemy.clone(),
        ];
        assert!(!satisfies(&list, &regions, "[分類=\"敵\"]"));
    }

    #[test]
    fn deep_and_widely_shared_same_ranges_are_visited_once() {
        const DEPTH: u32 = 100_000;
        let list = list(&["a : \"a\" :\nb : \"b\" : 分類=\"敵\""]);
        let mut regions: Vec<_> = (0..DEPTH)
            .flat_map(|at| {
                let next = [at * 2 + 2, at * 2 + 3];
                [region(&list, "a", &next), region(&list, "a", &next)]
            })
            .collect();
        regions.extend([region(&list, "a", &[]), region(&list, "b", &[])]);
        assert!(satisfies(&list, &regions, "[分類=\"敵\"]"));
        assert!(!satisfies(&list, &regions, "[分類=\"味方\"]"));
    }

    #[test]
    fn a_hidden_or_labelled_attribute_still_replaces_the_inherited_one() {
        let list = list(&["a : \"a\" : 分類=\"敵\" ruby=\"い\"\n\
             a : \"b\"$p | \"c\" : a 分類$p=\"x\" ruby$p"]);
        let regions = [region(&list, "a", &[])];
        assert!(show(&list, &regions[0]).is_empty());
        assert!(!satisfies(&list, &regions, "[分類]"));
    }

    #[test]
    fn a_long_chain_of_redefinitions_keeps_every_attribute() {
        const LINES: usize = 20_000;
        let mut text = "a : \"a\" : i0=\"x\"\n".to_owned();
        for at in 1..LINES {
            text.push_str(&format!("a : \"a\" : a i{at}=\"x\"\n"));
        }
        let list = list(&[&text]);
        let regions = [region(&list, "a", &[])];
        assert_eq!(attributes(&list, &regions[0]).count(), LINES);
        assert!(satisfies(&list, &regions, "[i0=\"x\"]"));
    }
}
