//! 注釈ファイルの集まりを読み、継承の列ごとに重ねた定義の一覧を、公開の項目だけで確かめる。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::{fs, io};

use kotomaki_core::project::{EditionLayers, Layer, LayerOrigin, Project};
use kotomaki_core::report::{ProjectPath, Report};
use kotomaki_rules::overlay::{DefinitionList, EntryId, EntryState, LayerKind, Target};
use kotomaki_rules::ruleset::RuleSet;
use kotomaki_rules::source::{FsRuleSource, ResolveError, RuleSource};
use kotomaki_rules::syntax::{RuleFile, parse_file};
use tempfile::TempDir;

const ROOT: &str = "_kotomaki.rules";

/// メモリの上の注釈ファイル。
struct Memory(BTreeMap<ProjectPath, String>);

impl RuleSource for Memory {
    fn read(&self, path: &ProjectPath) -> io::Result<Vec<u8>> {
        let text = self.0.get(path).ok_or(io::ErrorKind::NotFound)?;
        Ok(text.clone().into_bytes())
    }

    fn resolve(&self, folder: &ProjectPath, relative: &str) -> Result<ProjectPath, ResolveError> {
        let path = folder.join(relative);
        let found = self.0.contains_key(&path);
        found.then_some(path).ok_or(ResolveError::Missing)
    }
}

/// メモリの上の注釈ファイルと、`_kotomaki.rules` だけを空のファイルとして置いたプロジェクト。
struct Work {
    _temp: TempDir,
    project: Project,
    source: Memory,
}

impl Work {
    fn new(files: &[(&str, &str)]) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        write(&root, "kotomaki.toml", "");
        for (path, _) in files {
            if Path::new(path).ends_with(ROOT) {
                write(&root, path, "");
            }
        }
        let texts = files.iter();
        let texts = texts.map(|&(path, text)| (ProjectPath::new(path), text.to_owned()));
        Self {
            _temp: temp,
            project: Project::open(&root).unwrap(),
            source: Memory(texts.collect()),
        }
    }

    fn load(&self, editions: &[&str], builtin: Option<RuleFile>) -> RuleSet {
        let editions: Vec<_> = editions.iter().map(|path| edition(path)).collect();
        let editions: Vec<_> = editions.iter().collect();
        RuleSet::load(&self.project, &self.source, &editions, builtin)
    }

    /// 本文のファイル `file` の注釈の列。
    fn chain(&self, set: &RuleSet, file: &str, selected: Option<&str>) -> Vec<Layer> {
        let selected = selected.map(edition);
        let file = ProjectPath::new(file);
        let inheritance = self
            .project
            .inheritance(&file, selected.as_ref(), set.stops());
        inheritance.rules
    }
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn edition(rules: &str) -> EditionLayers {
    EditionLayers {
        rules: Some(ProjectPath::new(rules)),
        css: None,
    }
}

fn builtin(text: &str) -> Option<RuleFile> {
    let file = parse_file(&ProjectPath::new("組み込み"), text.as_bytes());
    assert_eq!(file.reports, []);
    Some(file)
}

/// 重ねた順の定義の、層の番号・ファイル・行・定義名。
fn entries(list: &DefinitionList) -> Vec<String> {
    let entries = list.entries.iter().map(|entry| {
        let file = entry.origin.file.as_ref();
        let file = file.map_or("組み込み", ProjectPath::as_str);
        let name = entry.definition.definition.name.as_str();
        format!("{} {file}:{} {name}", entry.layer, entry.origin.line)
    });
    entries.collect()
}

/// 層の種類と、層のファイル。
fn layers(list: &DefinitionList) -> Vec<(LayerKind, Vec<&str>)> {
    let layers = list.layers.iter().map(|layer| {
        let files = layer.files.iter().map(|file| file.path.as_str());
        (layer.kind, files.collect())
    });
    layers.collect()
}

fn targets(list: &DefinitionList, name: &str) -> Vec<Target> {
    let entry = list.effective(name).unwrap();
    entry.references.iter().map(|used| used.target).collect()
}

/// 報告の種別・ファイル・行。
fn reports(reports: &[Report]) -> Vec<String> {
    let reports = reports.iter().map(|report| {
        let line = report.range.unwrap().start.line;
        format!("{} {}:{line}", report.code.as_str(), report.path.as_str())
    });
    reports.collect()
}

