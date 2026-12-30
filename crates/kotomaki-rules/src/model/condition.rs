//! 条件の欄の構文木と、条件のキーの表。

use super::{Atom, AttributeTest, Name};

/// 条件：定義の一致の全体に付く `キー=値`。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Condition {
    /// 同じとみなす文字の違い。
    Fold(Fold),
    /// 英数字だけの文字列の、前後の扱い。
    Boundary(Boundary),
    /// 部品の一致の中にある。
    In(Atom),
    /// 部品の一致の中にない。
    NotIn(Atom),
    /// 部品の一致を含む。
    Has(Atom),
    /// 部品の一致を含まない。
    NotHas(Atom),
    /// 同じブロックの中で、部品の一致より前にある。
    Before(Atom),
    /// 同じブロックの中で、部品の一致より前にない。
    NotBefore(Atom),
    /// 同じブロックの中で、部品の一致より後にある。
    After(Atom),
    /// 同じブロックの中で、部品の一致より後にない。
    NotAfter(Atom),
    /// すぐ前に部品の一致があれば除く。
    NotPrecededBy(Atom),
    /// すぐ後に部品の一致があれば除く。
    NotFollowedBy(Atom),
    /// 一致の始まりの位置。
    Start(StartEdge),
    /// 一致の終わりの位置。
    End(EndEdge),
    /// 一致の長さ（文字数）。
    Length(NumberRange),
    /// 一致を中に持つブロックの種類。`BlockKind::NAMES` の要素。
    Block(&'static str),
    /// 見出しのレベル。
    Level(u8),
    /// 一致を中に持つブロックの固定ID。
    Anchor(String),
    /// 文書のメタデータの条件。
    Meta(Vec<AttributeTest>),
    /// 数える範囲。
    Scope(Scope),
    /// 範囲の中で何回目の一致か。
    Nth(Nth),
    /// 範囲の中での出現数。
    Count(NumberRange),
    /// 1つ前の出現からの間隔（文字数）。
    Interval(NumberRange),
    /// 一致のあるブロックが、範囲の中で何番目か。
    BlockNth(Nth),
    /// 一致のまとめ方。
    Group(GroupKind),
    /// 期待する一致。
    Expect(Expectation),
    /// 引用＋文脈で選んだ1か所で、その定義を一致したものとして扱う。
    Force(Name),
    /// 引用＋文脈で選んだ1か所で、その定義を一致しなかったものとして扱う。
    Suppress(Name),
}

impl Condition {
    /// 注釈ファイルに書くキー。
    pub(crate) fn key(&self) -> &'static str {
        match self {
            Self::Fold(_) => "fold",
            Self::Boundary(_) => "boundary",
            Self::In(_) => "in",
            Self::NotIn(_) => "not-in",
            Self::Has(_) => "has",
            Self::NotHas(_) => "not-has",
            Self::Before(_) => "before",
            Self::NotBefore(_) => "not-before",
            Self::After(_) => "after",
            Self::NotAfter(_) => "not-after",
            Self::NotPrecededBy(_) => "not-preceded-by",
            Self::NotFollowedBy(_) => "not-followed-by",
            Self::Start(_) => "start",
            Self::End(_) => "end",
            Self::Length(_) => "length",
            Self::Block(_) => "block",
            Self::Level(_) => "level",
            Self::Anchor(_) => "anchor",
            Self::Meta(_) => "meta",
            Self::Scope(_) => "scope",
            Self::Nth(_) => "nth",
            Self::Count(_) => "count",
            Self::Interval(_) => "interval",
            Self::BlockNth(_) => "block-nth",
            Self::Group(_) => "group",
            Self::Expect(_) => "expect",
            Self::Force(_) => "force",
            Self::Suppress(_) => "suppress",
        }
    }

    /// 値に書いた部品。
    pub(super) fn atom(&self) -> Option<&Atom> {
        match self {
            Self::In(atom)
            | Self::NotIn(atom)
            | Self::Has(atom)
            | Self::NotHas(atom)
            | Self::Before(atom)
            | Self::NotBefore(atom)
            | Self::After(atom)
            | Self::NotAfter(atom)
            | Self::NotPrecededBy(atom)
            | Self::NotFollowedBy(atom) => Some(atom),
            Self::Fold(_)
            | Self::Boundary(_)
            | Self::Start(_)
            | Self::End(_)
            | Self::Length(_)
            | Self::Block(_)
            | Self::Level(_)
            | Self::Anchor(_)
            | Self::Meta(_)
            | Self::Scope(_)
            | Self::Nth(_)
            | Self::Count(_)
            | Self::Interval(_)
            | Self::BlockNth(_)
            | Self::Group(_)
            | Self::Expect(_)
            | Self::Force(_)
            | Self::Suppress(_) => None,
        }
    }
}

// 値の語の一覧と as_str() を同じ表から作り、値を足したときに一覧から漏れないようにする。
macro_rules! word_values {
    ($(
        $(#[$doc:meta])*
        $name:ident { $($(#[$value_doc:meta])* $value:ident => $word:literal,)+ }
    )+) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum $name { $($(#[$value_doc])* $value,)+ }

        impl $name {
            /// 注釈ファイルに書く語と値の組のすべて。
            pub(crate) const WORDS: &'static [(&'static str, Self)] =
                &[$(($word, Self::$value)),+];

            /// 注釈ファイルに書く語。
            pub(crate) fn as_str(self) -> &'static str {
                match self {
                    $(Self::$value => $word,)+
                }
            }
        }
    )+};
}

word_values! {
    /// `fold` の値：同じとみなす文字の違い。
    Fold {
        /// 英字の大文字と小文字。
        Case => "case",
        /// ひらがなとカタカナ。
        Kana => "kana",
        /// 長音の揺れ。
        LongVowel => "long-vowel",
        /// 異体字。
        Variant => "variant",
    }

    /// `boundary` の値：英数字だけの文字列の、前後の扱い。
    Boundary {
        /// 前後が英数字でも一致させる。
        None => "none",
    }

    /// `start` の値：一致の始まりの位置。
    StartEdge {
        /// 段落の先頭。
        Paragraph => "paragraph",
        /// 文の先頭。
        Sentence => "sentence",
        /// 文節の境界。
        Bunsetsu => "bunsetsu",
    }

    /// `end` の値：一致の終わりの位置。
    EndEdge {
        /// 段落の末尾。
        Paragraph => "paragraph",
        /// 文の末尾。
        Sentence => "sentence",
    }

    /// `scope` の値：数える範囲。
    Scope {
        /// 文書。
        Document => "document",
        /// 部。
        Part => "part",
        /// 章。
        Chapter => "chapter",
        /// 節。
        Section => "section",
        /// 場面。
        Scene => "scene",
    }

    /// `group` の値：一致のまとめ方。
    GroupKind {
        /// 1つの用語としてまとめて数える。
        Term => "term",
    }

    /// `expect` の値：期待する一致。
    Expectation {
        /// 一致が1つもないときに報告させる。
        Match => "match",
    }
}

/// 何回目か、何番目か。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Nth {
    /// `N`：N 回目。
    Exactly(u32),
    /// `N..`：N 回目以降。
    From(u32),
    /// `last`：最後。
    Last,
}

/// 両端を含む数の範囲。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct NumberRange {
    /// 最小。`None` は下限なし。
    pub min: Option<u32>,
    /// 最大。`None` は上限なし。
    pub max: Option<u32>,
}
