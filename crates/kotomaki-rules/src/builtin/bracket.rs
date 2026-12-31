//! 括弧の組を求める処理と、本文のブロックを返す処理。

use kotomaki_core::model::{BlockRef, Document};

use super::NativeMatch;
use crate::normalize::UnitText;

/// 括弧の組の範囲。
pub(super) fn bracket(_: &Document, _: BlockRef, _: &UnitText<'_>) -> Vec<NativeMatch> {
    Vec::new()
}

/// ブロックの全体の範囲。
pub(super) fn body_block(_: &Document, _: BlockRef, _: &UnitText<'_>) -> Vec<NativeMatch> {
    Vec::new()
}