#[test]
fn included_definitions_are_in_the_layer_of_the_file_that_includes_them() {
    let work = Work::new(&[
        (
            ROOT,
            "a : 主役 :\n@include \"人物/主役.rules\"\nb : \"b\" :\n@include \"共通.rules\"\nc : \"c\" :",
        ),
        (
            "人物/主役.rules",
            "主役 : \"岡本\" :\n@include \"../共通.rules\"\n主役 : 主役 | \"保本\" :",
        ),
        ("共通.rules", "s : \"s\" :"),
        (
            "本文/_kotomaki.rules",
            "d : \"d\" :\n@include \"../共通.rules\"",
        ),
    ]);
    let mut set = work.load(&[], None);
    assert_eq!(set.reports(), []);
    let chain = work.chain(&set, "本文/第1話.md", None);
    let list = set.definitions(&chain);
    assert_eq!(
        entries(&list),
        [
            "1 _kotomaki.rules:1 a",
            "1 人物/主役.rules:1 主役",
            "1 共通.rules:1 s",
            "1 人物/主役.rules:3 主役",
            "1 _kotomaki.rules:3 b",
            "1 _kotomaki.rules:5 c",
            "2 本文/_kotomaki.rules:1 d",
            "2 共通.rules:1 s",
        ]
    );
    assert_eq!(
        layers(&list),
        [
            (LayerKind::Builtin, vec![]),
            (
                LayerKind::Folder,
                vec![ROOT, "人物/主役.rules", "共通.rules"]
            ),
            (
                LayerKind::Folder,
                vec!["本文/_kotomaki.rules", "共通.rules"]
            ),
        ]
    );
    let sites = list.entries[2].origin.includes.iter();
    let sites: Vec<_> = sites.map(|site| (site.file.as_str(), site.line)).collect();
    assert_eq!(sites, [(ROOT, 2), ("人物/主役.rules", 2)]);
    assert_eq!(targets(&list, "a"), [Target::Entry(EntryId(3))]);
    assert_eq!(list.reports, []);
}

#[test]
fn an_include_that_fails_leaves_the_other_definitions() {
    let work = Work::new(&[
        (
            ROOT,
            "@include \"../共通/用語.rules\"\n@include \"ない.rules\"\na : 用語 :\nb : 誤字 :",
        ),
        (
            "../共通/用語.rules",
            "@include \"輪.rules\"\n用語 : \"養生所\" :",
        ),
        ("../共通/輪.rules", "輪 : \"輪\" :\n@include \"用語.rules\""),
    ]);
    let mut set = work.load(&[], None);
    assert_eq!(
        reports(&set.reports()),
        [
            "rules/include-cycle ../共通/輪.rules:2",
            "rules/include-missing _kotomaki.rules:2",
        ]
    );
    let chain = work.chain(&set, "第1話.md", None);
    let list = set.definitions(&chain);
    assert_eq!(
        entries(&list),
        [
            "1 ../共通/輪.rules:1 輪",
            "1 ../共通/用語.rules:2 用語",
            "1 _kotomaki.rules:3 a",
            "1 _kotomaki.rules:4 b",
        ]
    );
    assert_eq!(
        reports(&list.reports),
        ["rules/undefined-name _kotomaki.rules:4"]
    );
}

#[test]
fn stopping_the_inheritance_keeps_the_builtin_and_edition_layers() {
    let work = Work::new(&[
        (ROOT, "a : \"a\" :"),
        ("外伝/_kotomaki.rules", "@no-inherit\nb : \"b\" :"),
        ("外伝/後編/_kotomaki.rules", "c : \"c\" :"),
        (
            "本編/_kotomaki.rules",
            "@include \"../人物.rules\"\nd : \"d\" :",
        ),
        ("人物.rules", "@no-inherit\ne : \"e\" :"),
        ("文庫.rules", "@no-inherit\nf : \"f\" :"),
    ]);
    let mut set = work.load(&["文庫.rules"], builtin("kanji : /[一-龠]/ :"));
    assert_eq!(
        reports(&set.reports()),
        [
            "rules/no-inherit-ineffective 人物.rules:1",
            "rules/no-inherit-ineffective 文庫.rules:1",
        ]
    );

    let chain = work.chain(&set, "外伝/後編/第1話.md", Some("文庫.rules"));
    let stopped = set.definitions(&chain);
    assert_eq!(
        entries(&stopped),
        [
            "0 組み込み:1 kanji",
            "1 外伝/_kotomaki.rules:2 b",
            "2 外伝/後編/_kotomaki.rules:1 c",
            "3 文庫.rules:2 f",
        ]
    );
    let kinds: Vec<_> = stopped.entries.iter().map(|entry| entry.kind).collect();
    use LayerKind::{Builtin, Edition, Folder};
    assert_eq!(kinds, [Builtin, Folder, Folder, Edition]);

    let chain = work.chain(&set, "本編/第1話.md", Some("文庫.rules"));
    assert_eq!(
        entries(&set.definitions(&chain)),
        [
            "0 組み込み:1 kanji",
            "1 _kotomaki.rules:1 a",
            "2 人物.rules:2 e",
            "2 本編/_kotomaki.rules:2 d",
            "3 文庫.rules:2 f",
        ]
    );
}

