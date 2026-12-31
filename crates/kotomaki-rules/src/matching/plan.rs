//! 定義を評価する順と、未評価の定義を決める。

use crate::model::{Condition, Name};
use crate::overlay::EntryId;

/// 未評価の定義。
#[derive(Clone, PartialEq, Debug)]
pub struct Unevaluated {
    /// 未評価の定義。
    pub entry: EntryId,
    /// もとの原因を持つ定義。自分のこともある。
    pub origin: EntryId,
    /// もとの原因。
    pub causes: Vec<Cause>,
}

/// 評価できない原因。
#[derive(Clone, PartialEq, Debug)]
pub enum Cause {
    /// まだ評価できない条件。`fold=variant`、`start=bunsetsu`、`scope` など。
    Condition(Condition),
    /// 引用＋文脈。
    Quote,
    /// 中身のない組み込みの名前への参照。
    BuiltinWithoutBody(Name),
    /// 文の区切りを使う定義の循環。
    SentenceCycle,
    /// 大きさの上限を超える正規表現。
    RegexTooLarge(String),
    /// 文の区切りに使う定義に、誤りがある。
    InvalidDefinition,
}
