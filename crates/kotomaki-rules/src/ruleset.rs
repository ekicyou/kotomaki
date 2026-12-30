//! 注釈ファイルの集まりを読み、include を展開する。

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kotomaki_core::project::{EditionLayers, Layer, LayerOrigin, Project};
use kotomaki_core::report::{ProjectPath, Related, Report, sort_reports};

use crate::codes::{
    INCLUDE_CYCLE, INCLUDE_MISSING, INCLUDE_PATH, NO_INHERIT_DUPLICATE, NO_INHERIT_INEFFECTIVE,
    RuleCode, UNREADABLE_FILE,
};
use crate::overlay::{DefinitionList, IncludeSite, LayerFile, LayerInfo, LayerKind, overlay};
use crate::source::{ResolveError, RuleSource};
use crate::syntax::{LineKind, RuleFile, parse_file};
use crate::writer::include_path_problem;

/// プロジェクトの注釈ファイルの集まり。`load` の後は、ファイルを読み直さない。
pub struct RuleSet {
    builtin: Option<RuleFile>,
    files: BTreeMap<ProjectPath, Loaded>,
    /// 入口のファイルごとの、展開した結果。
    layers: BTreeMap<ProjectPath, Vec<LayerFile>>,
    stops: BTreeSet<ProjectPath>,
    reports: Vec<Report>,
    /// 継承の列ごとの、重ねた結果。
    lists: HashMap<Vec<(ProjectPath, LayerKind)>, Arc<DefinitionList>>,
}

struct Loaded {
    /// 開けなかったファイルでは `None`。
    file: Option<RuleFile>,
    /// 取り込み先が見つかった行と、その取り込み先。書かれた順。
    includes: Vec<(IncludeSite, ProjectPath)>,
}

/// 循環を作る取り込みの行（ファイルと行の番号）と、循環する取り込みの行の並び。
///
/// 並びは、入口によって違うことがある。パスの順で最も前の入口のものを使う。
type Cycles = BTreeMap<(ProjectPath, usize), Vec<IncludeSite>>;

impl RuleSet {
    /// すべての `_kotomaki.rules` と `editions` の注釈ファイルを入口に、取り込みをたどって読む。
    ///
    /// 出力の設定のパスの誤りは、`Project::edition_layers` が報告する。
    pub fn load(
        project: &Project,
        source: &dyn RuleSource,
        editions: &[&EditionLayers],
        builtin: Option<RuleFile>,
    ) -> RuleSet {
        let inherited: BTreeSet<&ProjectPath> = project.inherited_rules().collect();
        let selected = editions.iter().filter_map(|layers| layers.rules.as_ref());
        let entries: BTreeSet<&ProjectPath> = inherited.iter().copied().chain(selected).collect();

        let mut reports = Vec::new();
        let mut files = BTreeMap::new();
        let mut waiting: Vec<ProjectPath> = entries.iter().copied().cloned().collect();
        while let Some(path) = waiting.pop() {
            if let Entry::Vacant(vacant) = files.entry(path) {
                let loaded = read(vacant.key(), source, &mut reports);
                waiting.extend(loaded.includes.iter().map(|(_, target)| target.clone()));
                vacant.insert(loaded);
            }
        }

        let mut stops = BTreeSet::new();
        for (path, loaded) in &files {
            let effective = inherited.contains(path);
            if check_no_inherit(path, loaded, effective, &mut reports) && effective {
                stops.insert(path.clone());
            }
        }

        let mut cycles = Cycles::new();
        let layers = entries
            .into_iter()
            .map(|entry| (entry.clone(), expand(entry, &files, &mut cycles)))
            .collect();
        reports.extend(cycles.values().filter_map(|cycle| cycle_report(cycle)));
        sort_reports(&mut reports);
        RuleSet {
            builtin,
            files,
            layers,
            stops,
            reports,
            lists: HashMap::new(),
        }
    }

    /// 継承を止める指定が効く `_kotomaki.rules`。`Project::inheritance` に渡す。
    pub fn stops(&self) -> &BTreeSet<ProjectPath> {
        &self.stops
    }