#[test]
fn a_file_in_both_roles_makes_two_layers() {
    let work = Work::new(&[
        (ROOT, "z : \"z\" :"),
        (
            "外伝/_kotomaki.rules",
            "@no-inherit\n@include \"人物.rules\"\nx : \"外伝\" : priority=2",
        ),
        ("外伝/人物.rules", "y : \"y\" :"),
        ("外伝/後編/_kotomaki.rules", "x : x | \"後編\" :"),
    ]);
    let selected = "外伝/_kotomaki.rules";
    let mut set = work.load(&[selected], None);
    assert_eq!(set.reports(), []);
    let chain = work.chain(&set, "外伝/後編/第1話.md", Some(selected));
    let list = set.definitions(&chain);
    use LayerKind::{Builtin, Edition, Folder};
    let twice = vec![selected, "外伝/人物.rules"];
    assert_eq!(
        layers(&list),
        [
            (Builtin, vec![]),
            (Folder, twice.clone()),
            (Folder, vec!["外伝/後編/_kotomaki.rules"]),
            (Edition, twice),
        ]
    );
    let entries: Vec<_> = list
        .entries
        .iter()
        .map(|entry| {
            let name = entry.definition.definition.name.as_str();
            (name, entry.layer, entry.kind, entry.priority, entry.state)
        })
        .collect();
    use EntryState::{Effective, Redefined};
    assert_eq!(
        entries,
        [
            ("y", 1, Folder, 0, Redefined),
            ("x", 1, Folder, 2, Redefined),
            ("x", 2, Folder, 0, Redefined),
            ("y", 3, Edition, 0, Effective),
            ("x", 3, Edition, 2, Effective),
        ]
    );
}

#[test]
fn builtin_names_are_known_with_and_without_their_definitions() {
    let own = "line_start_prohibited : line_start_prohibited not-in=(\"ー\" | \"ッ\") :";
    let text = format!("a : kanji :\n{own}\nb : line_start_prohibited :");
    let work = Work::new(&[(ROOT, &text)]);

    let mut set = work.load(&[], None);
    let chain = work.chain(&set, "第1話.md", None);
    let list = set.definitions(&chain);
    assert_eq!(list.reports, []);
    assert!(list.entries.iter().all(|entry| entry.evaluable));
    assert_eq!(targets(&list, "a"), [Target::BuiltinWithoutBody]);
    assert_eq!(
        targets(&list, "line_start_prohibited"),
        [Target::BuiltinWithoutBody]
    );
    assert_eq!(targets(&list, "b"), [Target::Entry(EntryId(1))]);

    let given = builtin("kanji : /[一-龠]/ :\nline_start_prohibited : \"、\" | \"ー\" :");
    let mut set = work.load(&[], given);
    let list = set.definitions(&chain);
    assert_eq!(list.reports, []);
    assert_eq!(targets(&list, "a"), [Target::Entry(EntryId(0))]);
    assert_eq!(
        targets(&list, "line_start_prohibited"),
        [Target::Entry(EntryId(1))]
    );
    assert_eq!(list.entries[1].state, EntryState::Redefined);
    assert_eq!(targets(&list, "b"), [Target::Entry(EntryId(3))]);
}

#[test]
fn the_same_chain_returns_the_same_list() {
    let work = Work::new(&[
        (ROOT, "a : \"a\" :"),
        ("本文/_kotomaki.rules", "b : \"b\" :"),
    ]);
    let mut set = work.load(&[ROOT], None);
    let mut list = |file, selected| {
        let chain = work.chain(&set, file, selected);
        set.definitions(&chain)
    };
    let first = list("本文/第1話.md", None);
    let above = list("第1話.md", None);
    let selected = list("本文/第1話.md", Some(ROOT));
    assert!(Arc::ptr_eq(&first, &list("本文/第2話.md", None)));
    assert!(Arc::ptr_eq(&first, &list("本文/付録/第3話.md", None)));
    assert_eq!(entries(&above), ["1 _kotomaki.rules:1 a"]);
    assert_eq!(selected.entries.len(), 3);

    let alone = |origin| {
        let path = ProjectPath::new(ROOT);
        [Layer { path, origin }]
    };
    let folder = set.definitions(&alone(LayerOrigin::Folder));
    let edition = set.definitions(&alone(LayerOrigin::Edition));
    assert!(Arc::ptr_eq(&above, &folder));
    assert_eq!(edition.entries[0].kind, LayerKind::Edition);
}

