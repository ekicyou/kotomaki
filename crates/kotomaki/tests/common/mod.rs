//! 実行ファイルのテストで使う、一時フォルダのプロジェクト。

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

/// パスと中身の組から、一時フォルダの中の `作品` をプロジェクトの根として作る。
pub fn project(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("作品");
    for (path, content) in files {
        let mut real = root.clone();
        for name in path.split('/') {
            if name == ".." {
                real.pop();
            } else {
                real.push(name);
            }
        }
        fs::create_dir_all(real.parent().unwrap()).unwrap();
        fs::write(real, content).unwrap();
    }
    (temp, root)
}
