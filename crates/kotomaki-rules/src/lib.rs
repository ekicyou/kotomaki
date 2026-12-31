//! 言巻（kotomaki）の注釈ルールの文法を受け持ち、読み取り・重ね合わせ・書き出しをする。

pub mod builtin;
pub mod codes;
pub mod matching;
pub mod model;
mod normalize;
pub mod overlay;
pub mod regex_scope;
mod render;
pub mod ruleset;
pub mod source;
pub mod syntax;
pub mod writer;
