//! 画像の確認：画像のファイルがあるかどうかを尋ねる口と、フォルダを読んで答える実装。

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::{self, FileType};
use std::io;
use std::path::{Path, PathBuf};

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

/// ファイルシステムを読んで答える AssetLookup。
///
/// フォルダの中の名前と1文字も違わないファイルだけを「ある」とする。大文字と小文字も、Unicode の正規化の形も区別する。
/// 次のものは「無い」とする。
///
/// - 根の外に出るパスと、`.`・`..`・空の要素が残っているパス
/// - `\` を含むパスと、`c:` のようなドライブで始まるパス
/// - フォルダ、読めないフォルダの中のファイル、根より下のシンボリックリンクとジャンクション、それを通るパス
///
/// フォルダは1回だけ読み、結果を覚える。後で変わったファイルを調べるときは、作り直す。
#[derive(Debug)]
pub struct FsAssetLookup {
    root: PathBuf,
    /// 読んだフォルダの中身。キーは根からのパスで、根は空、ほかは `/` で終わる。
    folders: RefCell<BTreeMap<String, Entries>>,
}

/// フォルダの中の名前と種類。リンクの種類は、リンク先ではなくリンクとする。
type Entries = BTreeMap<String, FileType>;

impl FsAssetLookup {
    /// `root` は、プロジェクトの根のフォルダ。
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            folders: RefCell::default(),
        }
    }

    /// 前のフォルダの中にあった名前だけをたどるので、`path` に何が書いてあっても根の外を読まない。
    fn is_file(&self, path: &str) -> bool {
        // この2つは、OS によって名前にも場所の指定にもなる。
        if path.contains('\\') || starts_with_drive(path) {
            return false;
        }
        let mut start = 0;
        while let Some(length) = path[start..].find('/') {
            let end = start + length;
            let kind = self.kind(&path[..start], &path[start..end]);
            if !kind.is_some_and(|kind| kind.is_dir()) {
                return false;
            }
            start = end + 1;
        }
        self.kind(&path[..start], &path[start..])
            .is_some_and(|kind| kind.is_file())
    }

    fn kind(&self, folder: &str, name: &str) -> Option<FileType> {
        let mut folders = self.folders.borrow_mut();
        if let Some(entries) = folders.get(folder) {
            return entries.get(name).copied();
        }
        let mut real = self.root.clone();
        real.extend(folder.split_terminator('/'));
        let entries = read_entries(&real).unwrap_or_default();
        let kind = entries.get(name).copied();
        folders.insert(folder.to_owned(), entries);
        kind
    }
}

impl AssetLookup for FsAssetLookup {
    fn lookup(&self, path: &str) -> AssetStatus {
        if self.is_file(path) {
            AssetStatus::Found
        } else {
            AssetStatus::Missing
        }
    }
}

fn starts_with_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
}