    /// 入口のファイルと、そこから取り込んだファイル。`LayerInfo::files` の順。入口でないパスでは空。
    ///
    /// 読めなかったファイルも含む。
    pub fn layer_files(&self, entry: &ProjectPath) -> &[LayerFile] {
        self.layers.get(entry).map_or(&[], Vec::as_slice)
    }

    /// 読んだファイル。開けなかったファイルと、どこからもたどれないファイルでは `None`。
    pub fn file(&self, path: &ProjectPath) -> Option<&RuleFile> {
        self.files.get(path)?.file.as_ref()
    }

    /// 継承の列によって変わらない報告。`sort_reports` の順。
    pub fn reports(&self) -> Vec<Report> {
        self.reports.clone()
    }

    /// 継承の列 `chain`（`Inheritance::rules`）を組み込みの定義の下に重ねた一覧。同じ列には、同じ一覧を返す。
    ///
    /// `load` で入口にしなかったファイルは、ファイルのない層になる。
    pub fn definitions(&mut self, chain: &[Layer]) -> Arc<DefinitionList> {
        let key: Vec<_> = chain
            .iter()
            .map(|layer| {
                let kind = match layer.origin {
                    LayerOrigin::Folder => LayerKind::Folder,
                    LayerOrigin::Edition => LayerKind::Edition,
                };
                (layer.path.clone(), kind)
            })
            .collect();
        if let Some(list) = self.lists.get(&key) {
            return Arc::clone(list);
        }
        let layers = key.iter().map(|(path, kind)| LayerInfo {
            kind: *kind,
            files: self.layer_files(path).to_vec(),
        });
        let list = overlay(self.builtin.as_ref(), layers.collect(), |path| {
            self.file(path)
        });
        let list = Arc::new(list);
        self.lists.insert(key, Arc::clone(&list));
        list
    }
}

/// ファイルを読み、取り込み先を探す。
fn read(path: &ProjectPath, source: &dyn RuleSource, reports: &mut Vec<Report>) -> Loaded {
    let Ok(bytes) = source.read(path) else {
        reports.push(UNREADABLE_FILE.report(
            path.clone(),
            "注釈ファイルを開けません。ファイルがあることと、読む権限があることを確かめてください",
        ));
        return Loaded {
            file: None,
            includes: Vec::new(),
        };
    };
    let file = parse_file(path, &bytes);
    reports.extend(file.reports.iter().cloned());
    let folder = path.parent().unwrap_or_else(ProjectPath::root);
    let mut includes = Vec::new();
    for line in &file.lines {
        let LineKind::Include(include) = &line.kind else {
            continue;
        };
        match resolve(source, &folder, &include.path) {
            Ok(target) => {
                let site = IncludeSite {
                    file: path.clone(),
                    line: line.number,
                    range: line.range,
                };
                includes.push((site, target));
            }
            Err((code, message)) => {
                reports.push(code.report(path.clone(), message).with_range(line.range));
            }
        }
    }
    Loaded {
        file: Some(file),
        includes,
    }
}

fn resolve(
    source: &dyn RuleSource,
    folder: &ProjectPath,
    relative: &str,
) -> Result<ProjectPath, (RuleCode, String)> {
    if let Some(problem) = include_path_problem(relative) {
        return Err((INCLUDE_PATH, problem.to_owned()));
    }
    source.resolve(folder, relative).map_err(|error| match error {
        ResolveError::Absolute | ResolveError::Backslash => (
            INCLUDE_PATH,
            "取り込む側のファイルのフォルダからの相対パスを、`/` で区切って書いてください".to_owned(),
        ),
        ResolveError::Missing => (
            INCLUDE_MISSING,
            format!(
                "取り込むファイル「{relative}」がありません。\
                 取り込む側のファイルのフォルダからの相対パスと、大文字と小文字の違いを確かめてください"
            ),
        ),
    })
}

