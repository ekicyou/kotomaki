//! 実際のフォルダでの、根の判定から継承の列までの確認。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use kotomaki_core::project::{
    Config, EditionLayers, EditionSetting, Exclusion, Inheritance, Layer, LayerOrigin,
    LayerSetting, LocateError, Location, OpenError, Project, ReadingMode, locate,
};
use kotomaki_core::report::{ProjectPath, Report, Severity};
use tempfile::TempDir;

/// パスと中身の組から、一時フォルダの中にファイルを作る。`/` で終わるパスはフォルダとする。
fn tree(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    for (path, content) in files {
        let mut real = base.clone();
        real.extend(path.split('/'));
        if path.ends_with('/') {
            fs::create_dir_all(real).unwrap();
        } else {
            fs::create_dir_all(real.parent().unwrap()).unwrap();
            fs::write(real, content).unwrap();
        }
    }
    (temp, base)
}

/// 対象から根を探して開く。
#[track_caller]
fn open(target: &Path) -> (Project, ProjectPath) {
    let Location { root, target } = match locate(target) {
        Ok(location) => location,
        Err(error) => panic!("{target:?}: {error:?}"),
    };
    match Project::open(&root) {
        Ok(project) => (project, target),
        Err(error) => panic!("{root:?}: {error:?}"),
    }
}

#[track_caller]
fn open_error(root: &Path) -> OpenError {
    match Project::open(root) {
        Ok(_) => panic!("{root:?} を開けた"),
        Err(error) => error,
    }
}

fn texts<'a>(paths: impl IntoIterator<Item = &'a ProjectPath>) -> Vec<&'a str> {
    paths.into_iter().map(ProjectPath::as_str).collect()
}

fn codes(reports: &[Report]) -> Vec<(&str, &str)> {
    reports
        .iter()
        .map(|report| (report.path.as_str(), report.code.as_str()))
        .collect()
}

fn layers(column: &[Layer]) -> Vec<(&str, LayerOrigin)> {
    column
        .iter()
        .map(|layer| (layer.path.as_str(), layer.origin))
        .collect()
}

/// フォルダの下にあるすべてのパスと、ファイルの中身。フォルダは `None`。
fn snapshot(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(snapshot(&path));
            found.insert(path, None);
        } else {
            let content = fs::read(&path).unwrap();
            found.insert(path, Some(content));
        }
    }
    found
}

const NOVEL: &str = r#"[body]
reading = "novel"

[[edition]]
name = "文庫"
rules = "判型/文庫.rules"
css = "../共通/文庫.css"

[[edition]]
name = "試し刷り"
css = "判型/試し刷り.css"
"#;

fn novel() -> (TempDir, PathBuf) {
    tree(&[
        ("共通/文庫.css", "共通の CSS"),
        ("作品/kotomaki.toml", NOVEL),
        ("作品/_kotomaki.rules", ""),
        ("作品/_kotomaki.css", ""),
        ("作品/判型/文庫.rules", ""),
        ("作品/030_あとがき.md", ""),
        ("作品/010_序章.md", "序章の本文"),
        ("作品/020_第一章/_メモ.md", ""),
        ("作品/020_第一章/020_別れ/_kotomaki.rules", ""),
        ("作品/020_第一章/020_別れ/_kotomaki.css", ""),
        ("作品/020_第一章/020_別れ/010_朝.md", ""),
        ("作品/020_第一章/010_出会い.md", ""),
    ])
}

#[test]
fn any_target_opens_the_same_project() {
    let (_temp, base) = novel();
    let root = base.join("作品");
    let chapter = root.join("020_第一章");

    for (target, expected) in [
        (root.clone(), "."),
        (chapter.clone(), "020_第一章"),
        (chapter.join("010_出会い.md"), "020_第一章/010_出会い.md"),
    ] {
        let (project, target) = open(&target);
        assert_eq!(target.as_str(), expected);
        assert_eq!(project.root(), root);
        assert_eq!(
            texts(project.text_files()),
            [
                "010_序章.md",
                "020_第一章/010_出会い.md",
                "020_第一章/020_別れ/010_朝.md",
                "030_あとがき.md",
            ]
        );
        assert_eq!(project.reports(), []);
    }
}

#[test]
fn folder_without_config_has_no_root() {
    let (_temp, base) = tree(&[("010.md", "")]);

    match locate(&base) {
        Err(LocateError::RootNotFound { start }) => assert_eq!(start, base),
        Err(error) => panic!("{error:?}"),
        Ok(location) => panic!("{:?}", location.root),
    }
}

#[test]
fn config_is_available_from_the_project() {
    let (_temp, base) = novel();
    let (project, _) = open(&base.join("作品"));

    let Config { reading, editions } = project.config();
    assert_eq!(*reading, ReadingMode::Novel);
    let names: Vec<&str> = editions
        .iter()
        .map(|edition| edition.name.as_str())
        .collect();
    assert_eq!(names, ["文庫", "試し刷り"]);
    let LayerSetting { path, range } = editions[0].rules.as_ref().unwrap();
    assert_eq!(path, "判型/文庫.rules");
    assert_eq!((range.start.line, range.start.column), (6, 9));
}

#[test]
fn empty_config_reads_as_technical() {
    let (_temp, base) = tree(&[("kotomaki.toml", "")]);
    let (project, _) = open(&base);

    assert_eq!(project.config().reading, ReadingMode::Technical);
    assert!(project.config().editions.is_empty());
    assert!(project.text_files().is_empty());
    assert!(project.reports().is_empty());
}

