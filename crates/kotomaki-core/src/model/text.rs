//! 論理テキスト：ブロックの文字と、ソースの位置との対応を持つ区間の表。

use super::{Inline, SourceSpan, TextSpan};

/// インラインコードを置き換える記号。
pub const CODE_PLACEHOLDER: char = '\u{FFFC}';

/// 1つのブロックの論理テキスト。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogicalText {
    pub(crate) text: String,
    pub(crate) segments: Vec<Segment>,
    pub(crate) inlines: Vec<Inline>,
}

impl LogicalText {
    /// 論理テキストの文字列。
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// 位置の表の区間の列。論理テキストの順。
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// インライン要素の列。範囲の始めの昇順、同じなら終わりの降順。
    pub fn inlines(&self) -> &[Inline] {
        &self.inlines
    }
}

/// 位置の表の1つの区間。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Segment {
    /// 論理テキストの範囲。
    pub logical: TextSpan,
    /// もとになったソースの範囲。
    pub source: SourceSpan,
    /// 区間の種類。
    pub kind: SegmentKind,
}

/// 区間の文字とソースの文字の関係。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SegmentKind {
    /// ソースと同じバイト列。
    Verbatim,
    /// ソースの文字列を別の文字に置き換えた。
    Replaced,
    /// ソースの改行から作った文字。
    Inserted,
}
