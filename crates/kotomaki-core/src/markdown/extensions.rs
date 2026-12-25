//! 拡張の記法：波括弧の記法、対応する本文のない脚注の参照、裸の URL を読み、脚注の参照を本文に結びつける。

use super::Draft;
use crate::model::Block;

/// 下書きの断片の列の上で、拡張の記法を読む。
pub(super) fn read(_source: &str, _draft: &mut Draft) {}

/// 脚注の参照を、同じファイルの脚注のブロックに結びつける。
pub(super) fn bind_footnotes(_blocks: &mut [Block]) {}
