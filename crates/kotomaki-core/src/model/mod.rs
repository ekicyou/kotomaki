//! 共通モデル：本文の形式によらないブロックと論理テキスト。依存は 報告 → モデル の向きで、読み込みと検査は参照しない。

mod attributes;
mod block;
mod context;
mod document;
mod ids;
mod inline;
mod meta;
mod text;

pub use attributes::WordDeclaration;
pub use block::{AlertKind, Block, BlockKind, FixedId, Image, ImagePath, ResolvedImagePath};
pub use context::{BlockContext, IdentityHints};
pub use document::{BlockRef, Document, FileId, SourceHit, SourceLocation};
pub use ids::{IdOwner, IdSite, IdTable, Reference, ReferenceState, suggest_unused_id};
pub use inline::{Attribute, AttributeScope, Inline, InlineKind};
pub use meta::{MetaValue, Metadata};
pub use text::{CODE_PLACEHOLDER, LogicalText, Segment, SegmentKind, TextHit};

/// 「指示」に当たる属性の名前。本文には書けない。
pub const INSTRUCTIONS: [&str; 7] = ["class", "ruby", "kenten", "tcy", "nobreak", "index", "abbr"];

/// ソースの範囲。ファイルの頭からのバイト位置で、end は含まない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct SourceSpan {
    /// 範囲の始め。
    pub start: usize,
    /// 範囲の終わり。
    pub end: usize,
}

/// 論理テキストの範囲。論理テキストの頭からのバイト位置で、end は含まない。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct TextSpan {
    /// 範囲の始め。
    pub start: usize,
    /// 範囲の終わり。
    pub end: usize,
}

/// ブロックの番号。ParsedFile の中だけで通じる。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct BlockId(pub u32);

/// 1つのファイルを読んだ結果。
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedFile {
    pub(crate) path: String,
    pub(crate) source_text: String,
    pub(crate) blocks: Vec<Block>,
    pub(crate) roots: Vec<BlockId>,
    pub(crate) metadata: Option<Metadata>,
    pub(crate) link_definitions: Vec<LinkDefinition>,
    pub(crate) notes: Vec<SyntaxNote>,
    pub(crate) utf8_failure: Option<Utf8Failure>,
}

impl ParsedFile {
    /// 根からの `/` 区切りの相対パス。
    pub fn path(&self) -> &str {
        &self.path
    }

    /// 先頭の BOM を含むソースの全体。UTF-8 として読めなかったときは空。
    pub fn source_text(&self) -> &str {
        &self.source_text
    }

    /// ソースに書かれた順に並べたブロックの列。
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// ほかのブロックに入っていないブロックの番号の列。
    pub fn roots(&self) -> &[BlockId] {
        &self.roots
    }

    /// 番号のブロック。このファイルにない番号を渡すと panic する。
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[id.0 as usize]
    }

    /// 文書のメタデータ。
    pub fn metadata(&self) -> Option<&Metadata> {
        self.metadata.as_ref()
    }

    /// 参照リンクの定義の列。
    pub fn link_definitions(&self) -> &[LinkDefinition] {
        &self.link_definitions
    }

    /// 読み込みの所見の列。
    pub fn notes(&self) -> &[SyntaxNote] {
        &self.notes
    }

    /// UTF-8 として読めなかった位置。読めたときは `None`。
    pub fn utf8_failure(&self) -> Option<Utf8Failure> {
        self.utf8_failure
    }
}

/// UTF-8 として読めなかった位置。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Utf8Failure {
    /// 先頭から UTF-8 として読めたバイト数。
    pub valid_up_to: usize,
}

/// 参照リンクの定義。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LinkDefinition {
    /// 定義の名前。
    pub label: String,
    /// リンク先。
    pub destination: String,
    /// 書いてあれば、リンクの題。
    pub title: Option<String>,
    /// 定義のソースの範囲。
    pub source: SourceSpan,
}

