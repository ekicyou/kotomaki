//! 本文のファイルの列挙とフォルダの読み取り。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use super::codes::{LINK, MISNAMED_FILE, NESTED_PROJECT, NOT_UNICODE, UNREADABLE_FOLDER};
use super::config::CONFIG_FILE;
use super::names::{NameClass, check_names, classify};
use crate::report::{ProjectPath, Report, sort_reports};

/// 本文に含めない理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// 名前が `_` で始まる。
    Underscore,
    /// 名前が `.` で始まる。
    Dot,
    /// 拡張子が `.md` のファイルではない。
    NotMarkdown,
    /// シンボリックリンクか、Windows のジャンクション。
    Link,
    /// 中に別の `kotomaki.toml` があるフォルダ。
    OtherProject,
    /// 読めないフォルダの下にある。
    UnreadableFolder,
    /// 列挙したときに見つからなかった。
    NotListed,
}

/// フォルダの中の項目の種類。リンクは、リンク先によらず `Link` とする。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EntryKind {
    File,
    Folder,
    Link,
    Other,
}

/// フォルダの中の項目。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Entry {
    /// Unicode の文字列にできない名前は `None`。
    pub name: Option<String>,
    pub kind: EntryKind,
}

/// 根の下を列挙した結果。
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Listing {
    /// 本文のファイル。文書の中の順。
    pub text_files: Vec<ProjectPath>,
    /// 継承に使う、決まった名前のファイル。
    pub inherited: BTreeSet<ProjectPath>,
    /// 列挙で見つかった報告。
    pub reports: Vec<Report>,
    /// 中身を読んで展開したフォルダ。
    folders: BTreeSet<ProjectPath>,
    /// 除いた項目と、その理由。読めないフォルダも入れる。
    excluded: BTreeMap<ProjectPath, Exclusion>,
}

impl Listing {
    /// 対象の中にある本文のファイル。対象が本文に含まれなければ、その理由。
    ///
    /// 根か対象そのものを読めないときは、本文に含まれないのではなく、空の並びになる。
    pub fn select(&self, target: &ProjectPath) -> Result<Vec<&ProjectPath>, Exclusion> {
        let mut ancestor = Some(target.clone());
        while let Some(path) = ancestor {
            ancestor = path.parent();
            match self.excluded.get(&path) {
                Some(Exclusion::UnreadableFolder) if path == *target || ancestor.is_none() => {
                    return Ok(Vec::new());
                }
                Some(reason) => return Err(*reason),
                None => {}
            }
        }
        if !self.folders.contains(target) && self.text_files.binary_search(target).is_err() {
            return Err(Exclusion::NotListed);
        }
        Ok(self
            .text_files
            .iter()
            .filter(|file| file.is_in(target))
            .collect())
    }

    /// 項目を1つ加える。中を調べるフォルダなら `true` を返す。
    fn add(&mut self, path: ProjectPath, name: &str, kind: EntryKind) -> bool {
        let reason = match (classify(name), kind) {
            (NameClass::Hidden, _) if name.starts_with('.') => Exclusion::Dot,
            (NameClass::Hidden, _) => Exclusion::Underscore,
            (_, EntryKind::Link) => {
                self.reports.push(Report::warning(
                    LINK,
                    path.clone(),
                    "リンクはたどりません。本文にも、注釈と CSS の継承にも含めません",
                ));
                Exclusion::Link
            }
            (NameClass::Inherited(_), EntryKind::File) => {
                self.inherited.insert(path.clone());
                Exclusion::Underscore
            }
            (NameClass::Misnamed(fixed), EntryKind::File) => {
                self.reports.push(Report::warning(
                    MISNAMED_FILE,
                    path.clone(),
                    format!("名前の大文字と小文字が「{fixed}」と違うので、継承に使いません"),
                ));
                Exclusion::Underscore
            }
            (NameClass::Inherited(_) | NameClass::Misnamed(_), _) => Exclusion::Underscore,
            (_, EntryKind::Folder) => return true,
            (NameClass::Markdown, EntryKind::File) => {
                self.text_files.push(path);
                return false;
            }
            _ => Exclusion::NotMarkdown,
        };
        self.excluded.insert(path, reason);
        false
    }

