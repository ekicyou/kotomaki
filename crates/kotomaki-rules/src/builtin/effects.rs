//! 値の決定で使う組み込みの定義の、Rust で評価する処理。

use super::Native;

/// 名前に対応する処理。
pub(super) fn native(_name: &str) -> Option<Native> {
    None
}
