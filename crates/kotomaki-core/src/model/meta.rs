//! 文書のメタデータ：front matter に書いたキーと値。

use super::SourceSpan;

/// 文書のメタデータ。
#[derive(Clone, Debug, PartialEq)]
pub struct Metadata {
    /// キーと値の組。書かれた順。
    pub entries: Vec<(String, MetaValue)>,
    /// メタデータのソースの範囲。
    pub source: SourceSpan,
}

/// メタデータの値。
#[derive(Clone, Debug, PartialEq)]
pub enum MetaValue {
    /// 値がない。
    Null,
    /// 真偽値。
    Bool(bool),
    /// 整数。
    Integer(i64),
    /// 小数。
    Float(f64),
    /// 文字列。
    String(String),
    /// 値の並び。
    Sequence(Vec<MetaValue>),
    /// キーと値の表。書かれた順。
    Mapping(Vec<(String, MetaValue)>),
}
