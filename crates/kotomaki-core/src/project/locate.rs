//! 根の判定：対象のパスから `kotomaki.toml` を探す。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::{fs, io, path};

use super::config::CONFIG_FILE;
use crate::report::ProjectPath;

/// 根と、根から対象までのパス。
pub struct Location {
    /// 根のフォルダの実際の場所。
    pub root: PathBuf,
    /// 根から対象までの、ディスク上の名前のとおりのパス。
    pub target: ProjectPath,
}

/// 根を決められない理由。
#[derive(Debug)]
pub enum LocateError {
    /// 対象のファイルかフォルダがない。
    TargetNotFound,
    /// 対象か、`kotomaki.toml` を探すフォルダを読めない。
    TargetUnreadable(io::Error),
    /// 根から対象までの名前に、Unicode の文字列にできないものがある。
    TargetNotUnicode,
    /// 根の下のリンクを通っている。
    TargetThroughLink { link: PathBuf },
    /// `kotomaki.toml` が見つからない。`start` は、探し始めたフォルダ。
    RootNotFound { start: PathBuf },
    /// `kotomaki.toml` がリンクになっている。
    ConfigIsLink { path: PathBuf },
}

/// 対象のファイルかフォルダから、根を探す。
pub fn locate(target: &Path) -> Result<Location, LocateError> {
    let real = fs::canonicalize(target).map_err(target_error)?;
    let start = if fs::metadata(&real).map_err(target_error)?.is_dir() {
        real.as_path()
    } else {
        real.parent().unwrap_or(&real)
    };
    let root = find_root(start)?;
    if let Some(link) = link_in(&root, target).map_err(LocateError::TargetUnreadable)? {
        return Err(LocateError::TargetThroughLink { link });
    }
    let mut path = ProjectPath::root();
    for component in real.components().skip(root.components().count()) {
        let name = component.as_os_str().to_str();
        path = path.join(name.ok_or(LocateError::TargetNotUnicode)?);
    }
    Ok(Location { root, target: path })
}

fn target_error(error: io::Error) -> LocateError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => LocateError::TargetNotFound,
        _ => LocateError::TargetUnreadable(error),
    }
}

fn find_root(start: &Path) -> Result<PathBuf, LocateError> {
    for folder in start.ancestors() {
        let path = folder.join(CONFIG_FILE);
        let kind = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata.file_type(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(LocateError::TargetUnreadable(error)),
        };
        if !kind.is_file() && !kind.is_symlink() {
            continue;
        }
        let names = fs::read_dir(folder)
            .map(|entries| entries.map(|entry| entry.map(|entry| entry.file_name())));
        if !is_listed(names).map_err(LocateError::TargetUnreadable)? {
            continue;
        }
        if kind.is_symlink() {
            return Err(LocateError::ConfigIsLink { path });
        }
        return Ok(folder.to_owned());
    }
    Err(LocateError::RootNotFound {
        start: start.to_owned(),
    })
}

/// 大文字と小文字を区別しないファイルシステムで、名前が完全に一致するかを確かめる。
///
/// 一覧を読む権限がなければ、開けた名前と一致するとみなす。
fn is_listed(
    names: io::Result<impl IntoIterator<Item = io::Result<OsString>>>,
) -> io::Result<bool> {
    let find = || {
        for name in names? {
            if name? == CONFIG_FILE {
                return Ok(true);
            }
        }
        Ok(false)
    };
    find().or_else(|error: io::Error| match error.kind() {
        io::ErrorKind::PermissionDenied => Ok(true),
        _ => Err(error),
    })
}

