//! 注釈ファイルを行ごとに読み、構文木と報告を返す。

use std::ops::Range;

use crate::codes::RuleCode;

mod content;
mod cursor;
mod directive;
mod lexer;
mod matching;

/// 取り込みの指定の行。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IncludeLine {
    /// エスケープを解いたパス。書いたとおりで、形は確かめていない。
    pub path: String,
    /// パスの文字列の、行の中のバイトの範囲。両端の `"` を含む。
    pub path_range: Range<usize>,
}

/// 1行の中の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LineProblem {
    /// 報告の種類。
    pub code: RuleCode,
    /// 行の中のバイトの範囲。
    pub range: Range<usize>,
    /// 何が誤りかと、書ける形。
    pub message: String,
}
