//! 言巻（kotomaki）の注釈ルールの文法を受け持ち、読み取り・重ね合わせ・書き出しをする。

pub mod codes;
pub mod model;
pub mod overlay;
pub mod regex_scope;
mod render;
pub mod ruleset;
pub mod source;
pub mod syntax;
pub mod writer;
