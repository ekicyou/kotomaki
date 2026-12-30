//! 実際のフォルダでの、根の判定から継承の列までの確認。

use std::collections::{BTreeMap, BTreeSet};
#[cfg(any(target_os = "linux", windows))]
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use kotomaki_core::project::{
    Config, EditionLayers, EditionSetting, Exclusion, Inheritance, Layer, LayerOrigin,
    LayerSetting, LocateError, Location, OpenError, Project, ReadingMode, ResolveError, locate,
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

/// 利用者が書く形のパス。Windows では、`canonicalize` が付ける `\\?\` を除く。
fn typed(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_str().unwrap().strip_prefix(r"\\?\").unwrap())
    } else {
        path.to_owned()
    }
}

/// フォルダへのリンクを作る。
#[cfg(unix)]
#[track_caller]
fn link_folder(original: &Path, link: &Path) {
    std::os::unix::fs::symlink(original, link).unwrap();
}

/// フォルダへのリンクを作る。シンボリックリンクと違い、ジャンクションは管理者の権限が要らない。
#[cfg(windows)]
#[track_caller]
fn link_folder(original: &Path, link: &Path) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    // `cmd` は `\\?\` を受け付けず、引用符の規則も `Command::arg` と違う。
    let paths = format!(
        "\"{}\" \"{}\"",
        typed(link).display(),
        typed(original).display()
    );
    let output = Command::new("cmd")
        .args(["/D", "/C", "mklink", "/J"])
        .raw_arg(paths)
        .output()
        .unwrap();
    assert!(output.status.success(), "{link:?}: {output:?}");
    assert!(link.is_symlink(), "{link:?}");
}

/// Unicode の文字列にできない1文字に `rest` をつないだ名前。
#[cfg(target_os = "linux")]
fn not_unicode(rest: &str) -> OsString {
    use std::os::unix::ffi::OsStringExt;

    OsString::from_vec([b"\xff", rest.as_bytes()].concat())
}

/// Unicode の文字列にできない1文字に `rest` をつないだ名前。
#[cfg(windows)]
fn not_unicode(rest: &str) -> OsString {
    use std::os::windows::ffi::OsStringExt;

    let unpaired_surrogate = 0xD800;
    let name: Vec<u16> = [unpaired_surrogate]
        .into_iter()
        .chain(rest.encode_utf16())
        .collect();
    OsString::from_wide(&name)
}

