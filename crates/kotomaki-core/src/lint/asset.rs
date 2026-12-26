//! 画像の確認：画像のファイルがあるかどうかを尋ねる口。

/// 画像のファイルがあるかどうかを答える。
pub trait AssetLookup {
    /// `path` は、プロジェクトの根からの `/` 区切りの相対パス。
    fn lookup(&self, path: &str) -> AssetStatus;
}

/// 画像のファイルがあるかどうか。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AssetStatus {
    /// ある。
    Found,
    /// 無い。
    Missing,
}
