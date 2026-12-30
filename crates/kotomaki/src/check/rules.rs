//! 注釈の検査：注釈ファイルをすべて読み、本文のファイルごとの継承の列で重ねて調べる。

use std::collections::HashSet;
use std::iter::once;
use std::sync::Arc;

use kotomaki_core::project::{EditionLayers, Project};
use kotomaki_core::report::{Related, Report, sort_reports};

use crate::rules::load;

/// 注釈ファイルの問題をすべて返す。同じ問題は、効く本文のファイルがいくつあっても1つにする。
pub(crate) fn check(project: &Project) -> Vec<Report> {
    let settings = project.config().editions.iter();
    let editions: Vec<EditionLayers> = settings
        .map(|setting| project.edition_layers(setting).0)
        .collect();
    let editions: Vec<&EditionLayers> = editions.iter().collect();
    let mut rules = load(project, &editions);
    let stops = rules.stops().clone();
    let mut reports = rules.reports();
    let mut checked = HashSet::new();
    for text in project.text_files() {
        for edition in once(None).chain(editions.iter().copied().map(Some)) {
            let list = rules.definitions(&project.inheritance(text, edition, &stops).rules);
            if checked.insert(Arc::as_ptr(&list)) {
                reports.extend(list.reports.iter().cloned().map(|report| {
                    report.with_related(Related {
                        path: text.clone(),
                        message: "この誤りが起きる最初の本文のファイル".to_owned(),
                        range: None,
                    })
                }));
            }
        }
    }
    // 同じキーの報告は渡した順に残るので、最初の本文のものが先頭になる。
    sort_reports(&mut reports);
    reports.dedup_by(|later, first| {
        (later.code, &later.path, later.range, &later.message)
            == (first.code, &first.path, first.range, &first.message)
    });
    reports
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn text_files_are_not_opened() {
        let temp = tempfile::tempdir().unwrap();
        for (path, content) in [
            ("kotomaki.toml", ""),
            ("_kotomaki.rules", "甲 : 乙 :\n"),
            ("010.md", ""),
        ] {
            fs::write(temp.path().join(path), content).unwrap();
        }
        let project = Project::open(temp.path()).unwrap();
        fs::remove_file(temp.path().join("010.md")).unwrap();

        let reports = check(&project);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].code.as_str(), "rules/undefined-name");
        assert_eq!(reports[0].related[0].path.as_str(), "010.md");
    }
}
