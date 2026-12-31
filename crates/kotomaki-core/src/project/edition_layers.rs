//! 出力の設定の層：注釈と CSS のパスの確認と、相対パスの解決。

use std::path::Path;

use super::codes::{EDITION_FILE_MISSING, EDITION_PATH_ABSOLUTE};
use super::config::{CONFIG_FILE, EditionSetting, LayerSetting};
use super::real_path;
use super::scan::{EntryKind, read_folder};
use crate::report::{ProjectPath, Report, sort_reports};

/// 出力の設定で、継承の列の最後に重ねるファイル。
#[derive(Default)]
pub struct EditionLayers {
    /// 注釈のファイル。
    pub rules: Option<ProjectPath>,
    /// CSS のファイル。
    pub css: Option<ProjectPath>,
}

/// 相対パスを解決できない理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// 絶対パスで書かれている。`\` で始まるパスも含む。
    Absolute,
    /// パスの途中に `\` がある。
    Backslash,
    /// その名前のファイルがない。リンク、フォルダ、大文字と小文字だけが違う名前も含む。
    Missing,
}

/// 出力の設定のパスを確かめる。見つからない層は `None` にし、報告に入れる。
///
/// `root` は、リンクと `..` を含まない絶対パス。
pub(crate) fn check_layers(root: &Path, setting: &EditionSetting) -> (EditionLayers, Vec<Report>) {
    let mut reports = Vec::new();
    let mut check = |kind: &str, layer: &Option<LayerSetting>| {
        let LayerSetting { path, range } = layer.as_ref()?;
        let (code, message) = match resolve_file(root, &ProjectPath::root(), path) {
            Ok(found) => return Some(found),
            Err(ResolveError::Absolute) => (
                EDITION_PATH_ABSOLUTE,
                format!(
                    "{kind}のファイル「{path}」は、絶対パスです。根からの相対パスで書いてください"
                ),
            ),
            Err(ResolveError::Backslash | ResolveError::Missing) => (
                EDITION_FILE_MISSING,
                format!("{kind}のファイル「{path}」がありません"),
            ),
        };
        let report = Report::error(code, ProjectPath::new(CONFIG_FILE), message);
        reports.push(report.with_range(*range));
        None
    };
    let layers = EditionLayers {
        rules: check("注釈", &setting.rules),
        css: check("CSS ", &setting.css),
    };
    sort_reports(&mut reports);
    (layers, reports)
}

