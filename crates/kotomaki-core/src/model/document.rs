//! 文書：本文のファイルの列をまとめた、1冊に当たるもの。

use super::context::Contexts;
use super::{Block, BlockContext, BlockId, ParsedFile};

/// ファイルの番号。受け取った順に 0 から数える。その文書の中だけで通じる。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct FileId(pub u32);

/// 文書の中の1つのブロック。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BlockRef {
    /// ブロックのあるファイル。
    pub file: FileId,
    /// そのファイルの中でのブロックの番号。
    pub block: BlockId,
}

/// 文書：ファイルの列と、ファイルをまたいで求めた情報。
///
/// 引数の [`FileId`] と [`BlockRef`] には、その文書のものを渡す。文書にない番号を渡すと panic する。
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    files: Vec<ParsedFile>,
    contexts: Contexts,
}

impl Document {
    /// ファイルの列を、受け取った順で1つの文書にする。
    pub fn assemble(files: Vec<ParsedFile>) -> Document {
        let contexts = Contexts::new(&files);
        Self { files, contexts }
    }

    /// 受け取った順のファイルの列。メタデータはファイルごとに持ち、合成しない。
    pub fn files(&self) -> &[ParsedFile] {
        &self.files
    }

    /// 番号のファイル。
    pub fn file(&self, id: FileId) -> &ParsedFile {
        &self.files[id.0 as usize]
    }

    /// すべてのブロックを文書の順に返す。
    pub fn blocks(&self) -> impl Iterator<Item = BlockRef> + '_ {
        self.files.iter().enumerate().flat_map(|(file, parsed)| {
            (0..parsed.blocks().len()).map(move |block| BlockRef {
                file: FileId(file as u32),
                block: BlockId(block as u32),
            })
        })
    }

    /// 文書の中の1つのブロックの中身。
    pub fn block(&self, at: BlockRef) -> &Block {
        self.file(at.file).block(at.block)
    }

    /// ブロックを含む節と場面。
    pub fn context(&self, at: BlockRef) -> &BlockContext {
        self.contexts.get(at)
    }
}