/// 継承を止める指定があるかを返す。効かない指定と、2つ目からの指定を報告する。
fn check_no_inherit(
    path: &ProjectPath,
    loaded: &Loaded,
    effective: bool,
    reports: &mut Vec<Report>,
) -> bool {
    let lines = loaded.file.iter().flat_map(|file| &file.lines);
    let mut found = false;
    for line in lines.filter(|line| line.kind == LineKind::NoInherit) {
        let problem = if found {
            Some((
                NO_INHERIT_DUPLICATE,
                "`@no-inherit` は、このファイルにもう書かれています。この行を消してください",
            ))
        } else if !effective {
            Some((
                NO_INHERIT_INEFFECTIVE,
                "この `@no-inherit` は効きません。上のフォルダの注釈を受け継がないようにするには、\
                 そのフォルダの `_kotomaki.rules` に直接書いてください",
            ))
        } else {
            None
        };
        if let Some((code, message)) = problem {
            reports.push(code.report(path.clone(), message).with_range(line.range));
        }
        found = true;
    }
    found
}

/// 入口のファイルから取り込みをたどり、層のファイルを並べる。同じファイルは、最初の位置にだけ入れる。
fn expand(
    entry: &ProjectPath,
    files: &BTreeMap<ProjectPath, Loaded>,
    cycles: &mut Cycles,
) -> Vec<LayerFile> {
    let includes = |path| {
        let loaded: Option<&Loaded> = files.get(path);
        loaded.map_or(&[][..], |loaded| &loaded.includes).iter()
    };
    let mut layer = vec![LayerFile {
        path: entry.clone(),
        includes: Vec::new(),
    }];
    let mut seen = HashSet::from([entry]);
    let mut open = vec![(entry, includes(entry))];
    // `open` の隣り合うファイルの間の、取り込みの行。
    let mut sites: Vec<IncludeSite> = Vec::new();
    while let Some((_, rest)) = open.last_mut() {
        let Some((site, target)) = rest.next() else {
            open.pop();
            sites.pop();
            continue;
        };
        if seen.insert(target) {
            sites.push(site.clone());
            layer.push(LayerFile {
                path: target.clone(),
                includes: sites.clone(),
            });
            open.push((target, includes(target)));
        } else if let Some(start) = open.iter().position(|(path, _)| *path == target) {
            let mut cycle = sites[start..].to_vec();
            cycle.push(site.clone());
            let line = (site.file.clone(), site.line);
            cycles.entry(line).or_insert(cycle);
        }
    }
    layer
}