    /// 本文のファイルと、中に本文のファイルがあるフォルダの名前を調べる。
    fn check_names(&mut self) {
        let mut names: BTreeMap<ProjectPath, BTreeSet<String>> = BTreeMap::new();
        for file in &self.text_files {
            let mut path = file.clone();
            while let (Some(folder), Some(name)) = (path.parent(), path.file_name()) {
                if !names
                    .entry(folder.clone())
                    .or_default()
                    .insert(name.to_owned())
                {
                    break;
                }
                path = folder;
            }
        }
        for (folder, names) in &names {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            self.reports.extend(check_names(folder, &names));
        }
    }
}

/// 実際のフォルダの中の項目を読む。
///
/// 項目を1つでも読めなければ、本文が黙って欠けないように、フォルダの全体を読めないものとする。
pub(crate) fn read_folder(folder: &Path) -> io::Result<Vec<Entry>> {
    fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let kind = if file_type.is_symlink() {
                EntryKind::Link
            } else if file_type.is_dir() {
                EntryKind::Folder
            } else if file_type.is_file() {
                EntryKind::File
            } else {
                EntryKind::Other
            };
            Ok(Entry {
                name: entry.file_name().into_string().ok(),
                kind,
            })
        })
        .collect()
}

/// 根の下を列挙する。`read` は、フォルダの中の項目を返す。
///
/// 結果は、`read` が項目を返す順によらない。
pub(crate) fn scan(read: &mut dyn FnMut(&ProjectPath) -> io::Result<Vec<Entry>>) -> Listing {
    let mut listing = Listing::default();
    let mut waiting = vec![ProjectPath::root()];
    while let Some(folder) = waiting.pop() {
        let Ok(entries) = read(&folder) else {
            listing.reports.push(Report::error(
                UNREADABLE_FOLDER,
                folder.clone(),
                "フォルダを読めません",
            ));
            listing.excluded.insert(folder, Exclusion::UnreadableFolder);
            continue;
        };
        if folder != ProjectPath::root() && has_config(&entries) {
            listing.reports.push(Report::warning(
                NESTED_PROJECT,
                folder.clone(),
                format!(
                    "中に {CONFIG_FILE} があるので、別のプロジェクトとみなし、本文に含めません"
                ),
            ));
            listing.excluded.insert(folder, Exclusion::OtherProject);
            continue;
        }
        if entries.iter().any(|entry| entry.name.is_none()) {
            listing.reports.push(Report::error(
                NOT_UNICODE,
                folder.clone(),
                "Unicode の文字列として表せない名前がフォルダの中にあります。その名前のものは本文に含めません",
            ));
        }
        for entry in &entries {
            let Some(name) = &entry.name else { continue };
            let path = folder.join(name);
            if listing.add(path.clone(), name, entry.kind) {
                waiting.push(path);
            }
        }
        listing.folders.insert(folder);
    }
    listing.text_files.sort();
    listing.check_names();
    sort_reports(&mut listing.reports);
    listing
}

fn has_config(entries: &[Entry]) -> bool {
    entries.iter().any(|entry| {
        entry.name.as_deref() == Some(CONFIG_FILE)
            && matches!(entry.kind, EntryKind::File | EntryKind::Link)
    })
}

#[cfg(test)]
mod tests {
    use super::super::codes::{CASE_CONFLICT, NOT_NFC, UNEVEN_DIGITS};
    use super::super::real_path;
    use super::*;
    use crate::report::{Code, Severity};

    /// フォルダごとの項目。読めないフォルダは `None`。
    type Tree = BTreeMap<ProjectPath, Option<Vec<Entry>>>;