/// 共通モデルに載らない、読み込みの所見。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SyntaxNote {
    /// 所見の種類。
    pub kind: SyntaxNoteKind,
    /// 所見のソースの範囲。
    pub source: SourceSpan,
}

/// 読み込みの所見の種類。
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SyntaxNoteKind {
    /// 強調の記号。
    Emphasis,
    /// 太字の記号。
    Strong,
    /// 打ち消し線の記号。
    Strikethrough,
    /// 太字にならず、文字として残った `**` の組。
    UnreadStrong,
    /// 打ち消し線にならず、文字として残った `~~` の組。
    UnreadStrikethrough,
    /// 画像の代替テキストの中の、HTML のタグかコメント1つ。インライン要素にはならない。
    HtmlInAltText,
    /// クラスの指定。
    ClassSpec,
    /// 「指示」の名前を使った属性。
    InstructionAttribute {
        /// 書いてある名前。
        name: String,
    },
    /// 書き損じた波括弧の記法。
    MalformedAttributes,
    /// Setext 形式の見出し。
    SetextHeading,
    /// 字下げで書いたコードブロック。
    IndentedCode,
    /// 行末の空白で書いた改行。
    TrailingSpaceBreak,
    /// 決まった種類でない注記。
    UnknownAlert {
        /// 書いてある名前。
        name: String,
    },
    /// 定義のない参照リンク。
    UndefinedLinkReference {
        /// 参照している定義の名前。
        label: String,
    },
    /// 読めない front matter。
    FrontMatterInvalid {
        /// 読めない理由の説明。
        detail: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(
        kind: BlockKind,
        source: (usize, usize),
        parent: Option<u32>,
        children: &[u32],
        text: Option<&str>,
    ) -> Block {
        Block {
            kind,
            source: SourceSpan {
                start: source.0,
                end: source.1,
            },
            parent: parent.map(BlockId),
            children: children.iter().copied().map(BlockId).collect(),
            text: text.map(|text| LogicalText {
                text: text.to_owned(),
                segments: Vec::new(),
                inlines: Vec::new(),
                origin: source.0,
            }),
        }
    }

    fn nested_file() -> ParsedFile {
        let source_text = "# 題\n\n> - 項\n";
        let list = BlockKind::List {
            ordered: false,
            tight: true,
        };
        ParsedFile {
            path: "本文/010.md".to_owned(),
            source_text: source_text.to_owned(),
            blocks: vec![
                block(
                    BlockKind::Heading { level: 1, id: None },
                    (0, 6),
                    None,
                    &[],
                    Some("題"),
                ),
                block(BlockKind::BlockQuote, (7, 15), None, &[2], None),
                block(list, (9, 15), Some(1), &[3], None),
                block(
                    BlockKind::ListItem { task: None },
                    (9, 15),
                    Some(2),
                    &[4],
                    None,
                ),
                block(BlockKind::Paragraph, (11, 14), Some(3), &[], Some("項")),
            ],
            roots: vec![BlockId(0), BlockId(1)],
            metadata: None,
            link_definitions: Vec::new(),
            notes: Vec::new(),
            utf8_failure: None,
        }
    }

    fn walk(file: &ParsedFile, id: BlockId, parent: Option<BlockId>, seen: &mut Vec<BlockId>) {
        let block = file.block(id);
        assert_eq!(block.parent, parent);
        seen.push(id);
        for &child in &block.children {
            walk(file, child, Some(id), seen);
        }
    }

    #[test]
    fn walks_a_nested_tree_from_the_roots_in_written_order() {
        let file = nested_file();
        let mut seen = Vec::new();
        for &root in file.roots() {
            walk(&file, root, None, &mut seen);
        }
        assert_eq!(seen, (0..5).map(BlockId).collect::<Vec<_>>());
    }

    #[test]
    fn reaches_a_block_and_its_ancestors_by_id() {
        let file = nested_file();
        let mut names = Vec::new();
        let mut at = Some(BlockId(4));
        while let Some(id) = at {
            names.push(file.block(id).kind.name());
            at = file.block(id).parent;
        }
        assert_eq!(names, ["paragraph", "list-item", "list", "block-quote"]);
        assert_eq!(file.block(BlockId(4)), &file.blocks()[4]);
        let text = file.block(BlockId(4)).text.as_ref().unwrap();
        assert_eq!(text.as_str(), "項");
    }

    #[test]
    fn names_every_block_kind() {
        let image = Image {
            path: ImagePath {
                raw: "a.png".to_owned(),
                resolved: ResolvedImagePath::Relative("a.png".to_owned()),
            },
            alt: String::new(),
            title: None,
        };
        let kinds = [
            BlockKind::Heading { level: 1, id: None },
            BlockKind::Paragraph,
            BlockKind::BlockQuote,
            BlockKind::Alert {
                kind: AlertKind::Note,
            },
            BlockKind::List {
                ordered: true,
                tight: false,
            },
            BlockKind::ListItem { task: Some(true) },
            BlockKind::CodeBlock {
                language: None,
                content: String::new(),
            },
            BlockKind::Table,
            BlockKind::TableRow { header: true },
            BlockKind::TableCell,
            BlockKind::ThematicBreak,
            BlockKind::SceneBreak,
            BlockKind::Figure { image, id: None },
            BlockKind::FigureCaption,
            BlockKind::Footnote {
                label: "a".to_owned(),
            },
            BlockKind::HtmlBlock {
                content: String::new(),
            },
            BlockKind::Metadata,
        ];
        assert_eq!(
            kinds.map(|kind| kind.name()),
            [
                "heading",
                "paragraph",
                "block-quote",
                "alert",
                "list",
                "list-item",
                "code-block",
                "table",
                "table-row",
                "table-cell",
                "thematic-break",
                "scene-break",
                "figure",
                "figure-caption",
                "footnote",
                "html-block",
                "metadata",
            ]
        );
    }

    #[test]
    fn names_every_inline_kind() {
        let image = Image {
            path: ImagePath {
                raw: "https://example.com/a.png".to_owned(),
                resolved: ResolvedImagePath::Url,
            },
            alt: String::new(),
            title: None,
        };
        let kinds = [
            InlineKind::Link {
                destination: String::new(),
                title: None,
            },
            InlineKind::Reference {
                id: "a".to_owned(),
                auto_text: true,
            },
            InlineKind::Code {
                content: String::new(),
            },
            InlineKind::Image(image),
            InlineKind::FootnoteRef {
                label: "a".to_owned(),
                target: None,
            },
            InlineKind::Anchor { id: "a".to_owned() },
            InlineKind::LineBreak,
            InlineKind::RawHtml {
                content: String::new(),
            },
            InlineKind::Attributes {
                scope: AttributeScope::Word,
                entries: Vec::new(),
            },
        ];
        assert_eq!(
            kinds.map(|kind| kind.name()),
            [
                "link",
                "reference",
                "code",
                "image",
                "footnote-ref",
                "anchor",
                "line-break",
                "raw-html",
                "attributes",
            ]
        );
    }

    #[test]
    fn lists_the_instruction_names() {
        assert_eq!(
            INSTRUCTIONS,
            ["class", "ruby", "kenten", "tcy", "nobreak", "index", "abbr"]
        );
    }

    #[test]
    fn lists_the_block_kind_names() {
        assert_eq!(
            BlockKind::NAMES,
            [
                "heading",
                "paragraph",
                "block-quote",
                "alert",
                "list",
                "list-item",
                "code-block",
                "table",
                "table-row",
                "table-cell",
                "thematic-break",
                "scene-break",
                "figure",
                "figure-caption",
                "footnote",
                "html-block",
                "metadata",
            ]
        );
    }
}
