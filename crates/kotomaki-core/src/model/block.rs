//! ブロック：本文を組み立てる単位と、その種類。

use super::{BlockId, LogicalText, SourceSpan};

/// 共通モデルのブロック。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// ブロックの種類。
    pub kind: BlockKind,
    /// 記法の記号を含めたソースの範囲。
    pub source: SourceSpan,
    /// このブロックを入れているブロック。
    pub parent: Option<BlockId>,
    /// このブロックに直に入っているブロック。書かれた順。
    pub children: Vec<BlockId>,
    /// 文字を持つブロックの論理テキスト。
    pub text: Option<LogicalText>,
}

/// ブロックの種類。
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    /// 見出し。
    Heading {
        /// 見出しのレベル。
        level: u8,
        /// 見出しに書いた固定ID。
        id: Option<FixedId>,
    },
    /// 段落。
    Paragraph,
    /// 引用。
    BlockQuote,
    /// 注記。
    Alert {
        /// 注記の種類。
        kind: AlertKind,
    },
    /// リスト。
    List {
        /// 番号つきかどうか。
        ordered: bool,
        /// 項目のあいだを詰めて書いたかどうか。
        tight: bool,
    },
    /// リストの項目。
    ListItem {
        /// チェックの記号があれば、印が付いているかどうか。
        task: Option<bool>,
    },
    /// コードブロック。
    CodeBlock {
        /// 書いてある言語の名前。
        language: Option<String>,
        /// コードの中身。
        content: String,
    },
    /// 表。
    Table,
    /// 表の行。
    TableRow {
        /// 見出しの行かどうか。
        header: bool,
    },
    /// 表のセル。
    TableCell,
    /// 区切り。
    ThematicBreak,
    /// 場面転換。
    SceneBreak,
    /// 図。
    Figure {
        /// 図の画像。
        image: Image,
        /// 図に書いた固定ID。
        id: Option<FixedId>,
    },
    /// 図のキャプション。
    FigureCaption,
    /// 脚注。
    Footnote {
        /// 参照と結びつける名前。
        label: String,
    },
    /// 生の HTML のブロック。
    HtmlBlock {
        /// HTML の中身。
        content: String,
    },
    /// 文書のメタデータ。
    Metadata,
}

impl BlockKind {
    /// 種類ごとに決まった英語の名前。
    pub fn name(&self) -> &'static str {
        match self {
            Self::Heading { .. } => "heading",
            Self::Paragraph => "paragraph",
            Self::BlockQuote => "block-quote",
            Self::Alert { .. } => "alert",
            Self::List { .. } => "list",
            Self::ListItem { .. } => "list-item",
            Self::CodeBlock { .. } => "code-block",
            Self::Table => "table",
            Self::TableRow { .. } => "table-row",
            Self::TableCell => "table-cell",
            Self::ThematicBreak => "thematic-break",
            Self::SceneBreak => "scene-break",
            Self::Figure { .. } => "figure",
            Self::FigureCaption => "figure-caption",
            Self::Footnote { .. } => "footnote",
            Self::HtmlBlock { .. } => "html-block",
            Self::Metadata => "metadata",
        }
    }
}

/// 注記の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    /// 補足。
    Note,
    /// こつ。
    Tip,
    /// 重要。
    Important,
    /// 警告。
    Warning,
    /// 注意。
    Caution,
}

/// 書いたとおりの固定ID と、その位置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedId {
    /// 書いたとおりの ID。
    pub value: String,
    /// ID のソースの範囲。
    pub source: SourceSpan,
}

/// 画像。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// 画像のパス。
    pub path: ImagePath,
    /// 代替テキスト。
    pub alt: String,
    /// 書いてあれば、画像の題。
    pub title: Option<String>,
}

/// 画像のパス。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePath {
    /// ソースに書いたとおりの文字列。Markdown のエスケープと文字参照は展開し、`%XX` は復号しない。
    pub raw: String,
    /// 解決した結果。
    pub resolved: ResolvedImagePath,
}

/// 画像のパスを解決した結果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedImagePath {
    /// プロジェクトの根からの `/` 区切りの相対パス。根の外は `../` で始まる。
    Relative(String),
    /// URL。
    Url,
    /// 絶対パス。
    Absolute,
}
