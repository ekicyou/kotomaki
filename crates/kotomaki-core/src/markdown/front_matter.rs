//! front matter：ファイルの先頭の YAML を、文書のメタデータにする。

// 使い始めるまで、cargo の未使用の依存の警告を止める。
use saphyr as _;

use super::Draft;

/// ソースの start から始まる front matter を下書きに入れ、その後ろの本文が始まる位置を返す。なければ start を返す。
pub(super) fn read(_source: &str, start: usize, _draft: &mut Draft) -> usize {
    start
}
