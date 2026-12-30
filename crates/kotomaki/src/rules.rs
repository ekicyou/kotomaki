//! プロジェクトの注釈ファイルを、出力の設定と合わせて読む。

use std::collections::BTreeSet;
use std::iter::once;

use kotomaki_core::project::{EditionLayers, Project};
use kotomaki_core::report::ProjectPath;
use kotomaki_rules::ruleset::RuleSet;
use kotomaki_rules::source::FsRuleSource;

use crate::target::Opened;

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

#[cfg(test)]
mod tests {
    use std::fs;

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
}
