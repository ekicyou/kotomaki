//! 小説の設定：1行を1段落にし、場面転換を置く。

use super::Draft;

/// 下線が `-` の Setext 形式の見出しを、段落と区切りに直す。見出しの行の波括弧と画像を段落のものとして読むために、拡張の記法より先に行う。
pub(super) fn demote_dash_headings(_source: &str, _draft: &mut Draft) {}

/// 段落を行で分け、最上位に場面転換を置く。
pub(super) fn arrange(_source: &str, _draft: &mut Draft) {}
