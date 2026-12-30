//! 注釈ファイルを行ごとに読み、構文木と報告を返す。

use std::ops::Range;

use crate::codes::RuleCode;

mod content;
mod cursor;
mod directive;
mod lexer;
mod matching;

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
