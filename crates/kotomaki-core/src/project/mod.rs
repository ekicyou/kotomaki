//! プロジェクトの構成：根の判定、設定、本文のファイルの列挙、注釈と CSS の継承。

mod codes;
mod config;
mod edition_layers;
mod inherit;
mod locate;
mod names;
mod scan;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::report::{ProjectPath, Report, sort_reports};
use config::CONFIG_FILE;
use names::RULES_FILE;
use scan::Listing;

pub use config::{Config, EditionSetting, LayerSetting, ReadingMode};
pub use edition_layers::{EditionLayers, ResolveError};
pub use inherit::{Inheritance, Layer, LayerOrigin};
pub use locate::{LocateError, Location, locate};
pub use scan::Exclusion;

/// 開いたプロジェクト：設定、本文のファイルの並び、報告。
///
/// 開いた後のファイルの追加と削除は、本文の並びと報告に反映しない。
pub struct Project {
    root: PathBuf,
    config: Config,
    listing: Listing,
}

/// プロジェクトを開けない理由。
#[derive(Debug)]
pub enum OpenError {
    /// `kotomaki.toml` を読めない。
    Unreadable(io::Error),
    /// `kotomaki.toml` に誤りがある。警告も含む、設定の報告のすべて。
    Config(Vec<Report>),
}

impl Project {
    /// 設定を読み、本文のファイルを列挙する。`root` は、`locate` が返したフォルダ。
    pub fn open(root: &Path) -> Result<Project, OpenError> {
        let bytes = fs::read(root.join(CONFIG_FILE)).map_err(OpenError::Unreadable)?;
        let (config, warnings) = config::parse(&bytes).map_err(OpenError::Config)?;
        let mut listing = scan::scan(&mut |folder| scan::read_folder(&real_path(root, folder)));
        listing.reports.extend(warnings);
        sort_reports(&mut listing.reports);
        Ok(Project {
            root: root.to_owned(),
            config,
            listing,
        })
    }

    /// 根のフォルダ。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `kotomaki.toml` の設定。
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// 本文のファイル。文書の中の順。
    pub fn text_files(&self) -> &[ProjectPath] {
        &self.listing.text_files
    }

    /// 設定と列挙で見つかった報告。出力の設定のパスの報告は含まない。
    pub fn reports(&self) -> &[Report] {
        &self.listing.reports
    }

    /// 列挙で見つかった `_kotomaki.rules`。パスの順。本文のファイルがないフォルダのものも含む。
    pub fn inherited_rules(&self) -> impl Iterator<Item = &ProjectPath> {
        let inherited = self.listing.inherited.iter();
        inherited.filter(|path| path.file_name() == Some(RULES_FILE))
    }

    /// `folder` からの相対パスが指すファイルを探し、根からのパスを返す。根の外のファイルも指せる。
    ///
    /// `folder` は、列挙かこの関数で見つかったファイルのフォルダ。途中のリンクはたどらない。
    pub fn resolve_file(
        &self,
        folder: &ProjectPath,
        relative: &str,
    ) -> Result<ProjectPath, ResolveError> {
        edition_layers::resolve_file(&self.root, folder, relative)
    }

    /// 相対パスを、OS に渡せるパスに直す。
    pub fn real_path(&self, path: &ProjectPath) -> PathBuf {
        real_path(&self.root, path)
    }

    /// 対象の中にある本文のファイル。対象が本文に含まれなければ、その理由。
    ///
    /// 根か対象そのものを読めないときは、本文に含まれないのではなく、空の並びになる。
    pub fn select(&self, target: &ProjectPath) -> Result<Vec<&ProjectPath>, Exclusion> {
        self.listing.select(target)
    }

    /// 出力の設定のパスを確かめる。見つからない層は `None` にし、報告に入れる。
    pub fn edition_layers(&self, setting: &EditionSetting) -> (EditionLayers, Vec<Report>) {
        edition_layers::check_layers(&self.root, setting)
    }

    /// 本文のファイル1つに効く注釈と CSS。
    ///
    /// `stops` は、継承しない指定が書かれた `_kotomaki.rules` の集合。本文に最も近い指定より前にある、
    /// フォルダの継承の注釈を除く。CSS と出力の設定の層は変えない。
    pub fn inheritance(
        &self,
        file: &ProjectPath,
        edition: Option<&EditionLayers>,
        stops: &BTreeSet<ProjectPath>,
    ) -> Inheritance {
        inherit::inheritance(&self.listing.inherited, file, edition, stops)
    }
}

/// 根からの相対パスを、OS に渡すパスに直す。`root` は、リンクと `..` を含まない絶対パス。
///
/// `\\?\` で始まる Windows のパスでは、OS が `/` と `..` を解釈しないので、要素ごとに組み立てる。
/// ファイルシステムの一番上より上に出る `..` は、OS と同じく一番上にとどまる。
fn real_path(root: &Path, path: &ProjectPath) -> PathBuf {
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