#[track_caller]
fn assert_through_link(target: &Path, expected: &Path) {
    match locate(target) {
        Err(LocateError::TargetThroughLink { link }) => assert_eq!(link, expected),
        Err(error) => panic!("{target:?}: {error:?}"),
        Ok(location) => panic!("{target:?}: {:?}", location.target),
    }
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
        ("_kotomaki.rules", ""),
        ("_kotomaki.css", ""),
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
fn inherited_rules_are_every_rules_file_in_path_order() {
    let (_temp, base) = tree(&[
        (
            "kotomaki.toml",
            "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n",
        ),
        ("文庫.rules", ""),
        ("_kotomaki.rules", ""),
        ("_kotomaki.css", ""),
        ("a-b/_kotomaki.rules", ""),
        ("a-b/010.md", ""),
        ("a/_kotomaki.rules", ""),
        ("a/_kotomaki.css", ""),
        ("a/資料/_kotomaki.rules", ""),
        ("b/_Kotomaki.rules", ""),
        ("_下書き/_kotomaki.rules", ""),
        ("別巻/kotomaki.toml", ""),
        ("別巻/_kotomaki.rules", ""),
    ]);
    let (project, _) = open(&base);

    assert_eq!(texts(project.text_files()), ["a-b/010.md"]);
    assert_eq!(
        texts(project.inherited_rules()),
        [
            "_kotomaki.rules",
            "a/_kotomaki.rules",
            "a/資料/_kotomaki.rules",
            "a-b/_kotomaki.rules",
        ]
    );
}

#[test]
fn resolve_file_starts_from_the_given_folder() {
    let (_temp, base) = tree(&[
        ("共通/人物.rules", ""),
        ("共通/用語/地名.rules", ""),
        ("作品/kotomaki.toml", ""),
        ("作品/人物.rules", ""),
        ("作品/第1部/人物.rules", ""),
        ("作品/第1部/010_序章/Names.rules", ""),
    ]);
    let (project, _) = open(&base.join("作品"));
    let resolve = |folder: &str, relative: &str| {
        let found = project.resolve_file(&ProjectPath::new(folder), relative);
        found.map(|path| path.as_str().to_owned())
    };

    for (folder, relative, expected) in [
        (".", "人物.rules", "人物.rules"),
        ("第1部", "人物.rules", "第1部/人物.rules"),
        ("第1部", "../人物.rules", "人物.rules"),
        ("第1部/010_序章", "../人物.rules", "第1部/人物.rules"),
        (
            "第1部",
            "./010_序章/Names.rules",
            "第1部/010_序章/Names.rules",
        ),
        ("第1部", "../../共通/人物.rules", "../共通/人物.rules"),
        ("../共通", "用語/地名.rules", "../共通/用語/地名.rules"),
        ("../共通/用語", "../人物.rules", "../共通/人物.rules"),
        ("../共通", "../作品/第1部/人物.rules", "第1部/人物.rules"),
    ] {
        assert_eq!(
            resolve(folder, relative),
            Ok(expected.to_owned()),
            "{folder} {relative}"
        );
    }
    for (relative, reason) in [
        ("/人物.rules", ResolveError::Absolute),
        ("\\人物.rules", ResolveError::Absolute),
        ("C:\\人物.rules", ResolveError::Absolute),
        ("C:/人物.rules", ResolveError::Absolute),
        ("..\\人物.rules", ResolveError::Backslash),
        ("010_序章\\Names.rules", ResolveError::Backslash),
        ("ない/a\\b.rules", ResolveError::Backslash),
        ("", ResolveError::Missing),
        ("ない.rules", ResolveError::Missing),
        ("地名.rules", ResolveError::Missing),
        ("010_序章", ResolveError::Missing),
        ("010_序章/", ResolveError::Missing),
        ("..", ResolveError::Missing),
        ("010_序章/names.rules", ResolveError::Missing),
        ("010_序章/Names.RULES", ResolveError::Missing),
    ] {
        assert_eq!(resolve("第1部", relative), Err(reason), "{relative}");
    }
}

#[test]
fn resolve_file_does_not_follow_links() {
    let (_temp, base) = tree(&[
        ("共通/人物.rules", ""),
        ("作品/kotomaki.toml", ""),
        ("作品/第1部/010.md", ""),
    ]);
    let root = base.join("作品");
    let part = root.join("第1部");
    link_folder(&base.join("共通"), &part.join("共通"));
    link_folder(&base.join("共通"), &part.join("フォルダ.rules"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("../../共通/人物.rules", part.join("人物.rules")).unwrap();
    let (project, _) = open(&root);

    for relative in ["共通/人物.rules", "フォルダ.rules", "人物.rules"] {
        assert_eq!(
            project.resolve_file(&ProjectPath::new("第1部"), relative),
            Err(ResolveError::Missing),
            "{relative}"
        );
    }
}

#[test]
fn edition_path_with_a_backslash_is_reported_as_missing() {
    let config = "[[edition]]\nname = \"文庫\"\nrules = '判型\\文庫.rules'\n";
    let (_temp, base) = tree(&[("kotomaki.toml", config), ("判型/文庫.rules", "")]);
    let (project, _) = open(&base);

    let (edition, reports) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(edition.rules, None);
    assert_eq!(
        codes(&reports),
        [("kotomaki.toml", "layout/edition-file-missing")]
    );
    assert_eq!(
        reports[0].message,
        "注釈のファイル「判型\\文庫.rules」がありません"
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

#[test]
fn linked_folders_are_reported_and_not_followed() {
    let (_temp, base) = tree(&[
        ("共通/010.md", ""),
        ("作品/kotomaki.toml", ""),
        ("作品/010_序章/010_出会い.md", ""),
    ]);
    let root = base.join("作品");
    let chapter = root.join("010_序章");
    let common = base.join("共通");
    link_folder(&chapter, &root.join("020_再録"));
    link_folder(&common, &root.join("_共通"));
    link_folder(&common, &chapter.join("付録"));
    link_folder(&root, &chapter.join("循環"));
    link_folder(&common, &chapter.join("_kotomaki.rules"));
    let (project, _) = open(&root);

    assert_eq!(texts(project.text_files()), ["010_序章/010_出会い.md"]);
    assert_eq!(
        codes(project.reports()),
        [
            ("010_序章/_kotomaki.rules", "layout/link"),
            ("010_序章/付録", "layout/link"),
            ("010_序章/循環", "layout/link"),
            ("020_再録", "layout/link"),
        ]
    );
    for report in project.reports() {
        assert_eq!(report.severity, Severity::Warning);
    }
    let Inheritance { rules, .. } =
        project.inheritance(&project.text_files()[0], None, &BTreeSet::new());
    assert_eq!(rules, []);
    for (path, reason) in [
        ("020_再録/010_出会い.md", Exclusion::Link),
        ("_共通/010.md", Exclusion::Underscore),
    ] {
        assert_eq!(project.select(&ProjectPath::new(path)), Err(reason));
    }
}

#[test]
fn edition_path_through_a_linked_folder_is_missing() {
    let config = r#"
[[edition]]
name = "リンク"
rules = "判型/文庫.rules"
css = "../共通/文庫.css"

[[edition]]
name = "実物"
rules = "資料/判型/文庫.rules"
css = "../資料/文庫.css"
"#;
    let (_temp, base) = tree(&[
        ("作品/kotomaki.toml", config),
        ("作品/資料/判型/文庫.rules", ""),
        ("資料/文庫.css", ""),
    ]);
    let root = base.join("作品");
    link_folder(&root.join("資料").join("判型"), &root.join("判型"));
    link_folder(&base.join("資料"), &base.join("共通"));
    let (project, _) = open(&root);
    let editions = &project.config().editions;

    let (EditionLayers { rules, css }, reports) = project.edition_layers(&editions[0]);
    assert_eq!((rules, css), (None, None));
    assert_eq!(
        codes(&reports),
        [("kotomaki.toml", "layout/edition-file-missing"); 2]
    );
    let (EditionLayers { rules, css }, reports) = project.edition_layers(&editions[1]);
    assert_eq!(texts(&rules), ["資料/判型/文庫.rules"]);
    assert_eq!(texts(&css), ["../資料/文庫.css"]);
    assert_eq!(reports, []);
}

#[test]
fn only_links_above_the_root_may_lead_to_the_target() {
    let (_temp, base) = novel();
    let root = base.join("作品");
    let shortcut = base.join("近道");
    let inner = root.join("別名");
    link_folder(&root, &shortcut);
    link_folder(&root.join("020_第一章"), &inner);

    for target in [
        inner.clone(),
        inner.join("010_出会い.md"),
        inner.join("020_別れ").join("010_朝.md"),
    ] {
        assert_through_link(&typed(&target), &typed(&inner));
    }

    let (project, target) = open(&typed(&shortcut).join("020_第一章").join("010_出会い.md"));
    assert_eq!(project.root(), root);
    assert_eq!(target.as_str(), "020_第一章/010_出会い.md");
    assert_eq!(project.select(&target).unwrap(), [&target]);
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn names_that_are_not_unicode_are_reported_and_left_out() {
    let config = "[[edition]]\nname = \"文庫\"\ncss = \"判型/\u{fffd}.css\"\n";
    let (_temp, base) = tree(&[
        ("kotomaki.toml", config),
        ("010_序章/010_出会い.md", ""),
        ("判型/", ""),
        ("_下書き/", ""),
    ]);
    let unnamed_text = base.join("010_序章").join(not_unicode(".md"));
    fs::write(&unnamed_text, "").unwrap();
    fs::write(base.join("判型").join(not_unicode(".css")), "").unwrap();
    fs::write(base.join("_下書き").join(not_unicode(".md")), "").unwrap();
    let unnamed_folder = base.join(not_unicode(""));
    fs::create_dir(&unnamed_folder).unwrap();
    fs::write(unnamed_folder.join("020.md"), "").unwrap();
    let (project, _) = open(&base);

    assert_eq!(texts(project.text_files()), ["010_序章/010_出会い.md"]);
    assert_eq!(
        codes(project.reports()),
        [
            (".", "layout/not-unicode"),
            ("010_序章", "layout/not-unicode"),
            ("判型", "layout/not-unicode"),
        ]
    );
    for report in project.reports() {
        assert_eq!(report.severity, Severity::Error);
    }
    let (edition, reports) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(edition.css, None);
    assert_eq!(
        codes(&reports),
        [("kotomaki.toml", "layout/edition-file-missing")]
    );
    for target in [unnamed_text, unnamed_folder.join("020.md")] {
        match locate(&target) {
            Err(LocateError::TargetNotUnicode) => {}
            Err(error) => panic!("{target:?}: {error:?}"),
            Ok(location) => panic!("{target:?}: {:?}", location.target),
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linked_files_are_not_used_anywhere() {
    use std::os::unix::fs::symlink;

    let config = r#"
[[edition]]
name = "文庫"
rules = "文庫.rules"
css = "../共通/文庫.css"
"#;
    let (_temp, base) = tree(&[
        ("共通/本物.css", ""),
        ("共通/本物.rules", ""),
        ("作品/kotomaki.toml", config),
        ("作品/_kotomaki.css", ""),
        ("作品/010_序章/010_出会い.md", ""),
    ]);
    let root = base.join("作品");
    let chapter = root.join("010_序章");
    symlink("本物.css", base.join("共通/文庫.css")).unwrap();
    symlink("../共通/本物.rules", root.join("文庫.rules")).unwrap();
    symlink("../共通/本物.rules", root.join("_kotomaki.rules")).unwrap();
    symlink("../_kotomaki.css", chapter.join("_kotomaki.css")).unwrap();
    symlink("010_出会い.md", chapter.join("020_再会.md")).unwrap();
    symlink("ない.md", chapter.join("030_別れ.md")).unwrap();
    symlink("010_出会い.md", chapter.join("_メモ.md")).unwrap();
    let (project, _) = open(&root);

    assert_eq!(texts(project.text_files()), ["010_序章/010_出会い.md"]);
    assert_eq!(
        codes(project.reports()),
        [
            ("010_序章/020_再会.md", "layout/link"),
            ("010_序章/030_別れ.md", "layout/link"),
            ("010_序章/_kotomaki.css", "layout/link"),
            ("_kotomaki.rules", "layout/link"),
            ("文庫.rules", "layout/link"),
        ]
    );
    let (edition, reports) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(
        codes(&reports),
        [("kotomaki.toml", "layout/edition-file-missing"); 2]
    );
    let Inheritance { rules, css } =
        project.inheritance(&project.text_files()[0], Some(&edition), &BTreeSet::new());
    assert_eq!(rules, []);
    assert_eq!(layers(&css), [("_kotomaki.css", LayerOrigin::Folder)]);
    let link = chapter.join("020_再会.md");
    assert_through_link(&link, &link);
}

#[cfg(windows)]
#[test]
fn target_in_another_case_gets_the_names_on_the_disk() {
    let (temp, base) = tree(&[
        ("Sakuhin/kotomaki.toml", ""),
        ("Sakuhin/Chapter/Morning.md", ""),
        ("Sakuhin/Chapter/Night.md", ""),
    ]);
    let folder = temp.path().join("SAKUHIN").join("chapter");

    for (given, path, files) in [
        (
            folder.join("MORNING.MD"),
            "Chapter/Morning.md",
            &["Chapter/Morning.md"][..],
        ),
        (
            folder,
            "Chapter",
            &["Chapter/Morning.md", "Chapter/Night.md"],
        ),
    ] {
        let (project, target) = open(&given);
        assert_eq!(project.root(), base.join("Sakuhin"));
        assert_eq!(target.as_str(), path);
        assert_eq!(texts(project.select(&target).unwrap()), files);
    }
}

#[cfg(windows)]
#[test]
fn every_listed_file_opens_from_a_verbatim_root() {
    let (_temp, base) = novel();
    let (project, target) = open(&typed(&base.join("作品")));
    assert!(project.root().to_str().unwrap().starts_with(r"\\?\"));

    let read = |path: &ProjectPath| match fs::read_to_string(project.real_path(path)) {
        Ok(content) => content,
        Err(error) => panic!("{path:?}: {error}"),
    };
    let (edition, reports) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(reports, []);
    let files = project.select(&target).unwrap();
    assert_eq!(files.len(), 4);
    for file in files {
        read(file);
        let Inheritance { rules, css } =
            project.inheritance(file, Some(&edition), &BTreeSet::new());
        assert!(rules.len() >= 2 && css.len() >= 2, "{file:?}");
        for layer in rules.iter().chain(&css) {
            read(&layer.path);
        }
    }
    assert_eq!(read(&ProjectPath::new("010_序章.md")), "序章の本文");
    let css = edition.css.unwrap();
    assert_eq!(css.as_str(), "../共通/文庫.css");
    assert_eq!(read(&css), "共通の CSS");
}
