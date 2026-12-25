//! プロジェクトの構成：根の判定、設定、本文のファイルの列挙、注釈と CSS の継承。

mod codes;
mod config;
mod edition_layers;
mod inherit;
mod locate;
mod names;
mod scan;

use std::path::{Path, PathBuf};

use crate::report::ProjectPath;

pub use config::{Config, EditionSetting, LayerSetting, ReadingMode};
pub use edition_layers::EditionLayers;
pub use inherit::{Inheritance, Layer, LayerOrigin};
pub use locate::{LocateError, Location, locate};
pub use scan::Exclusion;

/// 根からの相対パスを、OS に渡すパスに直す。`root` は、リンクと `..` を含まない絶対パス。
///
/// `\\?\` で始まる Windows のパスでは、OS が `/` と `..` を解釈しないので、要素ごとに組み立てる。
/// ファイルシステムの一番上より上に出る `..` は、OS と同じく一番上にとどまる。
pub(crate) fn real_path(root: &Path, path: &ProjectPath) -> PathBuf {
    let mut real = root.to_owned();
    for element in path.as_str().split('/') {
        match element {
            "." => {}
            ".." => {
                real.pop();
            }
            name => real.push(name),
        }
    }
    real
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn real_path_is_built_from_elements() {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let top = base.ancestors().last().unwrap();
        let root = base.join("棚").join("作品");
        let above_the_top = "../".repeat(base.components().count() + 5);

        for (path, expected) in [
            (".", root.clone()),
            ("010.md", root.join("010.md")),
            ("本文/010.md", root.join("本文").join("010.md")),
            ("..", base.join("棚")),
            (
                "../共通/文庫.css",
                base.join("棚").join("共通").join("文庫.css"),
            ),
            ("../../文庫.css", base.join("文庫.css")),
            (&above_the_top, top.to_owned()),
            (&format!("{above_the_top}文庫.css"), top.join("文庫.css")),
        ] {
            let real = real_path(&root, &ProjectPath::new(path));
            assert_eq!(real.as_os_str(), expected.as_os_str(), "{path}");
        }
    }

    #[test]
    fn files_open_through_the_real_path() {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        let root = base.join("作品");
        fs::create_dir_all(root.join("010_序章")).unwrap();
        fs::create_dir(base.join("共通")).unwrap();
        fs::write(root.join("010_序章").join("か\u{3099}.md"), "本文").unwrap();
        fs::write(base.join("共通").join("文庫.css"), "共通の CSS").unwrap();

        for (path, content) in [
            ("010_序章/か\u{3099}.md", "本文"),
            ("../共通/文庫.css", "共通の CSS"),
        ] {
            let real = real_path(&root, &ProjectPath::new(path));
            assert_eq!(fs::read_to_string(real).unwrap(), content, "{path}");
        }
    }
}
