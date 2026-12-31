//! 照合の結果の領域。

use kotomaki_core::model::{BlockRef, TextSpan};

use crate::model::{AttributeName, Name};
use crate::overlay::EntryId;

/// 1つのブロックの結果。
#[derive(Clone, PartialEq, Debug)]
pub struct BlockMatches {
    /// 評価したブロック。
    pub block: BlockRef,
    /// 有効な定義の一致のうち、英数字の前後の条件だけで落ちたもの。`regions` と同じ順。
    pub boundary_drops: Vec<BoundaryDrop>,
    /// 前から `listed` 個が結果の一覧で、残りは部品としてだけ使われた領域。
    regions: Vec<Region>,
    listed: usize,
}

impl BlockMatches {
    pub(crate) fn new(
        block: BlockRef,
        boundary_drops: Vec<BoundaryDrop>,
        regions: Vec<Region>,
        listed: usize,
    ) -> Self {
        Self {
            block,
            boundary_drops,
            regions,
            listed,
        }
    }

    /// 有効な定義が作った領域。始まりの昇順、終わりの降順、定義の番号の順。
    pub fn regions(&self) -> &[Region] {
        &self.regions[..self.listed]
    }

    /// 番号の領域。結果の一覧にない、部品としてだけ使われた領域も引ける。
    pub fn region(&self, id: RegionId) -> &Region {
        &self.regions[id.0 as usize]
    }
}

/// ブロックの結果の中の領域の番号。ほかのブロックの結果では使えない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct RegionId(pub u32);

/// 領域：条件をすべて満たした一致。
#[derive(Clone, PartialEq, Debug)]
pub struct Region {
    /// 領域を作った定義。
    pub entry: EntryId,
    /// ブロックの論理テキストの中の範囲。
    pub range: TextSpan,
    /// 範囲を持つラベル。書いた順。
    pub labels: Vec<LabelledPart>,
    /// 部品として使った、範囲のぴったり重なる領域。組み込みの文字クラスの領域は入れない。
    pub same_range: Vec<RegionId>,
    /// 組み込みの処理がこの領域だけに付けた情報（`bracket` の `kind` など）。
    pub info: Vec<(AttributeName, String)>,
}

/// ラベルを付けた部品。
#[derive(Clone, PartialEq, Debug)]
pub struct LabelledPart {
    /// ラベル。
    pub label: Name,
    /// 部品の範囲。
    pub range: TextSpan,
    /// 部品の中の参照が一致した領域。前から順。選択では、選んだ枝のものだけを入れる。
    pub regions: Vec<RegionId>,
}

/// 英数字の前後の条件だけで落ちた一致。
#[derive(Clone, PartialEq, Debug)]
pub struct BoundaryDrop {
    /// 落ちた一致の定義。
    pub entry: EntryId,
    /// 落ちた一致の範囲。
    pub range: TextSpan,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::Matcher;
    use crate::matching::testing::{entry_id, load};

    /// 最初のブロックの、すべての領域と落ちた一致の、定義の名前と行、文字列。領域は、結果の一覧とその後ろに分ける。
    fn evaluate(rules: &str, markdown: &str) -> (BlockMatches, [Vec<String>; 3]) {
        let (list, document) = load(&[rules], markdown);
        let block = document.blocks().next().unwrap();
        let matches = Matcher::new(list.clone()).match_block(&document, block);
        let text = document.block(block).text.as_ref().unwrap().as_str();
        let show = |entry: EntryId, range: TextSpan| {
            let entry = &list.entries[entry.0 as usize];
            let name = entry.definition.definition.name.as_str();
            let line = if entry.origin.file.is_some() {
                entry.origin.line
            } else {
                0
            };
            format!("{name}:{line} {}", &text[range.start..range.end])
        };
        let (listed, parts) = matches.regions.split_at(matches.listed);
        let regions = [listed, parts].map(|regions| {
            let regions = regions.iter();
            regions
                .map(|region| show(region.entry, region.range))
                .collect()
        });
        let [listed, parts] = regions;
        let drops = matches.boundary_drops.iter();
        let drops = drops.map(|drop| show(drop.entry, drop.range)).collect();
        (matches, [listed, parts, drops])
    }