#[test]
fn reports_of_config_and_listing_are_sorted_together() {
    let (_temp, base) = tree(&[
        ("kotomaki.toml", "author = \"\"\n"),
        ("2_再会.md", ""),
        ("10_別れ.md", ""),
        ("付録/_Kotomaki.css", ""),
        ("別巻/kotomaki.toml", "["),
        ("別巻/010.md", ""),
    ]);
    let (project, _) = open(&base);

    assert_eq!(texts(project.text_files()), ["10_別れ.md", "2_再会.md"]);
    assert_eq!(
        codes(project.reports()),
        [
            (".", "layout/uneven-digits"),
            ("kotomaki.toml", "layout/config-unknown-key"),
            ("付録/_Kotomaki.css", "layout/misnamed-file"),
            ("別巻", "layout/nested-project"),
        ]
    );
}

#[test]
fn config_error_returns_only_the_config_reports() {
    let (_temp, base) = tree(&[
        ("kotomaki.toml", "author = \"\"\n[body]\nreading = \"詩\"\n"),
        ("2_再会.md", ""),
        ("10_別れ.md", ""),
    ]);

    match open_error(&base) {
        OpenError::Config(reports) => {
            assert_eq!(
                codes(&reports),
                [
                    ("kotomaki.toml", "layout/config-unknown-key"),
                    ("kotomaki.toml", "layout/config-value"),
                ]
            );
            assert_eq!(reports[1].severity, Severity::Error);
        }
        error => panic!("{error:?}"),
    }
}

#[test]
fn unreadable_config_is_not_a_config_error() {
    let (_temp, base) = tree(&[("設定なし/010.md", ""), ("フォルダ/kotomaki.toml/", "")]);

    for folder in ["設定なし", "フォルダ"] {
        let error = open_error(&base.join(folder));
        assert!(
            matches!(error, OpenError::Unreadable(_)),
            "{folder}: {error:?}"
        );
    }
}

#[test]
fn select_narrows_to_the_target() {
    let (_temp, base) = novel();
    let (project, target) = open(&base.join("作品").join("020_第一章"));

    assert_eq!(
        texts(project.select(&target).unwrap()),
        ["020_第一章/010_出会い.md", "020_第一章/020_別れ/010_朝.md"]
    );
    let file = target.join("010_出会い.md");
    assert_eq!(project.select(&file).unwrap(), [&file]);
    assert_eq!(
        project.select(&ProjectPath::root()).unwrap().len(),
        project.text_files().len()
    );
    for (path, reason) in [
        ("020_第一章/_メモ.md", Exclusion::Underscore),
        ("判型/文庫.rules", Exclusion::NotMarkdown),
        ("040.md", Exclusion::NotListed),
    ] {
        assert_eq!(project.select(&ProjectPath::new(path)), Err(reason));
    }
}

#[test]
fn inheritance_follows_folders_editions_and_stops() {
    let (_temp, base) = novel();
    let (project, _) = open(&base.join("作品"));
    let file = ProjectPath::new("020_第一章/020_別れ/010_朝.md");
    let near = "020_第一章/020_別れ/_kotomaki.rules";
    let folder_css = [
        ("_kotomaki.css", LayerOrigin::Folder),
        ("020_第一章/020_別れ/_kotomaki.css", LayerOrigin::Folder),
    ];

    let Inheritance { rules, css } = project.inheritance(&file, None, &BTreeSet::new());
    assert_eq!(
        layers(&rules),
        [
            ("_kotomaki.rules", LayerOrigin::Folder),
            (near, LayerOrigin::Folder),
        ]
    );
    assert_eq!(layers(&css), folder_css);

    let (edition, reports) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(reports, []);
    let stops = BTreeSet::from([ProjectPath::new(near)]);
    let Inheritance { rules, css } = project.inheritance(&file, Some(&edition), &stops);
    assert_eq!(
        layers(&rules),
        [
            (near, LayerOrigin::Folder),
            ("判型/文庫.rules", LayerOrigin::Edition),
        ]
    );
    assert_eq!(
        layers(&css),
        [
            folder_css[0],
            folder_css[1],
            ("../共通/文庫.css", LayerOrigin::Edition),
        ]
    );
}

#[test]
fn missing_edition_file_is_not_in_the_project_reports() {
    let (_temp, base) = novel();
    let (project, _) = open(&base.join("作品"));

    assert_eq!(project.reports(), []);
    let setting: &EditionSetting = &project.config().editions[1];
    let (EditionLayers { rules, css }, reports) = project.edition_layers(setting);
    assert_eq!((rules, css), (None, None));
    assert_eq!(
        codes(&reports),
        [("kotomaki.toml", "layout/edition-file-missing")]
    );
}

#[test]
fn real_path_opens_files_in_and_out_of_the_root() {
    let (_temp, base) = novel();
    let (project, _) = open(&base.join("作品"));

    for (path, content) in [
        ("010_序章.md", "序章の本文"),
        ("../共通/文庫.css", "共通の CSS"),
    ] {
        let real = project.real_path(&ProjectPath::new(path));
        assert_eq!(fs::read_to_string(real).unwrap(), content, "{path}");
    }
}

#[test]
fn reading_a_project_changes_no_file() {
    let (_temp, base) = novel();
    let before = snapshot(&base);

    let (project, target) = open(&base.join("作品"));
    for setting in &project.config().editions {
        let (edition, _) = project.edition_layers(setting);
        for file in project.select(&target).unwrap() {
            project.inheritance(file, Some(&edition), &BTreeSet::new());
        }
    }

    assert_eq!(snapshot(&base), before);
}