    /// 終わりの文字で種類を表す：`/` はフォルダ、`!` は読めないフォルダ、`@` はリンク、
    /// `|` はその他、なければファイル。`?` だけの名前は、Unicode の文字列にできない名前とする。
    fn tree(items: &[&str]) -> Tree {
        let mut tree = Tree::from([(ProjectPath::root(), Some(Vec::new()))]);
        for item in items {
            let (path, kind) = match item.char_indices().next_back().unwrap() {
                (end, '/' | '!') => (&item[..end], EntryKind::Folder),
                (end, '@') => (&item[..end], EntryKind::Link),
                (end, '|') => (&item[..end], EntryKind::Other),
                _ => (*item, EntryKind::File),
            };
            let path = ProjectPath::new(path);
            add(&mut tree, &path, kind);
            if item.ends_with('!') {
                tree.insert(path, None);
            }
        }
        tree
    }

    fn add(tree: &mut Tree, path: &ProjectPath, kind: EntryKind) {
        let Some(parent) = path.parent() else { return };
        if kind == EntryKind::Folder {
            if tree.contains_key(path) {
                return;
            }
            tree.insert(path.clone(), Some(Vec::new()));
        }
        add(tree, &parent, EntryKind::Folder);
        let name = path.file_name().filter(|name| *name != "?");
        if let Some(entries) = tree.get_mut(&parent).unwrap() {
            entries.push(Entry {
                name: name.map(str::to_owned),
                kind,
            });
        }
    }

    /// 項目を返す順を変えても同じ結果になることと、1つのフォルダを2回読まないことも確かめる。
    fn scan_items(items: &[&str]) -> Listing {
        let mut tree = tree(items);
        let listing = scan_tree(&tree);
        let longest = tree.values().flatten().map(Vec::len).max().unwrap_or(0);
        for turn in 0..=longest {
            for entries in tree.values_mut().flatten().filter(|list| !list.is_empty()) {
                if turn == longest {
                    entries.reverse();
                } else {
                    entries.rotate_left(1);
                }
            }
            assert_eq!(scan_tree(&tree), listing);
        }
        listing
    }

    fn scan_tree(tree: &Tree) -> Listing {
        let mut read = BTreeSet::new();
        scan(&mut |folder| {
            assert!(read.insert(folder.clone()), "{folder:?}");
            tree[folder]
                .clone()
                .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
        })
    }

    fn texts(listing: &Listing) -> Vec<&str> {
        listing.text_files.iter().map(ProjectPath::as_str).collect()
    }

    fn inherited(listing: &Listing) -> Vec<&str> {
        listing.inherited.iter().map(ProjectPath::as_str).collect()
    }

    fn found(listing: &Listing) -> Vec<(Code, &str)> {
        listing
            .reports
            .iter()
            .map(|report| (report.code, report.path.as_str()))
            .collect()
    }