/// 循環を作る行の報告。循環は、最後の行が取り込むファイルから始まる。
fn cycle_report(cycle: &[IncludeSite]) -> Option<Report> {
    let (first, last) = (cycle.first()?, cycle.last()?);
    let message = format!(
        "取り込みが循環するので、「{}」を取り込みません。循環する取り込みの行を、どれか1つ消してください",
        first.file.as_str()
    );
    let mut report = INCLUDE_CYCLE
        .report(last.file.clone(), message)
        .with_range(last.range);
    report.related = cycle
        .iter()
        .map(|site| Related {
            path: site.file.clone(),
            message: "循環する取り込みの行".to_owned(),
            range: Some(site.range),
        })
        .collect();
    Some(report)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::{fs, io};

    use kotomaki_core::report::Severity;
    use tempfile::TempDir;

    use super::*;

    /// メモリの上のファイル。中身のないファイルは、あるが開けない。
    struct Memory {
        files: BTreeMap<ProjectPath, Option<Vec<u8>>>,
        reads: RefCell<Vec<ProjectPath>>,
    }

    impl RuleSource for Memory {
        fn read(&self, path: &ProjectPath) -> io::Result<Vec<u8>> {
            self.reads.borrow_mut().push(path.clone());
            let content = self.files.get(path).cloned().flatten();
            content.ok_or_else(|| io::ErrorKind::PermissionDenied.into())
        }

        fn resolve(
            &self,
            folder: &ProjectPath,
            relative: &str,
        ) -> Result<ProjectPath, ResolveError> {
            let path = folder.join(relative);
            if self.files.contains_key(&path) {
                Ok(path)
            } else {
                Err(ResolveError::Missing)
            }
        }
    }

    fn memory(files: &[(&str, &str)]) -> Memory {
        let content = |&(path, text): &(&str, &str)| (ProjectPath::new(path), Some(text.into()));
        Memory {
            files: files.iter().map(content).collect(),
            reads: RefCell::default(),
        }
    }

    /// `_kotomaki.rules` だけを空のファイルとして置いた、一時フォルダのプロジェクト。
    fn project(source: &Memory) -> (TempDir, Project) {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        fs::write(root.join("kotomaki.toml"), "").unwrap();
        for path in source.files.keys() {
            if path.file_name() == Some("_kotomaki.rules") && !path.as_str().starts_with("../") {
                let real = root.join(path.as_str());
                fs::create_dir_all(real.parent().unwrap()).unwrap();
                fs::write(real, "").unwrap();
            }
        }
        let project = Project::open(&root).unwrap();
        (temp, project)
    }

    fn load(source: &Memory, editions: &[&str]) -> RuleSet {
        let (_temp, project) = project(source);
        let editions: Vec<EditionLayers> = editions
            .iter()
            .map(|path| EditionLayers {
                rules: Some(ProjectPath::new(path)),
                css: None,
            })
            .collect();
        RuleSet::load(&project, source, &editions.iter().collect::<Vec<_>>(), None)
    }

    /// 種別、パス、行の番号、関係する場所のパスと行の番号。
    type Found = (&'static str, String, usize, Vec<(String, usize)>);

    fn reports(set: &RuleSet) -> Vec<Found> {
        let line = |range: Option<kotomaki_core::report::TextRange>| {
            range.map_or(0, |range| range.start.line)
        };
        let related = |report: &Report| {
            let related = report.related.iter();
            related
                .map(|at| (at.path.as_str().to_owned(), line(at.range)))
                .collect()
        };
        set.reports()
            .iter()
            .map(|report| {
                (
                    report.code.as_str(),
                    report.path.as_str().to_owned(),
                    line(report.range),
                    related(report),
                )
            })
            .collect()
    }

    fn found(code: &'static str, path: &str, line: usize, related: &[(&str, usize)]) -> Found {
        let related = related.iter().map(|&(path, line)| (path.to_owned(), line));
        (code, path.to_owned(), line, related.collect())
    }

    /// 層のファイルと、取り込みの行の並び。
    fn layer(set: &RuleSet, entry: &str) -> Vec<(String, Vec<(String, usize)>)> {
        let site = |site: &IncludeSite| {
            let file = set.file(&site.file).unwrap();
            assert_eq!(site.range, file.lines[site.line - 1].range);
            (site.file.as_str().to_owned(), site.line)
        };
        set.layer_files(&ProjectPath::new(entry))
            .iter()
            .map(|file| {
                let includes = file.includes.iter().map(site).collect();
                (file.path.as_str().to_owned(), includes)
            })
            .collect()
    }

    fn at(path: &str, includes: &[(&str, usize)]) -> (String, Vec<(String, usize)>) {
        let includes = includes.iter().map(|&(file, line)| (file.to_owned(), line));
        (path.to_owned(), includes.collect())
    }

    /// 重ねた順の定義名。
    fn defined(set: &RuleSet, entry: &str) -> Vec<String> {
        let layer = LayerInfo {
            kind: LayerKind::Folder,
            files: set.layer_files(&ProjectPath::new(entry)).to_vec(),
        };
        let list = overlay(None, vec![layer], |path| set.file(path));
        let names = list.entries.iter().map(|entry| {
            let name = &entry.definition.definition.name;
            name.as_str().to_owned()
        });
        names.collect()
    }

    const ROOT: &str = "_kotomaki.rules";
    const CYCLE: &str = "rules/include-cycle";

    #[test]
    fn nested_includes_are_placed_at_their_lines_and_files_are_read_once() {
        let source = memory(&[
            (
                ROOT,
                "a1 : \"a\" :\n@include \"人物/b.rules\"\na2 : \"a\" :\n@include \"共通.rules\"\n@include \"d.rules\"\na3 : \"a\" :",
            ),
            (
                "人物/b.rules",
                "b1 : \"b\" :\n@include \"../共通.rules\"\n@include \"c.rules\"\nb2 : \"b\" :",
            ),
            ("人物/c.rules", "c : \"c\" :"),
            ("共通.rules", "s : \"s\" :"),
            ("d.rules", "d : \"d\" :\n@include \"人物/c.rules\""),
            (
                "本文/_kotomaki.rules",
                "@include \"../共通.rules\"\nt : \"t\" :",
            ),
            ("使わない.rules", "誤り"),
        ]);
        let set = load(&source, &["d.rules", "d.rules"]);
        assert_eq!(reports(&set), []);
        assert_eq!(
            layer(&set, ROOT),
            [
                at(ROOT, &[]),
                at("人物/b.rules", &[(ROOT, 2)]),
                at("共通.rules", &[(ROOT, 2), ("人物/b.rules", 2)]),
                at("人物/c.rules", &[(ROOT, 2), ("人物/b.rules", 3)]),
                at("d.rules", &[(ROOT, 5)]),
            ]
        );
        assert_eq!(
            defined(&set, ROOT),
            ["a1", "b1", "s", "c", "b2", "a2", "d", "a3"]
        );
        assert_eq!(defined(&set, "本文/_kotomaki.rules"), ["s", "t"]);
        assert_eq!(defined(&set, "d.rules"), ["d", "c"]);
        assert_eq!(layer(&set, "共通.rules"), []);
        assert!(set.file(&ProjectPath::new("使わない.rules")).is_none());

        let mut reads = source.reads.borrow().clone();
        reads.sort();
        let expected = [
            ROOT,
            "d.rules",
            "人物/b.rules",
            "人物/c.rules",
            "共通.rules",
            "本文/_kotomaki.rules",
        ];
        let mut expected = expected.map(ProjectPath::new);
        expected.sort();
        assert_eq!(reads, expected);
    }

    #[test]
    fn a_cycle_is_reported_once_with_the_files_in_include_order() {
        let source = memory(&[
            (ROOT, "@include \"a.rules\"\nx : \"x\" :"),
            ("本文/_kotomaki.rules", "@include \"../a.rules\""),
            ("a.rules", "a : \"a\" :\n@include \"b.rules\""),
            ("b.rules", "@include \"c.rules\"\nb : \"b\" :"),
            ("c.rules", "\n\n  @include \"a.rules\"\nc : \"c\" :"),
        ]);
        let set = load(&source, &[]);
        let cycle = [("a.rules", 2), ("b.rules", 1), ("c.rules", 3)];
        assert_eq!(reports(&set), [found(CYCLE, "c.rules", 3, &cycle)]);
        let report = &set.reports()[0];
        assert_eq!(report.severity, Severity::Error);
        assert!(report.message.contains("「a.rules」"), "{}", report.message);
        let line = &set.file(&ProjectPath::new("c.rules")).unwrap().lines[2];
        assert_eq!(report.range, Some(line.range));
        assert_eq!(defined(&set, ROOT), ["a", "c", "b", "x"]);
    }

    #[test]
    fn a_file_that_includes_itself_is_a_cycle_of_one() {
        let source = memory(&[(ROOT, "@include \"_kotomaki.rules\"\na : \"a\" :")]);
        let set = load(&source, &[]);
        assert_eq!(reports(&set), [found(CYCLE, ROOT, 1, &[(ROOT, 1)])]);
        assert_eq!(defined(&set, ROOT), ["a"]);
    }

    #[test]
    fn each_entry_in_a_cycle_reports_the_line_that_closes_it() {
        let source = memory(&[
            (ROOT, "@include \"文庫.rules\"\na : \"a\" :"),
            ("文庫.rules", "b : \"b\" :\n@include \"_kotomaki.rules\""),
        ]);
        let set = load(&source, &["文庫.rules"]);
        assert_eq!(
            reports(&set),
            [
                found(CYCLE, ROOT, 1, &[("文庫.rules", 2), (ROOT, 1)]),
                found(CYCLE, "文庫.rules", 2, &[(ROOT, 1), ("文庫.rules", 2)]),
            ]
        );
        assert_eq!(defined(&set, ROOT), ["b", "a"]);
        assert_eq!(defined(&set, "文庫.rules"), ["b", "a"]);
    }

    /// `f.rules` の行の循環は、`e.rules` から入ると `n.rules` を、`t.rules` から入ると `m.rules` を通る。
    #[test]
    fn the_cycle_of_a_line_does_not_depend_on_the_order_of_editions() {
        let source = memory(&[
            ("e.rules", "@include \"m.rules\""),
            ("t.rules", "@include \"m.rules\"\n@include \"n.rules\""),
            ("m.rules", "@include \"t.rules\"\n@include \"f.rules\""),
            ("n.rules", "@include \"f.rules\""),
            ("f.rules", "@include \"t.rules\""),
        ]);
        let set = load(&source, &["e.rules", "t.rules"]);
        let through_n = [("t.rules", 2), ("n.rules", 1), ("f.rules", 1)];
        assert_eq!(
            reports(&set),
            [
                found(CYCLE, "f.rules", 1, &through_n),
                found(CYCLE, "m.rules", 1, &[("t.rules", 1), ("m.rules", 1)]),
                found(CYCLE, "t.rules", 1, &[("m.rules", 1), ("t.rules", 1)]),
            ]
        );
        let swapped = load(&source, &["t.rules", "e.rules"]);
        assert_eq!(swapped.reports(), set.reports());
    }

    #[test]
    fn include_faults_are_reported_once_and_the_other_lines_are_kept() {
        let text = "a : \"a\" :\n@include \"/絶対.rules\"\n@include \"C:/絶対.rules\"\n@include \"人物\\\\主役.rules\"\n@include \"人物.txt\"\n@include \"\"\n@include \"ない.rules\"\n@include \"人物.rules\"\n誤り\nb : \"b\" :";
        let source = memory(&[
            (ROOT, "@include \"共通/a.rules\""),
            ("本文/_kotomaki.rules", "@include \"../共通/a.rules\""),
            ("共通/a.rules", text),
            ("共通/人物.rules", "c : \"c\" :"),
            ("人物.txt", ""),
            ("ない.rules", ""),
        ]);
        let set = load(&source, &[]);
        let at = |code, line| found(code, "共通/a.rules", line, &[]);
        assert_eq!(
            reports(&set),
            [
                at("rules/include-path", 2),
                at("rules/include-path", 3),
                at("rules/include-path", 4),
                at("rules/include-path", 5),
                at("rules/include-path", 6),
                at("rules/include-missing", 7),
                at("rules/syntax", 9),
            ]
        );
        assert!(set.reports()[5].message.contains("「ない.rules」"));
        let lines = &set.file(&ProjectPath::new("共通/a.rules")).unwrap().lines;
        assert_eq!(set.reports()[5].range, Some(lines[6].range));
        assert_eq!(defined(&set, ROOT), ["a", "c", "b"]);
    }

    #[test]
    fn files_outside_the_root_are_included_from_their_own_folder() {
        let source = memory(&[
            (ROOT, "@include \"../共通/用語.rules\""),
            ("../共通/用語.rules", "@include \"人物.rules\"\na : \"a\" :"),
            ("../共通/人物.rules", "b : \"b\" :"),
        ]);
        let set = load(&source, &[]);
        assert_eq!(reports(&set), []);
        assert_eq!(defined(&set, ROOT), ["b", "a"]);
    }

    #[test]
    fn unreadable_files_are_reported_and_the_others_are_read() {
        let mut source = memory(&[
            (
                ROOT,
                "@include \"開けない.rules\"\n@include \"読めない.rules\"\na : \"a\" :",
            ),
            ("本文/_kotomaki.rules", "b : \"b\" :"),
        ]);
        for path in ["開けない.rules", "文庫.rules"] {
            source.files.insert(ProjectPath::new(path), None);
        }
        let broken = b"@no-inherit\nc : \"c\" :\n\xff".to_vec();
        for path in ["読めない.rules", "外伝/_kotomaki.rules"] {
            let content = Some(broken.clone());
            source.files.insert(ProjectPath::new(path), content);
        }
        let set = load(&source, &["文庫.rules"]);
        let mut expected = [
            found("rules/unreadable-file", "開けない.rules", 0, &[]),
            found("rules/unreadable-file", "文庫.rules", 0, &[]),
            found("rules/invalid-utf8", "読めない.rules", 3, &[]),
            found("rules/invalid-utf8", "外伝/_kotomaki.rules", 3, &[]),
        ];
        expected.sort_by_key(|report| ProjectPath::new(&report.1));
        assert_eq!(reports(&set), expected);
        assert_eq!(set.stops(), &BTreeSet::new());
        assert!(set.file(&ProjectPath::new("開けない.rules")).is_none());
        assert_eq!(set.layer_files(&ProjectPath::new(ROOT)).len(), 3);
        assert_eq!(defined(&set, ROOT), ["a"]);
        assert_eq!(defined(&set, "文庫.rules"), [""; 0]);
        assert_eq!(defined(&set, "本文/_kotomaki.rules"), ["b"]);
    }

    #[test]
    fn only_inherited_files_stop_the_inheritance() {
        const INEFFECTIVE: &str = "rules/no-inherit-ineffective";
        const DUPLICATE: &str = "rules/no-inherit-duplicate";
        let source = memory(&[
            (
                ROOT,
                "@include \"人物.rules\"\n@include \"外伝/_kotomaki.rules\"",
            ),
            ("人物.rules", "@no-inherit\n@no-inherit"),
            ("外伝/_kotomaki.rules", "a : \"a\" :\n@no-inherit"),
            (
                "続編/_kotomaki.rules",
                "@no-inherit\n@no-inherit\n\n@no-inherit",
            ),
            ("番外/_kotomaki.rules", "@no-inherit あ"),
            ("../共通/_kotomaki.rules", "@no-inherit"),
            ("文庫.rules", "@no-inherit"),
        ]);
        let set = load(
            &source,
            &[
                "文庫.rules",
                "続編/_kotomaki.rules",
                "../共通/_kotomaki.rules",
            ],
        );
        let stops = ["外伝/_kotomaki.rules", "続編/_kotomaki.rules"].map(ProjectPath::new);
        assert_eq!(set.stops(), &BTreeSet::from(stops));
        let mut expected = [
            found(INEFFECTIVE, "../共通/_kotomaki.rules", 1, &[]),
            found(INEFFECTIVE, "人物.rules", 1, &[]),
            found(DUPLICATE, "人物.rules", 2, &[]),
            found(INEFFECTIVE, "文庫.rules", 1, &[]),
            found("rules/directive-syntax", "番外/_kotomaki.rules", 1, &[]),
            found(DUPLICATE, "続編/_kotomaki.rules", 2, &[]),
            found(DUPLICATE, "続編/_kotomaki.rules", 4, &[]),
        ];
        expected.sort_by_key(|report| ProjectPath::new(&report.1));
        assert_eq!(reports(&set), expected);
        let mut warnings = set.reports();
        warnings.retain(|report| report.severity == Severity::Warning);
        assert_eq!(warnings.len(), 6);
    }

    /// 段ごとに2つのファイルが次の段の両方を取り込む。同じファイルを何度もたどると、`2^400` 回になる。
    #[test]
    fn deep_and_branching_includes_visit_each_file_once() {
        const LEVELS: usize = 400;
        let mut files = vec![(ROOT.to_owned(), String::new())];
        let include =
            |level: usize| format!("@include \"a{level}.rules\"\n@include \"b{level}.rules\"\n");
        files[0].1 = include(0);
        for level in 0..LEVELS {
            for side in ["a", "b"] {
                let mut text = format!("{side}{level} : \"x\" :\n");
                if level + 1 < LEVELS {
                    text += &include(level + 1);
                }
                files.push((format!("{side}{level}.rules"), text));
            }
        }
        let borrowed: Vec<_> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let source = memory(&borrowed);
        let set = load(&source, &[]);
        assert_eq!(reports(&set), []);
        assert_eq!(
            set.layer_files(&ProjectPath::new(ROOT)).len(),
            2 * LEVELS + 1
        );
        let defined = defined(&set, ROOT);
        let down = (0..LEVELS).map(|level| format!("a{level}"));
        let up = (0..LEVELS).rev().map(|level| format!("b{level}"));
        assert_eq!(defined, down.chain(up).collect::<Vec<_>>());
    }
}
