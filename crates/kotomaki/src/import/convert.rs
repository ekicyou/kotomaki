//! 本文の行から、段落と指定と報告を作る。

use serde::Serialize;

/// 注記を扱い方ごとに数えた数。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct Counts {
    pub(crate) converted: usize,
    pub(crate) kept_as_info: usize,
    pub(crate) reported_only: usize,
}
