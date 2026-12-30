//! プロジェクトの注釈ファイルを、出力の設定と合わせて読む。

use std::collections::BTreeSet;
use std::iter::once;

use kotomaki_core::project::{EditionLayers, Layer, Project};
use kotomaki_core::report::{ProjectPath, Report};
use kotomaki_rules::codes::{
    DIRECTIVE_SYNTAX, INCLUDE_CYCLE, INCLUDE_MISSING, INCLUDE_PATH, INVALID_UTF8, RuleCode,
    UNREADABLE_FILE,
};
use kotomaki_rules::ruleset::RuleSet;
use kotomaki_rules::source::FsRuleSource;

use crate::output::RulesEntry;
use crate::target::Opened;

/// 一覧のコマンドが出す、注釈ファイルの報告の種別。
const LIST_CODES: [RuleCode; 6] = [
    INVALID_UTF8,
    UNREADABLE_FILE,
    DIRECTIVE_SYNTAX,
    INCLUDE_CYCLE,
    INCLUDE_MISSING,
    INCLUDE_PATH,
];

/// `kotomaki.toml` にあるすべての出力の設定の層。
pub(crate) fn all_editions(project: &Project) -> Vec<EditionLayers> {
    let settings = project.config().editions.iter();
    settings
        .map(|setting| project.edition_layers(setting).0)
        .collect()
}

/// すべての `_kotomaki.rules` と `editions` の注釈ファイルを、取り込み先まで読む。
///
/// 継承の列を求めるときに使う出力の設定は、すべて `editions` に入れる。入れなかった設定の層は、空になる。
pub(crate) fn load(project: &Project, editions: &[&EditionLayers]) -> RuleSet {
    RuleSet::load(project, &FsRuleSource::new(project), editions, None)
}

/// 対象の中の本文のファイルに効く注釈ファイルと、その取り込み先。読めないファイルも含む。
///
/// 継承の列は、出力の設定なしと、`editions` のそれぞれで求める。根が対象なら、空の集合を返す。
pub(crate) fn affecting(opened: &Opened, editions: &[&EditionLayers]) -> BTreeSet<ProjectPath> {
    if opened.target == ProjectPath::root() {
        return BTreeSet::new();
    }
    let project = &opened.project;
    let rules = load(project, editions);
    let mut entries = BTreeSet::new();
    for text in &opened.files {
        for edition in once(None).chain(editions.iter().copied().map(Some)) {
            let chain = project.inheritance(text, edition, rules.stops()).rules;
            entries.extend(chain.into_iter().map(|layer| layer.path));
        }
    }
    entries
        .iter()
        .flat_map(|entry| rules.layer_files(entry))
        .map(|file| file.path.clone())
        .collect()
}

/// 一覧のコマンドが出す報告。
pub(crate) fn list_reports(rules: &RuleSet) -> impl Iterator<Item = Report> {
    let listed = |report: &Report| LIST_CODES.iter().any(|rule| rule.code == report.code);
    rules.reports().into_iter().filter(listed)
}

/// 継承の列 `chain` の注釈ファイルを、取り込み先を取り込む側の後に入れて並べる。読めないファイルは除く。
pub(crate) fn list_entries(rules: &RuleSet, chain: &[Layer]) -> Vec<RulesEntry> {
    let readable = |path: &ProjectPath| {
        rules.file(path).is_some_and(|file| {
            let mut reports = file.reports.iter();
            reports.all(|report| report.code != INVALID_UTF8.code)
        })
    };
    chain
        .iter()
        .flat_map(|layer| {
            let files = rules.layer_files(&layer.path).iter();
            files.map(|file| RulesEntry {
                path: file.path.clone(),
                origin: layer.origin,
                included_from: file.includes.last().map(|site| site.file.clone()),
            })
        })
        .filter(|entry| readable(&entry.path))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kotomaki_core::project::LayerOrigin;

    use super::*;
    use crate::target::open;

    #[test]
    fn affecting_files_follow_the_target_and_the_given_editions() {
        let temp = tempfile::tempdir().unwrap();
        for (path, content) in [
            (
                "kotomaki.toml",
                "[[edition]]\nname = \"文庫\"\nrules = \"文庫.rules\"\n",
            ),
            ("_kotomaki.rules", "@include \"人物.rules\"\n"),
            ("人物.rules", "@include \"用語.rules\"\n"),
            ("用語.rules", ""),
            ("文庫.rules", ""),
            ("010.md", ""),
        ] {
            fs::write(temp.path().join(path), content).unwrap();
        }
        let text = open(&temp.path().join("010.md")).ok().unwrap();
        let editions = all_editions(&text.project);
        let editions: Vec<_> = editions.iter().collect();
        // 開けないファイルにする。
        fs::remove_file(temp.path().join("文庫.rules")).unwrap();

        let paths = |names: &[&str]| -> BTreeSet<ProjectPath> {
            names.iter().map(|name| ProjectPath::new(name)).collect()
        };
        let folder = ["_kotomaki.rules", "人物.rules", "用語.rules"];
        assert_eq!(affecting(&text, &[]), paths(&folder));
        assert_eq!(
            affecting(&text, &editions),
            &paths(&folder) | &paths(&["文庫.rules"])
        );

        let root = open(temp.path()).ok().unwrap();
        assert_eq!(affecting(&root, &editions), BTreeSet::new());
    }

    #[test]
    fn file_that_cannot_be_opened_is_reported_but_not_listed() {
        let temp = tempfile::tempdir().unwrap();
        for path in [
            "kotomaki.toml",
            "_kotomaki.rules",
            "章/_kotomaki.rules",
            "章/010.md",
        ] {
            let real = temp.path().join(path);
            fs::create_dir_all(real.parent().unwrap()).unwrap();
            fs::write(real, "").unwrap();
        }
        let project = Project::open(temp.path()).unwrap();
        fs::remove_file(temp.path().join("_kotomaki.rules")).unwrap();

        let rules = load(&project, &[]);
        let text = ProjectPath::new("章/010.md");
        let chain = project.inheritance(&text, None, rules.stops()).rules;
        assert_eq!(chain.len(), 2);
        assert_eq!(
            list_entries(&rules, &chain),
            [RulesEntry {
                path: ProjectPath::new("章/_kotomaki.rules"),
                origin: LayerOrigin::Folder,
                included_from: None,
            }]
        );
        let found: Vec<_> = list_reports(&rules)
            .map(|report| (report.path, report.code.as_str()))
            .collect();
        let missing = ProjectPath::new("_kotomaki.rules");
        assert_eq!(found, [(missing, "rules/unreadable-file")]);
    }
}