/// 指定されたパスが通るリンクのうち、根か根の下に置かれたもの。
fn link_in(root: &Path, target: &Path) -> io::Result<Option<PathBuf>> {
    // Windows は `リンク/..` をリンクを通らずに打ち消すので、OS と同じ規則で直してから調べる。
    // 要素から組み立て直すのは、`リンク/` のように `/` で終わるとリンク先が調べられるため。
    let given: PathBuf = path::absolute(target)?.components().collect();
    let link = given.ancestors().find(|path| {
        // Windows では、根より上のフォルダを調べる権限がないことがある。
        // 根より上のリンクは認めるので、調べられなければリンクではないものとして続ける。
        path.file_name().is_some()
            && path.is_symlink()
            && path
                .parent()
                .is_some_and(|parent| fs::canonicalize(parent).is_ok_and(|p| p.starts_with(root)))
    });
    Ok(link.map(Path::to_owned))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// `/` で終わるパスはフォルダ、ほかは空のファイルとして作る。
    fn tree(paths: &[&str]) -> (TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(temp.path()).unwrap();
        for path in paths {
            let real = base.join(path);
            if path.ends_with('/') {
                fs::create_dir_all(real).unwrap();
            } else {
                fs::create_dir_all(real.parent().unwrap()).unwrap();
                fs::write(real, "").unwrap();
            }
        }
        (temp, base)
    }

    #[track_caller]
    fn assert_located(target: &Path, root: &Path, path: &str) {
        match locate(target) {
            Ok(location) => {
                assert_eq!(location.root, root, "{target:?}");
                assert_eq!(location.target.as_str(), path, "{target:?}");
            }
            Err(error) => panic!("{target:?}: {error:?}"),
        }
    }

    #[track_caller]
    fn reject(target: &Path) -> LocateError {
        match locate(target) {
            Ok(location) => panic!("{target:?}: {:?}, {:?}", location.root, location.target),
            Err(error) => error,
        }
    }

    #[track_caller]
    fn assert_no_root(target: &Path, folder: &Path) {
        match reject(target) {
            LocateError::RootNotFound { start } => assert_eq!(start, folder, "{target:?}"),
            error => panic!("{target:?}: {error:?}"),
        }
    }

    #[test]
    fn nearest_config_decides_the_root() {
        let (_temp, base) = tree(&[
            "作品/kotomaki.toml",
            "作品/010_序章/010_出会い.md",
            "作品/別巻/kotomaki.toml",
            "作品/別巻/本文/010.md",
        ]);
        let outer = base.join("作品");
        let inner = outer.join("別巻");

        assert_located(&outer, &outer, ".");
        assert_located(&outer.join("kotomaki.toml"), &outer, "kotomaki.toml");
        assert_located(&outer.join("010_序章"), &outer, "010_序章");
        assert_located(
            &outer.join("010_序章").join("010_出会い.md"),
            &outer,
            "010_序章/010_出会い.md",
        );
        assert_located(&inner, &inner, ".");
        assert_located(&inner.join("本文").join("010.md"), &inner, "本文/010.md");
    }

    #[test]
    fn dots_in_the_target_are_resolved() {
        let (_temp, base) = tree(&["作品/kotomaki.toml", "作品/本文/010.md", "作品/資料/"]);
        let root = base.join("作品");
        let detour = root.join("資料").join("..").join(".").join("本文");

        assert_located(&detour, &root, "本文");
        assert_located(&detour.join("010.md"), &root, "本文/010.md");
        assert_located(&root.join("本文").join(".."), &root, ".");
        assert_located(&root.join("本文").join(""), &root, "本文");
    }

    #[test]
    fn missing_config_reports_where_the_search_started() {
        let (_temp, base) = tree(&["本文/010.md"]);
        let folder = base.join("本文");

        assert_no_root(&folder, &folder);
        assert_no_root(&folder.join("010.md"), &folder);
    }

    #[test]
    fn missing_target_is_not_found() {
        let (_temp, base) = tree(&["kotomaki.toml", "010.md"]);

        for target in [
            base.join("020.md"),
            base.join("本文").join("010.md"),
            base.join("010.md").join("020.md"),
            PathBuf::new(),
        ] {
            let error = reject(&target);
            assert!(
                matches!(error, LocateError::TargetNotFound),
                "{target:?}: {error:?}"
            );
        }
    }

    #[test]
    fn folder_named_like_the_config_is_ignored() {
        let (_temp, base) = tree(&["kotomaki.toml", "本文/kotomaki.toml/010.md"]);
        let folder = base.join("本文");

        assert_located(&folder, &base, "本文");
        assert_located(
            &folder.join("kotomaki.toml").join("010.md"),
            &base,
            "本文/kotomaki.toml/010.md",
        );
    }

    #[test]
    fn config_name_must_match_in_case() {
        let (_temp, base) = tree(&["kotomaki.toml", "本文/Kotomaki.toml", "本文/010.md"]);

        assert_located(&base.join("本文").join("010.md"), &base, "本文/010.md");
    }

    #[test]
    fn listing_decides_the_name_unless_it_is_forbidden() {
        let listed = |names: &[&str]| is_listed(Ok(names.iter().map(|name| Ok(name.into()))));
        assert!(listed(&["010.md", "kotomaki.toml"]).unwrap());
        assert!(!listed(&["010.md", "Kotomaki.toml"]).unwrap());

        let failed = |kind: io::ErrorKind| is_listed(Err::<Vec<_>, _>(kind.into()));
        assert!(failed(io::ErrorKind::PermissionDenied).unwrap());
        assert!(failed(io::ErrorKind::TimedOut).is_err());
    }

    #[cfg(unix)]
    mod unix {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        use std::path::Component;

        use super::*;

        #[track_caller]
        fn assert_through(target: &Path, expected: &Path) {
            match reject(target) {
                LocateError::TargetThroughLink { link } => assert_eq!(link, expected),
                error => panic!("{target:?}: {error:?}"),
            }
        }

        #[test]
        fn relative_target_is_resolved_from_the_current_folder() {
            let (_temp, base) = tree(&["kotomaki.toml", "本文/010.md"]);
            symlink("本文", base.join("別名")).unwrap();
            let current = std::env::current_dir().unwrap();
            let mut relative: PathBuf = current
                .components()
                .filter(|component| matches!(component, Component::Normal(_)))
                .map(|_| Component::ParentDir)
                .collect();
            relative.push(base.strip_prefix("/").unwrap());

            assert_located(&relative.join("本文/010.md"), &base, "本文/010.md");
            assert_through(
                &relative.join("別名/010.md"),
                &current.join(&relative).join("別名"),
            );
        }

        #[test]
        fn link_in_the_project_is_refused() {
            let (_temp, base) = tree(&["作品/kotomaki.toml", "作品/本文/章/010.md"]);
            let root = base.join("作品");
            let folder = root.join("別名");
            let file = root.join("本文/020.md");
            symlink("本文", &folder).unwrap();
            symlink("章/010.md", &file).unwrap();

            assert_through(&folder, &folder);
            assert_through(&folder.join(""), &folder);
            assert_through(&folder.join("."), &folder);
            assert_through(&folder.join("章/010.md"), &folder);
            assert_through(&folder.join("../本文"), &folder);
            assert_through(&file, &file);
        }

        #[test]
        fn link_above_the_root_is_allowed() {
            let (_temp, base) = tree(&["棚/作品/kotomaki.toml", "棚/作品/本文/010.md"]);
            let root = base.join("棚/作品");
            symlink("棚", base.join("上の別名")).unwrap();
            symlink("棚/作品", base.join("根の別名")).unwrap();
            symlink("棚/作品/本文", base.join("中への別名")).unwrap();

            assert_located(&base.join("上の別名/作品/本文"), &root, "本文");
            assert_located(&base.join("根の別名"), &root, ".");
            assert_located(&base.join("根の別名/本文/010.md"), &root, "本文/010.md");
            assert_located(&base.join("中への別名/010.md"), &root, "本文/010.md");

            let inner = base.join("根の別名/別名");
            symlink("本文", &inner).unwrap();
            assert_through(&inner.join("010.md"), &inner);
        }

        #[test]
        fn link_leaving_the_project_is_judged_where_it_leads() {
            let (_temp, base) = tree(&[
                "作品/kotomaki.toml",
                "別の作品/kotomaki.toml",
                "別の作品/本文/010.md",
                "資料/010.md",
            ]);
            let root = base.join("作品");
            symlink("../別の作品/本文", root.join("別の本文")).unwrap();
            symlink("../資料", root.join("資料")).unwrap();
            symlink("..", root.join("上")).unwrap();

            assert_located(
                &root.join("別の本文/010.md"),
                &base.join("別の作品"),
                "本文/010.md",
            );
            assert_no_root(&root.join("資料/010.md"), &base.join("資料"));
            assert_through(&root.join("上/作品"), &root.join("上"));
        }

        #[test]
        fn broken_or_circular_link_is_an_error() {
            let (_temp, base) = tree(&["kotomaki.toml"]);
            symlink("ない.md", base.join("切れた.md")).unwrap();
            symlink("循環.md", base.join("循環.md")).unwrap();

            let broken = reject(&base.join("切れた.md"));
            assert!(matches!(broken, LocateError::TargetNotFound), "{broken:?}");
            let circular = reject(&base.join("循環.md"));
            assert!(
                matches!(circular, LocateError::TargetUnreadable(_)),
                "{circular:?}"
            );
        }

        #[test]
        fn linked_config_stops_the_search() {
            let (_temp, base) = tree(&["kotomaki.toml", "共通.toml", "作品/本文/010.md"]);
            let config = base.join("作品/kotomaki.toml");

            for destination in ["../共通.toml", "ない.toml", "本文"] {
                symlink(destination, &config).unwrap();
                match reject(&base.join("作品/本文/010.md")) {
                    LocateError::ConfigIsLink { path } => assert_eq!(path, config),
                    error => panic!("{destination}: {error:?}"),
                }
                fs::remove_file(&config).unwrap();
            }
        }

        #[test]
        fn only_names_below_the_root_must_be_unicode() {
            let temp = tempfile::tempdir().unwrap();
            let base = fs::canonicalize(temp.path()).unwrap();
            let name = OsStr::from_bytes(b"\xff");
            let root = base.join(name);
            fs::create_dir_all(root.join("本文").join(name)).unwrap();
            fs::write(root.join("kotomaki.toml"), "").unwrap();

            assert_located(&root.join("本文"), &root, "本文");
            let error = reject(&root.join("本文").join(name));
            assert!(matches!(error, LocateError::TargetNotUnicode), "{error:?}");
        }

        #[test]
        fn backslash_in_a_name_is_kept() {
            let (_temp, base) = tree(&["kotomaki.toml", "本文\\010.md"]);

            assert_located(&base.join("本文\\010.md"), &base, "本文\\010.md");
        }
    }
}