#[test]
fn two_runs_return_equal_lists_and_reports() {
    let work = Work::new(&[
        (
            ROOT,
            "@include \"人物.rules\"\nあ : い :\nい : う :\nう : あ :\nx : 誤字 y :\ny : \"y\" :\n誤り",
        ),
        ("人物.rules", "@include \"_kotomaki.rules\"\nz : x :"),
        ("本文/_kotomaki.rules", "@no-inherit\n@no-inherit\ny : y :"),
        ("文庫.rules", "x : \"x\" :\n@include \"ない.rules\""),
        ("A5.rules", "@include \"文庫.rules\"\nx : x :"),
    ]);
    let run = |editions: [&str; 2]| {
        let mut set = work.load(&editions, None);
        let mut lists = Vec::new();
        for file in ["第1話.md", "本文/第1話.md"] {
            for selected in [None, Some("文庫.rules"), Some("A5.rules")] {
                let chain = work.chain(&set, file, selected);
                lists.push(set.definitions(&chain));
            }
        }
        (set.reports(), lists)
    };
    let first = run(["文庫.rules", "A5.rules"]);
    assert_eq!(first.0.len(), 4);
    assert!(first.1.iter().any(|list| !list.reports.is_empty()));
    assert_eq!(first, run(["文庫.rules", "A5.rules"]));
    assert_eq!(first, run(["A5.rules", "文庫.rules"]));
}

#[test]
fn a_file_that_is_not_an_entry_makes_a_layer_without_definitions() {
    let work = Work::new(&[
        (ROOT, "@include \"人物.rules\"\na : \"a\" :"),
        ("人物.rules", "b : \"b\" :"),
    ]);
    let mut set = work.load(&[], None);
    let mut chain = work.chain(&set, "第1話.md", None);
    for (at, path) in ["人物.rules", "ない.rules"].into_iter().enumerate() {
        let path = ProjectPath::new(path);
        let origin = LayerOrigin::Folder;
        chain.insert(at, Layer { path, origin });
    }
    let list = set.definitions(&chain);
    assert_eq!(
        entries(&list),
        ["3 人物.rules:1 b", "3 _kotomaki.rules:2 a"]
    );
    assert_eq!(list.layers[1].files, []);
    assert_eq!(list.layers[2].files, []);
    assert_eq!(list.layers.len(), 4);

    let empty = set.definitions(&[]);
    assert_eq!(layers(&empty), [(LayerKind::Builtin, vec![])]);
    assert_eq!(empty.entries, []);
}

#[test]
fn files_on_disk_are_layered_for_each_text_file() {
    let temp = tempfile::tempdir().unwrap();
    let base = fs::canonicalize(temp.path()).unwrap();
    for (path, text) in [
        (
            "作品/kotomaki.toml",
            "[[edition]]\nname = \"文庫\"\nrules = \"判型/文庫.rules\"\n",
        ),
        (
            "作品/_kotomaki.rules",
            "@include \"../共通/用語.rules\"\n主役 : 用語 | \"岡本\" :\n",
        ),
        ("作品/本編/第1話.md", "本文\n"),
        ("作品/外伝/_kotomaki.rules", "@no-inherit\n"),
        ("作品/外伝/第1話.md", "本文\n"),
        ("作品/判型/文庫.rules", "主役 : :\r\n"),
        ("共通/用語.rules", "\u{feff}用語 : \"養生所\" :\r\n"),
    ] {
        write(&base, path, text);
    }
    let project = Project::open(&base.join("作品")).unwrap();
    let (edition, missing) = project.edition_layers(&project.config().editions[0]);
    assert_eq!(missing, []);
    let mut set = RuleSet::load(&project, &FsRuleSource::new(&project), &[&edition], None);
    assert_eq!(set.reports(), []);

    let mut found = BTreeMap::new();
    for file in project.text_files() {
        let chain = project.inheritance(file, Some(&edition), set.stops());
        let list = set.definitions(&chain.rules);
        assert_eq!(list.reports, []);
        found.insert(file.as_str(), entries(&list));
    }
    let expected = BTreeMap::from([
        (
            "本編/第1話.md",
            vec![
                "1 ../共通/用語.rules:1 用語".to_owned(),
                "1 _kotomaki.rules:2 主役".to_owned(),
                "2 判型/文庫.rules:1 主役".to_owned(),
            ],
        ),
        ("外伝/第1話.md", vec!["2 判型/文庫.rules:1 主役".to_owned()]),
    ]);
    assert_eq!(found, expected);
}