/// 動いている OS によらない規則で、絶対パスかを調べる。
fn is_absolute(path: &str) -> bool {
    match path.as_bytes() {
        [b'/' | b'\\', ..] => true,
        [drive, b':', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// `folder` からの相対パスを1つずつたどり、ファイルがあれば、根からのパスを返す。
///
/// `root` は、リンクと `..` を含まない絶対パス。
///
/// `C:x` のような要素を Windows の `PathBuf::push` に渡すと、別の場所を指す。
/// フォルダの一覧にある名前だけをつなぐ。
pub(crate) fn resolve_file(
    root: &Path,
    folder: &ProjectPath,
    relative: &str,
) -> Result<ProjectPath, ResolveError> {
    if is_absolute(relative) {
        return Err(ResolveError::Absolute);
    }
    if relative.contains('\\') {
        return Err(ResolveError::Backslash);
    }
    let (folders, name) = relative.rsplit_once('/').unwrap_or(("", relative));
    let mut real = real_path(root, folder);
    for element in folders.split('/') {
        match element {
            "" | "." => {}
            ".." => {
                real.pop();
            }
            name => {
                if !contains(&real, name, EntryKind::Folder) {
                    return Err(ResolveError::Missing);
                }
                real.push(name);
            }
        }
    }
    if !contains(&real, name, EntryKind::File) {
        return Err(ResolveError::Missing);
    }
    real.push(name);
    path_from_root(root, &real).ok_or(ResolveError::Missing)
}

fn contains(folder: &Path, name: &str, kind: EntryKind) -> bool {
    read_folder(folder).is_ok_and(|entries| {
        entries
            .iter()
            .any(|entry| entry.kind == kind && entry.name.as_deref() == Some(name))
    })
}

/// `root` と `real` に共通する、一番深いフォルダを通るパスにする。
fn path_from_root(root: &Path, real: &Path) -> Option<ProjectPath> {
    let (ups, below) = root
        .ancestors()
        .enumerate()
        .find_map(|(ups, folder)| Some((ups, real.strip_prefix(folder).ok()?)))?;
    let mut path = "../".repeat(ups);
    for component in below.components() {
        path.push_str(component.as_os_str().to_str()?);
        path.push('/');
    }
    Some(ProjectPath::new(&path))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Component, PathBuf};

    use tempfile::TempDir;

    use super::*;
    use crate::project::real_path;
    use crate::report::{Code, Position, TextRange};

    /// 一時フォルダの `棚/作品` を根にする。
    fn project(files: &[&str]) -> (TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path())
            .unwrap()
            .join("棚")
            .join("作品");
        fs::create_dir_all(&root).unwrap();
        for file in files {
            let real = real_path(&root, &ProjectPath::new(file));
            fs::create_dir_all(real.parent().unwrap()).unwrap();
            fs::write(real, file).unwrap();
        }
        (temp, root)
    }

    fn range(line: usize) -> TextRange {
        let at = |column| Position {
            offset: line * 100 + column,
            line,
            column,
        };
        TextRange {
            start: at(9),
            end: at(20),
        }
    }

    fn layer(path: &str, line: usize) -> Option<LayerSetting> {
        Some(LayerSetting {
            path: path.to_owned(),
            range: range(line),
        })
    }

    fn setting(rules: Option<LayerSetting>, css: Option<LayerSetting>) -> EditionSetting {
        EditionSetting {
            name: "文庫".to_owned(),
            rules,
            css,
        }
    }

    fn check_rules(root: &Path, path: &str) -> Result<String, Code> {
        let (layers, reports) = check_layers(root, &setting(layer(path, 1), None));
        match (layers.rules, reports.as_slice()) {
            (Some(path), []) => Ok(path.as_str().to_owned()),
            (None, [report]) => Err(report.code),
            (path, reports) => panic!("{path:?} {reports:?}"),
        }
    }

    #[track_caller]
    fn assert_found(root: &Path, path: &str, expected: &str) {
        assert_eq!(check_rules(root, path), Ok(expected.to_owned()), "{path:?}");
        let real = real_path(root, &ProjectPath::new(expected));
        assert!(real.is_file(), "{expected:?}");
    }

    #[track_caller]
    fn assert_missing(root: &Path, path: &str) {
        assert_eq!(
            check_rules(root, path),
            Err(EDITION_FILE_MISSING),
            "{path:?}"
        );
    }

    #[test]
    fn finds_files_inside_and_outside_the_root() {
        let (_temp, root) = project(&[
            "文庫.rules",
            "判型/文庫.rules",
            "../共通/文庫.rules",
            "../../文庫.rules",
        ]);
        for (path, expected) in [
            ("文庫.rules", "文庫.rules"),
            ("判型/文庫.rules", "判型/文庫.rules"),
            ("./判型//./文庫.rules", "判型/文庫.rules"),
            ("判型/../文庫.rules", "文庫.rules"),
            ("../共通/文庫.rules", "../共通/文庫.rules"),
            ("判型/../../共通/文庫.rules", "../共通/文庫.rules"),
            ("../../文庫.rules", "../../文庫.rules"),
        ] {
            assert_found(&root, path, expected);
        }
    }

    #[test]
    fn a_path_back_into_the_root_starts_from_the_root() {
        let (_temp, root) = project(&["判型/文庫.rules", "../作品2/文庫.rules"]);
        for (path, expected) in [
            ("../作品/判型/文庫.rules", "判型/文庫.rules"),
            ("../../棚/作品/判型/文庫.rules", "判型/文庫.rules"),
            ("../作品/../作品/判型/文庫.rules", "判型/文庫.rules"),
            ("../../棚/作品2/文庫.rules", "../作品2/文庫.rules"),
            ("../作品2/文庫.rules", "../作品2/文庫.rules"),
        ] {
            assert_found(&root, path, expected);
        }
    }

    #[test]
    fn a_path_above_the_top_folder_stays_at_the_top() {
        let (_temp, root) = project(&["判型/文庫.rules", "../共通/文庫.rules"]);
        let names = |path: &Path| -> String {
            path.components()
                .filter_map(|component| match component {
                    Component::Normal(name) => Some(format!("{}/", name.to_str().unwrap())),
                    _ => None,
                })
                .collect()
        };
        let above = "../".repeat(root.components().count() + 5);
        let shelf = names(root.parent().unwrap());
        assert_found(
            &root,
            &format!("{above}{shelf}作品/判型/文庫.rules"),
            "判型/文庫.rules",
        );
        assert_found(
            &root,
            &format!("{above}{shelf}共通/文庫.rules"),
            "../共通/文庫.rules",
        );
    }

    #[test]
    fn a_missing_file_is_reported() {
        let (_temp, root) = project(&["文庫.rules", "判型/文庫.rules"]);
        for path in [
            "",
            ".",
            "..",
            "../作品",
            "判型",
            "判型/",
            "判型/.",
            "判型/..",
            "判型/文庫.rules/",
            "判型/文庫.rules/.",
            "判型/四六.rules",
            "ない/文庫.rules",
            "ない/../文庫.rules",
            "文庫.rules/../文庫.rules",
            " 文庫.rules",
        ] {
            assert_missing(&root, path);
        }
    }

    #[test]
    fn names_must_match_exactly() {
        let (_temp, root) = project(&[
            "Bunko/a.rules",
            "か\u{3099}.rules",
            "../Work/a.rules",
            "../Common/a.rules",
        ]);
        let work = root.with_file_name("Work");
        assert_found(&root, "Bunko/a.rules", "Bunko/a.rules");
        assert_found(&root, "か\u{3099}.rules", "か\u{3099}.rules");
        assert_found(&work, "../Work/a.rules", "a.rules");
        for path in ["Bunko/A.rules", "bunko/a.rules", "が.rules"] {
            assert_missing(&root, path);
        }
        assert_missing(&root, "../common/a.rules");
        assert_missing(&work, "../work/a.rules");
    }

    #[test]
    fn absolute_paths_are_the_same_on_every_os() {
        let (_temp, root) = project(&["文庫.rules"]);
        for path in [
            "/文庫.rules",
            "//server/文庫.rules",
            "\\文庫.rules",
            "\\\\?\\C:\\文庫.rules",
            "C:/文庫.rules",
            "c:\\文庫.rules",
            "C:文庫.rules",
            "C:",
            root.join("文庫.rules").to_str().unwrap(),
        ] {
            assert_eq!(
                check_rules(&root, path),
                Err(EDITION_PATH_ABSOLUTE),
                "{path:?}"
            );
        }
        for path in ["1:文庫.rules", "あ:文庫.rules", "CC:文庫.rules", ":"] {
            assert_missing(&root, path);
        }
    }

    #[test]
    fn an_element_is_one_name_even_if_it_looks_like_a_path() {
        let (_temp, root) = project(&["文庫.rules", "判型/文庫.rules", "../共通/文庫.rules"]);
        let absolute = root.join("文庫.rules");
        for path in [
            "判型\\文庫.rules",
            "判型/..\\文庫.rules",
            "..\\共通/文庫.rules",
            "判型/\\文庫.rules",
            "判型/C:/文庫.rules",
            "判型/C:文庫.rules",
            "判型/C:\\/文庫.rules",
            &format!(
                "判型/{}",
                absolute.to_str().unwrap().trim_start_matches('/')
            ),
        ] {
            assert_missing(&root, path);
        }
    }

    #[test]
    fn reports_point_at_the_values_in_the_config() {
        let (_temp, root) = project(&["文庫.css"]);

        let (layers, reports) = check_layers(
            &root,
            &setting(layer("判型/文庫.rules", 5), layer("文庫.css", 4)),
        );
        assert!(layers.rules.is_none());
        assert_eq!(layers.css, Some(ProjectPath::new("文庫.css")));
        assert_eq!(
            reports,
            [Report::error(
                EDITION_FILE_MISSING,
                ProjectPath::new("kotomaki.toml"),
                "注釈のファイル「判型/文庫.rules」がありません",
            )
            .with_range(range(5))]
        );

        let (layers, reports) = check_layers(
            &root,
            &setting(layer("/文庫.rules", 5), layer("四六.css", 4)),
        );
        assert!(layers.rules.is_none() && layers.css.is_none());
        assert_eq!(
            reports,
            [
                Report::error(
                    EDITION_FILE_MISSING,
                    ProjectPath::new("kotomaki.toml"),
                    "CSS のファイル「四六.css」がありません",
                )
                .with_range(range(4)),
                Report::error(
                    EDITION_PATH_ABSOLUTE,
                    ProjectPath::new("kotomaki.toml"),
                    "注釈のファイル「/文庫.rules」は、絶対パスです。根からの相対パスで書いてください",
                )
                .with_range(range(5)),
            ]
        );
    }

    #[test]
    fn omitted_layers_are_empty_without_reports() {
        let (_temp, root) = project(&[]);
        let (layers, reports) = check_layers(&root, &setting(None, None));
        assert!(layers.rules.is_none() && layers.css.is_none());
        assert_eq!(reports, []);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;

        let (_temp, root) = project(&["判型/文庫.rules", "../共通/文庫.rules"]);
        symlink(root.join("判型"), root.join("リンク")).unwrap();
        symlink(root.join("判型/文庫.rules"), root.join("リンク.rules")).unwrap();
        symlink(&root, root.with_file_name("別名")).unwrap();
        for path in [
            "リンク.rules",
            "リンク/文庫.rules",
            "リンク/../判型/文庫.rules",
            "../別名/判型/文庫.rules",
        ] {
            assert_missing(&root, path);
        }
    }
}
