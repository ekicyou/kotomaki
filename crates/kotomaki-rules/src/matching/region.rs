//! 照合の結果の領域。

use kotomaki_core::model::{BlockRef, TextSpan};

use crate::model::{AttributeName, Name};
use crate::overlay::EntryId;

/// 1つのブロックの結果。
#[derive(Clone, PartialEq, Debug)]
pub struct BlockMatches {
    /// 評価したブロック。
    pub block: BlockRef,
    /// 有効な定義の一致のうち、英数字の前後の条件だけで落ちたもの。
    pub boundary_drops: Vec<BoundaryDrop>,
    /// 前から `listed` 個が結果の一覧で、残りは部品としてだけ使われた領域。
    regions: Vec<Region>,
    listed: usize,
}

impl BlockMatches {
    // 組み立てる処理をつなぐまで、テストだけが呼ぶ。
    #[allow(dead_code)]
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
    use crate::matching::testing::{entry_id, load};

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