    #[test]
    fn listed_regions_are_ordered_by_start_then_longest_then_definition() {
        let rules = concat!(
            "後 : 姓$p \"太郎\" :\n",
            "名 : \"太郎\" :\n",
            "全 : \"岡本太郎\" :\n",
            "姓 : \"岡本\" :\n",
        );
        let (matches, [listed, parts, _]) = evaluate(rules, "岡本太郎と岡本");
        assert_eq!(
            listed,
            [
                "body.block:0 岡本太郎と岡本",
                "後:1 岡本太郎",
                "全:3 岡本太郎",
                "姓:4 岡本",
                "名:2 太郎",
                "姓:4 岡本",
            ]
        );
        assert_eq!(parts, [""; 0]);
        assert_eq!(matches.regions()[1].labels[0].regions, [RegionId(3)]);
    }

    #[test]
    fn regions_used_only_as_parts_follow_the_list_when_they_can_be_reached() {
        let rules = concat!(
            "x : kanji{1,1}$k \"様\" :\n",
            "人物 : \"保\" | \"岡\" | \"川\" :\n",
            "人物 : 人物 | \"村\" :\n",
            "人物 : 人物 not-in=\"川\" :\n",
            "y : 人物{1,}$p :\n",
        );
        let (matches, [listed, parts, _]) = evaluate(rules, "岡様川保");
        assert_eq!(
            listed,
            [
                "body.block:0 岡様川保",
                "x:1 岡様",
                "人物:4 岡",
                "y:5 岡",
                "人物:4 保",
                "y:5 保"
            ]
        );
        // `川` の領域は、結果の一覧からたどれない。
        assert_eq!(
            parts,
            [
                "kanji:0 岡",
                "人物:2 岡",
                "人物:3 岡",
                "人物:2 保",
                "人物:3 保"
            ]
        );
        let id = RegionId;
        let regions = matches.regions();
        assert_eq!(regions[1].labels[0].regions, [id(6)]);
        assert_eq!(regions[2].same_range, [id(8)]);
        assert_eq!(matches.region(id(8)).same_range, [id(7)]);
        assert_eq!(regions[5].labels[0].regions, [id(4)]);
        assert_eq!(matches.region(id(10)).same_range, [id(9)]);
    }

    #[test]
    fn char_classes_are_listed_only_when_redefined() {
        let (_, [listed, parts, _]) = evaluate("x : digit$a alpha$b :\ndigit : digit :\n", "1a");
        assert_eq!(listed, ["body.block:0 1a", "x:1 1a", "digit:2 1"]);
        assert_eq!(parts, ["alpha:0 a"]);
    }

    #[test]
    fn dropped_matches_are_in_the_same_order_as_regions() {
        let rules = "数 : \"12\" :\n短 : \"AI\" :\n長 : \"AIL\" :\n別 : \"AIL\" :\n";
        let (_, [_, _, drops]) = evaluate(rules, "MAILSと123");
        assert_eq!(drops, ["長:3 AIL", "別:4 AIL", "短:2 AI", "数:1 12"]);
    }

    fn region(entry: EntryId, start: usize, end: usize, same_range: Vec<RegionId>) -> Region {
        Region {
            entry,
            range: TextSpan { start, end },
            labels: Vec::new(),
            same_range,
            info: Vec::new(),
        }
    }

    #[test]
    fn list_and_document_from_strings_resolve_a_region() {
        let (list, document) = load(&["人物 : \"岡本\" :", "敵 : \"保本\" :"], "岡本と保本");
        let block = document.blocks().next().unwrap();
        let found = region(entry_id(&list, "人物"), 0, 6, Vec::new());
        let matches = BlockMatches::new(block, Vec::new(), vec![found], 1);
        let found = &matches.regions()[0];
        assert_eq!(list.entries[found.entry.0 as usize].origin.line, 1);
        let text = document.block(matches.block).text.as_ref().unwrap();
        assert_eq!(&text.as_str()[found.range.start..found.range.end], "岡本");
        assert!(entry_id(&list, "敵") > found.entry);
    }

    #[test]
    fn region_ids_reach_listed_and_part_only_regions() {
        let (list, document) = load(&[], "本文");
        let block = document.blocks().next().unwrap();
        let listed = region(entry_id(&list, "any"), 0, 3, vec![RegionId(1)]);
        let part = region(entry_id(&list, "kanji"), 0, 3, Vec::new());
        let matches = BlockMatches::new(block, Vec::new(), vec![listed.clone(), part.clone()], 1);
        assert_eq!(matches.regions(), std::slice::from_ref(&listed));
        assert_eq!(matches.region(RegionId(0)), &listed);
        assert_eq!(matches.region(listed.same_range[0]), &part);
    }
}
