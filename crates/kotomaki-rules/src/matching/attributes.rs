//! 引き継ぎを含む属性の一覧と、属性の条件。

use kotomaki_core::model::TextSpan;

use crate::model::{AttributeName, Instruction, Name};
use crate::overlay::EntryId;

/// 領域に付く属性。
#[derive(Clone, PartialEq, Debug)]
pub struct Attribute<'a> {
    /// 属性の中身。
    pub value: AttributeValue<'a>,
    /// 属性に書かれたラベル。なければ、一致の全体に付く属性である。
    pub label: Option<&'a Name>,
    /// 属性を付ける範囲。
    pub range: TextSpan,
    /// この属性が書かれている定義。引き継いだ属性では、前の定義になる。
    pub written_in: EntryId,
}

/// 属性の中身。指示の値の `None` は、値を省いたことを表す。
#[derive(Clone, PartialEq, Debug)]
pub enum AttributeValue<'a> {
    /// 指示。
    Instruction(&'a Instruction),
    /// 情報の名前と値。
    Info {
        /// 情報の名前。
        name: &'a AttributeName,
        /// 書かれた値。
        value: &'a str,
    },
}
