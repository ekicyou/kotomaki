//! 注釈内容の欄の構文木：指示と情報。

use super::{AttributeName, Name};

/// 注釈内容：書いた順に並ぶ属性と引き継ぎ。
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Content {
    /// 属性と引き継ぎ。
    pub items: Vec<ContentItem>,
}

/// 注釈内容の1つ。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ContentItem {
    /// 1つ前の定義の属性を引き継ぐ。
    Inherit,
    /// 指示。
    Instruction {
        /// 指示と値。
        instruction: Instruction,
        /// 付け先のラベル。`None` は一致の全体。
        target: Option<Name>,
    },
    /// 情報。
    Info {
        /// 情報の名前。
        name: AttributeName,
        /// 値。
        value: String,
        /// 付け先のラベル。`None` は一致の全体。
        target: Option<Name>,
    },
    /// 優先度。
    Priority(i32),
}

/// 指示と値。値の `None` は、領域の情報を使うことを表す。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Instruction {
    /// クラスの名前。
    Class(Vec<String>),
    /// グループごとの読み。
    Ruby(Option<Vec<String>>),
    /// 圏点。
    Kenten,
    /// 縦中横。
    Tcy,
    /// 分割の禁止。
    Nobreak,
    /// 索引の読み。
    Index(Option<String>),
    /// 略語の正式な名前。
    Abbr(Option<String>),
}

impl Content {
    /// 指示と付け先のラベルを、書いた順に返す。引き継ぐ属性は含まない。
    pub fn instructions(&self) -> impl Iterator<Item = (&Instruction, Option<&Name>)> {
        self.items.iter().filter_map(|item| match item {
            ContentItem::Instruction {
                instruction,
                target,
            } => Some((instruction, target.as_ref())),
            _ => None,
        })
    }

    /// 情報の名前・値・付け先のラベルを、書いた順に返す。引き継ぐ属性は含まない。
    pub fn info(&self) -> impl Iterator<Item = (&AttributeName, &str, Option<&Name>)> {
        self.items.iter().filter_map(|item| match item {
            ContentItem::Info {
                name,
                value,
                target,
            } => Some((name, value.as_str(), target.as_ref())),
            _ => None,
        })
    }

    /// 優先度。書かれていなければ 0。
    pub fn priority(&self) -> i32 {
        self.items
            .iter()
            .find_map(|item| match item {
                ContentItem::Priority(priority) => Some(*priority),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// 1つ前の定義の属性を引き継ぐか。
    pub fn inherits(&self) -> bool {
        self.items.contains(&ContentItem::Inherit)
    }
}
