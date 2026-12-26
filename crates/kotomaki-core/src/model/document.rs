//! 文書：本文のファイルの列をまとめた、1冊に当たるもの。

use super::attributes::collect_word_declarations;
use super::context::{Contexts, Identities};
use super::ids::{collect_references, collect_sites};
use super::{
    Block, BlockContext, BlockId, IdTable, IdentityHints, ParsedFile, Reference, SourceSpan,
    TextHit, TextSpan, WordDeclaration,
};
use crate::report::{LineIndex, TextRange};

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

/// ソースの中の1か所：ファイルと、行と列の付いた範囲。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SourceLocation {
    /// 範囲のあるファイル。
    pub file: FileId,
    /// そのファイルの中の範囲。
    pub range: TextRange,
}

/// ソースの位置を含むブロックと、論理テキストの位置。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SourceHit {
    /// 位置を含む最も内側のブロック。
    pub at: BlockRef,
    /// ブロックの論理テキストの中の位置。論理テキストを持たないブロックでは `None`。
    pub text: Option<TextHit>,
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

    /// 論理テキストの範囲に対応するソースの範囲を、論理テキストの順に返す。論理テキストを持たないブロックでは空。
    ///
    /// 空の範囲、長さを超える範囲、文字の途中の範囲は、[`LogicalText::to_source`](super::LogicalText::to_source) のとおりに扱う。
    /// 呼ぶたびにファイルの全体を1回たどる。1つのファイルの多くの範囲を調べるときは、`to_source` の結果を、1つだけ作った [`LineIndex`] に渡す。
    pub fn locate(&self, at: BlockRef, range: TextSpan) -> Vec<SourceLocation> {
        let Some(text) = &self.block(at).text else {
            return Vec::new();
        };
        let lines = LineIndex::new(self.file(at.file).source_text());
        text.to_source(range)
            .into_iter()
            .map(|span| SourceLocation {
                file: at.file,
                range: lines.range(span.start..span.end),
            })
            .collect()
    }

    /// ソースの範囲に行と列を付ける。[`Document::locate`] と同じく、呼ぶたびにファイルの全体を1回たどる。
    pub fn source_range(&self, file: FileId, span: SourceSpan) -> TextRange {
        LineIndex::new(self.file(file).source_text()).range(span.start..span.end)
    }

    /// ソースの位置を含む最も内側のブロックと、論理テキストの位置を返す。どのブロックにも入らない位置と、ファイルの長さを超える位置では `None`。
    ///
    /// ブロックの終わりの位置も、そのブロックに入る。次のブロックの始めと重なるときは、次のブロックを返す。
    /// 文字の途中の位置は、[`LogicalText::from_source`](super::LogicalText::from_source) のとおりに扱う。
    pub fn locate_source(&self, file: FileId, offset: usize) -> Option<SourceHit> {
        let blocks = self.file(file).blocks();
        let started = blocks.partition_point(|block| block.source.start <= offset);
        let mut index = started.checked_sub(1)?;
        // 子の範囲は親からはみ出すことがあるので、根から降りずに、最後に始まったブロックから親へたどる。
        while blocks[index].source.end < offset {
            index = blocks[index].parent?.0 as usize;
        }
        let text = blocks[index].text.as_ref();
        Some(SourceHit {
            at: BlockRef {
                file,
                block: BlockId(index as u32),
            },
            text: text.map(|text| text.from_source(offset)),
        })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BlockKind;

    #[test]
    fn finds_a_child_that_extends_beyond_its_parent() {
        let block = |kind, (start, end), parent: Option<u32>, children: &[u32]| Block {
            kind,
            source: SourceSpan { start, end },
            parent: parent.map(BlockId),
            children: children.iter().copied().map(BlockId).collect(),
            text: None,
        };
        let content = String::new();
        let file = ParsedFile {
            path: "a.md".to_owned(),
            source_text: ">     <b>\n\n\n---".to_owned(),
            blocks: vec![
                block(BlockKind::BlockQuote, (0, 9), None, &[1]),
                block(BlockKind::HtmlBlock { content }, (6, 11), Some(0), &[]),
                block(BlockKind::ThematicBreak, (12, 15), None, &[]),
            ],
            roots: vec![BlockId(0), BlockId(2)],
            metadata: None,
            link_definitions: Vec::new(),
            notes: Vec::new(),
            utf8_failure: None,
        };
        let document = Document::assemble(vec![file]);
        let found: Vec<_> = (0..=16)
            .map(|offset| {
                let hit = document.locate_source(FileId(0), offset)?;
                Some(hit.at.block.0)
            })
            .collect();
        let mut expected = [Some(0); 17];
        expected[6..=11].fill(Some(1));
        expected[12..=15].fill(Some(2));
        expected[16] = None;
        assert_eq!(found, expected);
    }
}
