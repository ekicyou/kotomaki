//! マッチの欄の構文木：部品、並び、繰り返し、属性の条件。

use super::{AttributeName, Name};

/// パターン：`|` で区切った、どれか1つを選ぶ枝。書いた順に並ぶ。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pattern {
    /// 枝。
    pub branches: Vec<Sequence>,
}

/// 並び：続けて一致する部品。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Sequence {
    /// 部品。
    pub items: Vec<Item>,
}

/// 並びの中の部品と、それに付けた繰り返しとラベル。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Item {
    /// 部品。
    pub atom: Atom,
    /// 繰り返し。
    pub repeat: Option<Repeat>,
    /// ラベル。繰り返しがあれば、繰り返しの全体を指す。
    pub label: Option<Name>,
}

/// 部品。条件の値にも使う。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Atom {
    /// 固定の文字列。エスケープを解いた文字の並び。
    Text(String),
    /// 正規表現。`/` のあいだに書いたとおりの中身。
    Regex(String),
    /// 定義名の参照。
    Reference {
        /// 参照する定義名。
        name: Name,
        /// 属性の条件。すべてを満たすものに絞る。
        filter: Vec<AttributeTest>,
    },
    /// 括弧でまとめたパターン。
    Group(Box<Pattern>),
    /// 引用＋文脈。文書の中の1か所を指す。
    Quote {
        /// 前の文字列。
        prefix: String,
        /// 引用する文字列。
        exact: String,
        /// 後の文字列。
        suffix: String,
    },
}

/// 繰り返しの回数。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Repeat {
    /// 最小の回数。
    pub min: u32,
    /// 最大の回数。`None` は上限なし。
    pub max: Option<u32>,
}

/// 属性の条件：`[…]` の中の1つ。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct AttributeTest {
    /// 属性の名前。
    pub name: AttributeName,
    /// 等しいとする値。`None` は、その名前の属性があることだけを求める。
    pub value: Option<String>,
}

impl Pattern {
    /// 参照する定義名を、書いた順に渡す。
    pub(super) fn visit_references<'a>(&'a self, visit: &mut impl FnMut(&'a Name)) {
        for item in self.branches.iter().flat_map(|branch| &branch.items) {
            item.atom.visit_references(visit);
        }
    }
}

impl Atom {
    /// 参照する定義名を、書いた順に渡す。
    pub(super) fn visit_references<'a>(&'a self, visit: &mut impl FnMut(&'a Name)) {
        match self {
            Self::Reference { name, .. } => visit(name),
            Self::Group(pattern) => pattern.visit_references(visit),
            Self::Text(_) | Self::Regex(_) | Self::Quote { .. } => {}
        }
    }
}