/// Unicode の文字列にできない名前は、本文に書けないので除く。
fn read_entries(folder: &Path) -> io::Result<Entries> {
    let mut entries = Entries::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if let Ok(name) = entry.file_name().into_string() {
            entries.insert(name, entry.file_type()?);
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    /// 一時フォルダの中の `根` を、プロジェクトの根とする。パスは一時フォルダから数える。
    fn assets(files: &[&str]) -> (TempDir, FsAssetLookup) {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("根")).unwrap();
        for file in files {
            write(&temp.path().join(file));
        }
        let assets = FsAssetLookup::new(temp.path().join("根"));
        (temp, assets)
    }

    fn write(file: &Path) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }

    #[track_caller]
    fn assert_found(assets: &FsAssetLookup, path: &str) {
        assert_eq!(assets.lookup(path), AssetStatus::Found, "{path:?}");
    }

    #[track_caller]
    fn assert_missing(assets: &FsAssetLookup, paths: &[&str]) {
        for path in paths {
            assert_eq!(assets.lookup(path), AssetStatus::Missing, "{path:?}");
        }
    }

    #[test]
    fn finds_a_file_only_by_its_exact_name() {
        let (_temp, assets) = assets(&["根/a.png", "根/本文/Img/図 1.png"]);
        assert_found(&assets, "a.png");
        assert_found(&assets, "本文/Img/図 1.png");
        assert_missing(
            &assets,
            &[
                "a.PNG",
                "A.png",
                "a.pn",
                "a.png ",
                "a.png?x",
                "a.png#x",
                "本文/img/図 1.png",
                "本文/Img/図1.png",
                "無い/a.png",
            ],
        );
    }

    #[test]
    fn different_unicode_forms_are_different_names() {
        let (_temp, assets) = assets(&["根/\u{304c}.png"]);
        assert_found(&assets, "\u{304c}.png");
        assert_missing(&assets, &["\u{304b}\u{3099}.png"]);
    }

    #[test]
    fn a_folder_is_not_an_image_and_a_file_is_not_a_folder() {
        let (_temp, assets) = assets(&["根/img.png/a.png"]);
        assert_found(&assets, "img.png/a.png");
        assert_missing(&assets, &["", "img.png", "img.png/", "img.png/a.png/a.png"]);
    }

    #[test]
    fn never_looks_outside_the_root() {
        let (temp, assets) = assets(&["外.png", "根/a.png", "根/img/b.png"]);
        let outside = temp.path().join("外.png");
        let inside = temp.path().join("根/a.png");
        assert_missing(
            &assets,
            &[
                "../外.png",
                "img/../../外.png",
                "../根/a.png",
                outside.to_str().unwrap(),
                inside.to_str().unwrap(),
                "/",
                "//a.png",
                "..",
            ],
        );
    }

    #[test]
    fn a_path_that_is_not_in_its_plain_form_is_missing() {
        let (_temp, assets) = assets(&["根/a.png", "根/img/b.png"]);
        assert_missing(
            &assets,
            &[
                "./a.png",
                "img/../a.png",
                "img//b.png",
                "img\\b.png",
                "a.png\0",
                "\0",
                "a.png::$DATA",
            ],
        );
    }

    #[test]
    fn a_folder_that_cannot_be_read_has_no_images() {
        let (temp, assets) = assets(&["根/a.png"]);
        fs::remove_dir_all(temp.path()).unwrap();
        assert_missing(&assets, &["a.png", "img/a.png"]);
    }

    #[test]
    fn a_folder_is_read_only_once() {
        let (temp, assets) = assets(&["根/img/a.png"]);
        assert_found(&assets, "img/a.png");
        assert_missing(&assets, &["img/b.png"]);
        write(&temp.path().join("根/img/b.png"));
        fs::remove_file(temp.path().join("根/img/a.png")).unwrap();
        assert_found(&assets, "img/a.png");
        assert_missing(&assets, &["img/b.png"]);
    }

    #[cfg(unix)]
    #[test]
    fn names_that_windows_reads_as_a_place_are_missing_on_every_os() {
        let (_temp, assets) = assets(&["根/c:/x.png", "根/c:x.png", "根/a\\b.png", "根/図:1.png"]);
        assert_missing(&assets, &["c:/x.png", "c:x.png", "a\\b.png"]);
        assert_found(&assets, "図:1.png");
    }

    #[cfg(unix)]
    #[test]
    fn links_below_the_root_are_not_followed() {
        use std::os::unix::fs::symlink;

        let (temp, assets) = assets(&["根/a.png", "外/b.png"]);
        let root = temp.path().join("根");
        symlink("a.png", root.join("別名.png")).unwrap();
        symlink("../外", root.join("外")).unwrap();
        assert_missing(&assets, &["別名.png", "外/b.png"]);

        let alias = temp.path().join("根の別名");
        symlink(&root, &alias).unwrap();
        assert_found(&FsAssetLookup::new(alias), "a.png");
    }
}
