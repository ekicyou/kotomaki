//! インライン要素：論理テキストの中の1か所に結びつくものと、本文に書いた属性。

use super::{BlockId, Image, SourceSpan, TextSpan};

/// インライン要素。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inline {
    /// 論理テキストの範囲。幅のないものもある。
    pub range: TextSpan,
    /// 記法の記号を含めたソースの範囲。
    pub source: SourceSpan,
    /// インライン要素の種類。
    pub kind: InlineKind,
}

/// インライン要素の種類。
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineKind {
    /// リンク。
    Link {
        /// リンク先。
        destination: String,
        /// 書いてあれば、リンクの題。
        title: Option<String>,
    },
    /// 文書の中の ID を指す参照。
    Reference {
        /// 指す ID。
        id: String,
        /// 文字列を書かず、組むときに作るかどうか。
        auto_text: bool,
    },
    /// インラインコード。
    Code {
        /// コードの中身。
        content: String,
    },
    /// 文の中の画像。
    Image(Image),
    /// 脚注の参照。
    FootnoteRef {
        /// 脚注と結びつける名前。
        label: String,
        /// 結びつく脚注のブロック。同じファイルになければ `None`。
        target: Option<BlockId>,
    },
    /// 明示したアンカー。
    Anchor {
        /// アンカーの ID。
        id: String,
    },
    /// 段落の中の改行。
    LineBreak,
    /// 生の HTML のタグ。
    RawHtml {
        /// HTML の中身。
        content: String,
    },
    /// 本文に書いた属性。
    Attributes {
        /// 属性が効く範囲。
        scope: AttributeScope,
        /// 名前と値の組。書かれた順。
        entries: Vec<Attribute>,
    },
}

impl InlineKind {
    /// 種類ごとに決まった英語の名前。
    pub fn name(&self) -> &'static str {
        match self {
            Self::Link { .. } => "link",
            Self::Reference { .. } => "reference",
            Self::Code { .. } => "code",
            Self::Image(_) => "image",
            Self::FootnoteRef { .. } => "footnote-ref",
            Self::Anchor { .. } => "anchor",
            Self::LineBreak => "line-break",
            Self::RawHtml { .. } => "raw-html",
            Self::Attributes { .. } => "attributes",
        }
    }
}

/// 属性が効く範囲。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AttributeScope {
    /// 語の宣言。
    Word,
    /// その箇所だけ。
    Place,
}

/// 本文に書いた属性の1つの組。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute {
    /// 属性の名前。
    pub name: String,
    /// 属性の値。
    pub value: String,
    /// `名前=値` のソースの範囲。
    pub source: SourceSpan,
}
