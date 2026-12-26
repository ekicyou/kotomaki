//! 節と場面、段落の同一性の情報：ブロックがどの見出しの下の何番目の場面にあり、前後にどの固定ID があるか。

use super::document::blocks;
use super::{BlockId, BlockKind, BlockRef, FileId, IdSite, ParsedFile};

/// ブロックの文脈：ブロックを含む節の見出しと、場面の番号。
///
/// 入れ子の中のブロックは、それを含む最上位のブロックと同じ文脈を持つ。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockContext {
    /// ブロックを含む節の見出し。上位から順に並ぶ。見出しのブロックでは、自分を含めない。
    pub headings: Vec<BlockRef>,
    /// 場面の番号。最上位の見出しで 0 に戻り、場面転換で 1 つ増える。場面転換のブロックは、増えた後の番号を持つ。
    pub scene: u32,
}

/// 文書のすべてのブロックの文脈。
///
/// 同じ文脈のブロックは続いて並ぶので、文脈は変わり目ごとに1つだけ持ち、ブロックからは番号で引く。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Contexts {
    contexts: Vec<BlockContext>,
    /// ファイルごとの、ブロックの順に並べた `contexts` の番号。
    by_file: Vec<Vec<usize>>,
}

impl Contexts {
    pub(super) fn new(files: &[ParsedFile]) -> Self {
        let mut contexts = vec![BlockContext::default()];
        let mut by_file = Vec::with_capacity(files.len());
        let mut open: Vec<(u8, BlockRef)> = Vec::new();
        for (file, parsed) in files.iter().enumerate() {
            let mut indices = Vec::with_capacity(parsed.blocks().len());
            for (index, block) in parsed.blocks().iter().enumerate() {
                let kind = block.parent.is_none().then_some(&block.kind);
                match kind {
                    Some(&BlockKind::Heading { level, .. }) => {
                        while open.last().is_some_and(|&(outer, _)| outer >= level) {
                            open.pop();
                        }
                        contexts.push(section(&open));
                        indices.push(contexts.len() - 1);
                        let at = BlockRef {
                            file: FileId(file as u32),
                            block: BlockId(index as u32),
                        };
                        open.push((level, at));
                        contexts.push(section(&open));
                        continue;
                    }
                    Some(BlockKind::SceneBreak) => {
                        let scene = contexts[contexts.len() - 1].scene + 1;
                        contexts.push(BlockContext {
                            scene,
                            ..section(&open)
                        });
                    }
                    _ => {}
                }
                indices.push(contexts.len() - 1);
            }
            by_file.push(indices);
        }
        Self { contexts, by_file }
    }

    pub(super) fn get(&self, at: BlockRef) -> &BlockContext {
        &self.contexts[self.by_file[at.file.0 as usize][at.block.0 as usize]]
    }
}

fn section(open: &[(u8, BlockRef)]) -> BlockContext {
    BlockContext {
        headings: open.iter().map(|&(_, heading)| heading).collect(),
        scene: 0,
    }
}

/// 段落の同一性の推定に使う情報。論理テキストは、ブロックの `text` から読む。
///
/// 固定ID は、見出し・アンカー・図のものを数える。ブロックの中に書いた ID は、前にも後にも数えない。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityHints {
    /// 文書の中の、文字を持つブロックだけを数えた順番。0 から数える。
    pub ordinal: usize,
    /// 前のブロックにある、最も近い固定ID。文書の頭まで無ければ `None`。
    pub previous_id: Option<String>,
    /// 後のブロックにある、最も近い固定ID。文書の末尾まで無ければ `None`。
    pub next_id: Option<String>,
}

/// 段落の同一性の情報を引く表。どちらの列も文書の順に並ぶ。
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Identities {
    texts: Vec<BlockRef>,
    ids: Vec<(BlockRef, String)>,
}

impl Identities {
    pub(super) fn new(files: &[ParsedFile], sites: &[(String, IdSite)]) -> Self {
        Self {
            texts: blocks(files)
                .filter(|(_, block)| block.text.is_some())
                .map(|(at, _)| at)
                .collect(),
            ids: sites
                .iter()
                .map(|(id, site)| (site.at, id.clone()))
                .collect(),
        }
    }

    pub(super) fn get(&self, at: BlockRef) -> Option<IdentityHints> {
        let ordinal = self.texts.binary_search(&at).ok()?;
        let before = self.ids.partition_point(|&(site, _)| site < at);
        let after = self.ids.partition_point(|&(site, _)| site <= at);
        let id = |index: usize| self.ids.get(index).map(|(_, id)| id.clone());
        Some(IdentityHints {
            ordinal,
            previous_id: before.checked_sub(1).and_then(id),
            next_id: id(after),
        })
    }
}