    fn select<'a>(listing: &'a Listing, target: &str) -> Result<Vec<&'a str>, Exclusion> {
        let files = listing.select(&ProjectPath::new(target))?;
        Ok(files.into_iter().map(ProjectPath::as_str).collect())
    }

    #[test]
    fn expands_folders_at_the_position_of_their_names() {
        let listing = scan_items(&[
            "kotomaki.toml",
            "010_序章.md",
            "010_序章-2.md",
            "010_序章/020.md",
            "010_序章/010/a.md",
            "020_終章/a.md",
            "015.MD",
            "𠮷.md",
            "！.md",
        ]);
        assert_eq!(
            texts(&listing),
            [
                "010_序章/010/a.md",
                "010_序章/020.md",
                "010_序章-2.md",
                "010_序章.md",
                "015.MD",
                "020_終章/a.md",
                "！.md",
                "𠮷.md",
            ]
        );
        assert_eq!(listing.reports, []);
    }

    #[test]
    fn a_project_without_text_is_empty() {
        let listing = scan_items(&["kotomaki.toml", "図/1.png"]);
        assert_eq!(texts(&listing), [""; 0]);
        assert_eq!(listing.reports, []);
        assert_eq!(select(&listing, "."), Ok(vec![]));
        assert_eq!(select(&listing, "図"), Ok(vec![]));
    }

    #[test]
    fn reports_names_that_are_not_unicode_once_for_each_folder() {
        let listing = scan_items(&["?", "?/", "本文/?@", "本文/a.md", "_下書き/?"]);
        assert_eq!(found(&listing), [(NOT_UNICODE, "."), (NOT_UNICODE, "本文")]);
        assert_eq!(listing.reports[0].severity, Severity::Error);
        assert_eq!(texts(&listing), ["本文/a.md"]);
    }

    #[test]
    fn collects_the_fixed_names_that_match_exactly() {
        let listing = scan_items(&[
            "_kotomaki.rules",
            "本文/_kotomaki.css",
            "本文/人物.rules",
            "章/_Kotomaki.rules",
            "章/_kotomaki.CSS",
            "節/_kotomaki.rules@",
            "節/_KOTOMAKI.css@",
            "項/_kotomaki.rules/a.md",
            "項/_Kotomaki.css/a.md",
            "目/_kotomaki.rules|",
        ]);
        assert_eq!(
            inherited(&listing),
            ["_kotomaki.rules", "本文/_kotomaki.css"]
        );
        assert_eq!(texts(&listing), [""; 0]);
        assert_eq!(
            found(&listing),
            [
                (MISNAMED_FILE, "章/_Kotomaki.rules"),
                (MISNAMED_FILE, "章/_kotomaki.CSS"),
                (LINK, "節/_KOTOMAKI.css"),
                (LINK, "節/_kotomaki.rules"),
            ]
        );
        for report in &listing.reports {
            assert_eq!(report.severity, Severity::Warning);
        }
        assert_eq!(
            listing.reports[0].message,
            "名前の大文字と小文字が「_kotomaki.rules」と違うので、継承に使いません"
        );
        for (target, reason) in [
            ("_kotomaki.rules", Exclusion::Underscore),
            ("章/_Kotomaki.rules", Exclusion::Underscore),
            ("節/_kotomaki.rules", Exclusion::Link),
            ("項/_kotomaki.rules", Exclusion::Underscore),
            ("項/_kotomaki.rules/a.md", Exclusion::Underscore),
            ("目/_kotomaki.rules", Exclusion::Underscore),
        ] {
            assert_eq!(select(&listing, target), Err(reason), "{target}");
        }
    }

    #[test]
    fn hidden_names_are_excluded_without_reports() {
        let listing = scan_items(&[
            "_メモ.md",
            "_リンク@",
            "_別の原稿/kotomaki.toml",
            "_読めない!",
            ".git/a.md",
            ".読めない!",
            ".リンク.md@",
            "本文/_下書き/章/a.md",
            "本文/_下書き/_kotomaki.rules",
        ]);
        assert_eq!(texts(&listing), [""; 0]);
        assert_eq!(inherited(&listing), [""; 0]);
        assert_eq!(listing.reports, []);
        for (target, reason) in [
            ("_メモ.md", Exclusion::Underscore),
            ("_リンク", Exclusion::Underscore),
            ("_別の原稿", Exclusion::Underscore),
            ("_読めない", Exclusion::Underscore),
            (".git", Exclusion::Dot),
            (".git/a.md", Exclusion::Dot),
            (".リンク.md", Exclusion::Dot),
            ("本文/_下書き/章/a.md", Exclusion::Underscore),
        ] {
            assert_eq!(select(&listing, target), Err(reason), "{target}");
        }
    }

    #[test]
    fn links_are_reported_and_not_followed() {
        let listing = scan_items(&["a.md@", "本文@", "図.png@", "b.md"]);
        assert_eq!(texts(&listing), ["b.md"]);
        assert_eq!(
            found(&listing),
            [(LINK, "a.md"), (LINK, "図.png"), (LINK, "本文")]
        );
        assert_eq!(listing.reports[0].severity, Severity::Warning);
        assert_eq!(select(&listing, "a.md"), Err(Exclusion::Link));
        assert_eq!(select(&listing, "本文/a.md"), Err(Exclusion::Link));
    }

    #[test]
    fn a_folder_with_its_own_config_is_another_project() {
        let listing = scan_items(&[
            "kotomaki.toml",
            "下巻/kotomaki.toml",
            "下巻/_kotomaki.rules",
            "下巻/章/1.md",
            "下巻/章/10.md",
            "下巻/?",
            "外伝/kotomaki.toml@",
            "上巻/kotomaki.toml/a.md",
            "中巻/Kotomaki.toml",
            "中巻/a.md",
            "続巻/kotomaki.toml|",
            "続巻/a.md",
        ]);
        assert_eq!(
            texts(&listing),
            ["上巻/kotomaki.toml/a.md", "中巻/a.md", "続巻/a.md"]
        );
        assert_eq!(inherited(&listing), [""; 0]);
        assert_eq!(
            found(&listing),
            [(NESTED_PROJECT, "下巻"), (NESTED_PROJECT, "外伝")]
        );
        assert_eq!(listing.reports[0].severity, Severity::Warning);
        assert_eq!(select(&listing, "下巻"), Err(Exclusion::OtherProject));
        assert_eq!(
            select(&listing, "下巻/章/1.md"),
            Err(Exclusion::OtherProject)
        );
    }

    #[test]
    fn only_markdown_files_are_text() {
        let listing = scan_items(&["a.txt", "b.md", "c.md/d.md", "e.md/図.png", "f.md|"]);
        assert_eq!(texts(&listing), ["b.md", "c.md/d.md"]);
        assert_eq!(listing.reports, []);
        assert_eq!(select(&listing, "a.txt"), Err(Exclusion::NotMarkdown));
        assert_eq!(select(&listing, "f.md"), Err(Exclusion::NotMarkdown));
        assert_eq!(select(&listing, "e.md"), Ok(vec![]));
    }

    #[test]
    fn continues_after_an_unreadable_folder() {
        let listing = scan_items(&["a.md", "本文/章!", "本文/節/b.md", "終章/c.md"]);
        assert_eq!(texts(&listing), ["a.md", "本文/節/b.md", "終章/c.md"]);
        assert_eq!(found(&listing), [(UNREADABLE_FOLDER, "本文/章")]);
        assert_eq!(listing.reports[0].severity, Severity::Error);
        assert_eq!(select(&listing, "本文/章"), Ok(vec![]));
        assert_eq!(
            select(&listing, "本文/章/節/a.md"),
            Err(Exclusion::UnreadableFolder)
        );
        assert_eq!(select(&listing, "本文"), Ok(vec!["本文/節/b.md"]));
    }

    #[test]
    fn an_unreadable_root_selects_nothing_for_every_target() {
        let listing = scan(&mut |_| Err(io::ErrorKind::PermissionDenied.into()));
        assert_eq!(texts(&listing), [""; 0]);
        assert_eq!(found(&listing), [(UNREADABLE_FOLDER, ".")]);
        for target in [".", "本文", "本文/a.md"] {
            assert_eq!(select(&listing, target), Ok(vec![]), "{target}");
        }
    }

    #[test]
    fn selects_the_text_in_the_target() {
        let listing = scan_items(&["010.md", "010/a.md", "010/節/b.md", "010-2/c.md"]);
        assert_eq!(
            select(&listing, "."),
            Ok(vec!["010/a.md", "010/節/b.md", "010-2/c.md", "010.md"])
        );
        assert_eq!(select(&listing, "010"), Ok(vec!["010/a.md", "010/節/b.md"]));
        assert_eq!(select(&listing, "010/a.md"), Ok(vec!["010/a.md"]));
        for target in ["ない.md", "010/ない/a.md", "010.md/a.md", "../別/a.md"] {
            assert_eq!(select(&listing, target), Err(Exclusion::NotListed));
        }
    }

    #[test]
    fn checks_the_names_of_text_files_and_of_folders_with_text_below() {
        let listing = scan_items(&[
            "2_再会.md",
            "10_別れ/節/か\u{3099}.md",
            "本文/A/a.md",
            "本文/a/a.md",
        ]);
        assert_eq!(
            found(&listing),
            [
                (UNEVEN_DIGITS, "."),
                (NOT_NFC, "10_別れ/節/か\u{3099}.md"),
                (CASE_CONFLICT, "本文/A"),
                (CASE_CONFLICT, "本文/a"),
            ]
        );
        assert_eq!(
            texts(&listing),
            [
                "10_別れ/節/か\u{3099}.md",
                "2_再会.md",
                "本文/A/a.md",
                "本文/a/a.md",
            ]
        );
    }

    #[test]
    fn does_not_check_names_without_text_or_across_folders() {
        let listing = scan_items(&[
            "10.md",
            "2_図/1.png",
            "3_か\u{3099}.txt",
            "4_空/",
            "_5.md",
            "a.md",
            "A.txt",
            "本文/2.md",
        ]);
        assert_eq!(listing.reports, []);
        let listing = scan_items(&["10.md", "2_読めない!", "3_リンク.md@"]);
        assert_eq!(
            found(&listing),
            [(UNREADABLE_FOLDER, "2_読めない"), (LINK, "3_リンク.md")]
        );
    }

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    fn read_sorted(folder: &Path) -> Vec<Entry> {
        let mut entries = read_folder(folder).unwrap();
        entries.sort();
        entries
    }

    fn entry(name: &str, kind: EntryKind) -> Entry {
        Entry {
            name: Some(name.to_owned()),
            kind,
        }
    }

    fn scan_folder(root: &Path) -> Listing {
        scan(&mut |folder| read_folder(&real_path(root, folder)))
    }

    #[test]
    fn reads_files_and_folders() {
        let temp = tempfile::tempdir().unwrap();
        write(&temp.path().join("010_序章.md"));
        write(&temp.path().join("020_終章.md").join("a.md"));

        assert_eq!(
            read_sorted(temp.path()),
            [
                entry("010_序章.md", EntryKind::File),
                entry("020_終章.md", EntryKind::Folder),
            ]
        );
    }

    #[test]
    fn a_path_that_is_not_a_folder_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("a.md");
        write(&file);

        assert!(read_folder(&file).is_err());
        assert!(read_folder(&temp.path().join("ない")).is_err());
    }

    #[test]
    fn scans_a_real_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for path in [
            "kotomaki.toml",
            "020_終章.md",
            "010_序章/010_出会い.md",
            "010_序章/_kotomaki.rules",
            "010_序章/図.png",
            "_下書き/a.md",
            "別巻/kotomaki.toml",
        ] {
            write(&real_path(root, &ProjectPath::new(path)));
        }

        let listing = scan_folder(root);
        assert_eq!(texts(&listing), ["010_序章/010_出会い.md", "020_終章.md"]);
        assert_eq!(inherited(&listing), ["010_序章/_kotomaki.rules"]);
        assert_eq!(found(&listing), [(NESTED_PROJECT, "別巻")]);
    }

    #[cfg(unix)]
    mod unix {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        use std::os::unix::net::UnixListener;

        use super::*;

        #[test]
        fn reads_links_without_following_them() {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            write(&root.join("本文").join("a.md"));
            symlink("本文", root.join("フォルダへ")).unwrap();
            symlink("本文/a.md", root.join("ファイルへ.md")).unwrap();
            symlink("ない.md", root.join("切れた.md")).unwrap();
            let _socket = UnixListener::bind(root.join("ソケット.md")).unwrap();

            assert_eq!(
                read_sorted(root),
                [
                    entry("ソケット.md", EntryKind::Other),
                    entry("ファイルへ.md", EntryKind::Link),
                    entry("フォルダへ", EntryKind::Link),
                    entry("切れた.md", EntryKind::Link),
                    entry("本文", EntryKind::Folder),
                ]
            );
            let listing = scan_folder(root);
            assert_eq!(texts(&listing), ["本文/a.md"]);
            assert_eq!(
                found(&listing),
                [
                    (LINK, "ファイルへ.md"),
                    (LINK, "フォルダへ"),
                    (LINK, "切れた.md"),
                ]
            );
        }

        #[test]
        fn reads_a_name_that_is_not_unicode() {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path();
            let folder = root.join("本文");
            write(&folder.join(OsStr::from_bytes(b"\xff.md")));
            write(&folder.join("a.md"));

            assert_eq!(
                read_sorted(&folder),
                [
                    Entry {
                        name: None,
                        kind: EntryKind::File,
                    },
                    entry("a.md", EntryKind::File),
                ]
            );
            let listing = scan_folder(root);
            assert_eq!(texts(&listing), ["本文/a.md"]);
            assert_eq!(found(&listing), [(NOT_UNICODE, "本文")]);
        }
    }
}
