//! 文書：本文のファイルの列をまとめた、1冊に当たるもの。

use super::attributes::collect_word_declarations;
use super::context::{Contexts, Identities};
use super::ids::{collect_references, collect_sites};
use super::{
    Block, BlockContext, BlockId, IdTable, IdentityHints, ParsedFile, Reference, WordDeclaration,
};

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
/// 引数の [`FileId`]・[`BlockRef`]・[`WordDeclaration`] には、その文書のものを渡す。文書にない番号を渡すと panic する。
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    files: Vec<ParsedFile>,
    contexts: Contexts,
    identities: Identities,
    ids: IdTable,
    references: Vec<Reference>,
    word_declarations: Vec<WordDeclaration>,
}

impl Document {
    /// ファイルの列を、受け取った順で1つの文書にする。
    pub fn assemble(files: Vec<ParsedFile>) -> Document {
        let contexts = Contexts::new(&files);
        let sites = collect_sites(&files);
        let identities = Identities::new(&files, &sites);
        let ids = IdTable::new(sites);
        let references = collect_references(&files, &ids);
        let word_declarations = collect_word_declarations(&files);
        Self {
            files,
            contexts,
            identities,
            ids,
            references,
            word_declarations,
        }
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
        blocks(&self.files).map(|(at, _)| at)
    }

    /// 文書の中の1つのブロックの中身。
    pub fn block(&self, at: BlockRef) -> &Block {
        self.file(at.file).block(at.block)
    }

    /// ブロックを含む節と場面。
    pub fn context(&self, at: BlockRef) -> &BlockContext {
        self.contexts.get(at)
    }

    /// 見出し・アンカー・図の固定ID の表。
    pub fn ids(&self) -> &IdTable {
        &self.ids
    }

    /// 文書の中の ID を指す参照の列。文書の順。
    pub fn references(&self) -> &[Reference] {
        &self.references
    }

    /// 語の宣言の一覧。文書の順。同じ語の宣言もまとめない。
    pub fn word_declarations(&self) -> &[WordDeclaration] {
        &self.word_declarations
    }

    /// 宣言した語。属性を付けた範囲の論理テキストそのもので、`[]{@…}` なら空、インラインコードなら置き換えた記号になる。
    pub fn declared_word(&self, declaration: &WordDeclaration) -> &str {
        let text = self.block(declaration.at).text.as_ref();
        let text = text.expect("語の宣言のあるブロックは論理テキストを持つ");
        let range = text.inlines()[declaration.inline].range;
        &text.as_str()[range.start..range.end]
    }

    /// 段落の同一性の推定に使う情報。文字を持たないブロックでは `None`。
    pub fn identity_hints(&self, at: BlockRef) -> Option<IdentityHints> {
        self.block(at).text.as_ref()?;
        self.identities.get(at)
    }
}

/// ファイルの列のすべてのブロックを、受け取ったファイルの順、書かれた順に返す。
pub(super) fn blocks(files: &[ParsedFile]) -> impl Iterator<Item = (BlockRef, &Block)> {
    files.iter().enumerate().flat_map(|(file, parsed)| {
        parsed
            .blocks()
            .iter()
            .enumerate()
            .map(move |(index, block)| {
                let at = BlockRef {
                    file: FileId(file as u32),
                    block: BlockId(index as u32),
                };
                (at, block)
            })
    })
}
