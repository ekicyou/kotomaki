//! 継承の列：本文のファイルに効く注釈と CSS。

use std::collections::BTreeSet;
use std::iter::successors;

use serde::Serialize;

use super::edition_layers::EditionLayers;
use super::names::{CSS_FILE, RULES_FILE};
use crate::report::ProjectPath;

/// 1つの本文のファイルの継承の列。根に近い順に並べ、出力の設定の層を最後に置く。
pub struct Inheritance {
    /// 注釈の列。
    pub rules: Vec<Layer>,
    /// CSS の列。
    pub css: Vec<Layer>,
}

/// 継承の列の要素。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Layer {
    /// 注釈か CSS のファイル。
    pub path: ProjectPath,
    /// どちらで列に加わったか。
    pub origin: LayerOrigin,
}

/// 継承の列に加わった理由。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LayerOrigin {
    /// フォルダの継承。
    Folder,
    /// 出力の設定。
    Edition,
}

/// 本文のファイル `file` の継承の列を作る。
///
/// `inherited` は、列挙で見つかった、継承に使うファイル。`stops` は、継承しない指定が書かれた
/// `_kotomaki.rules` で、フォルダの継承で加わる注釈だけを切る。
pub(crate) fn inheritance(
    inherited: &BTreeSet<ProjectPath>,
    file: &ProjectPath,
    edition: Option<&EditionLayers>,
    stops: &BTreeSet<ProjectPath>,
) -> Inheritance {
    let mut folders: Vec<ProjectPath> = successors(file.parent(), ProjectPath::parent).collect();
    folders.reverse();
    let column = |name: &str| -> Vec<ProjectPath> {
        let paths = folders.iter().map(|folder| folder.join(name));
        paths.filter(|path| inherited.contains(path)).collect()
    };
    let mut rules = column(RULES_FILE);
    if let Some(nearest) = rules.iter().rposition(|path| stops.contains(path)) {
        rules.drain(..nearest);
    }
    Inheritance {
        rules: layers(rules, edition.and_then(|layers| layers.rules.as_ref())),
        css: layers(
            column(CSS_FILE),
            edition.and_then(|layers| layers.css.as_ref()),
        ),
    }
}

fn layers(folders: Vec<ProjectPath>, edition: Option<&ProjectPath>) -> Vec<Layer> {
    let layer = |origin| move |path| Layer { path, origin };
    let folders = folders.into_iter().map(layer(LayerOrigin::Folder));
    let edition = edition.cloned().map(layer(LayerOrigin::Edition));
    folders.chain(edition).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(paths: &[&str]) -> BTreeSet<ProjectPath> {
        paths.iter().map(|path| ProjectPath::new(path)).collect()
    }

    fn edition(rules: Option<&str>, css: Option<&str>) -> EditionLayers {
        EditionLayers {
            rules: rules.map(ProjectPath::new),
            css: css.map(ProjectPath::new),
        }
    }

    fn folder(path: &str) -> Layer {
        Layer {
            path: ProjectPath::new(path),
            origin: LayerOrigin::Folder,
        }
    }

    fn last(path: &str) -> Layer {
        Layer {
            path: ProjectPath::new(path),
            origin: LayerOrigin::Edition,
        }
    }

    const FILE: &str = "第1部/010_序章/010_朝.md";

    fn every_folder() -> BTreeSet<ProjectPath> {
        paths(&[
            "_kotomaki.rules",
            "_kotomaki.css",
            "第1部/_kotomaki.rules",
            "第1部/_kotomaki.css",
            "第1部/010_序章/_kotomaki.rules",
            "第1部/010_序章/_kotomaki.css",
        ])
    }

    fn chain(stops: &[&str], edition: Option<&EditionLayers>) -> Inheritance {
        let file = ProjectPath::new(FILE);
        inheritance(&every_folder(), &file, edition, &paths(stops))
    }

    fn every_css() -> [Layer; 3] {
        [
            folder("_kotomaki.css"),
            folder("第1部/_kotomaki.css"),
            folder("第1部/010_序章/_kotomaki.css"),
        ]
    }

    #[test]
    fn lists_rules_and_css_separately_from_the_root() {
        let result = chain(&[], None);
        assert_eq!(
            result.rules,
            [
                folder("_kotomaki.rules"),
                folder("第1部/_kotomaki.rules"),
                folder("第1部/010_序章/_kotomaki.rules"),
            ]
        );
        assert_eq!(result.css, every_css());
    }

    #[test]
    fn skips_folders_without_the_file() {
        let inherited = paths(&[
            "_kotomaki.rules",
            "第1部/_kotomaki.css",
            "第1部/010_序章/_kotomaki.rules",
        ]);
        let result = inheritance(&inherited, &ProjectPath::new(FILE), None, &paths(&[]));
        assert_eq!(
            result.rules,
            [
                folder("_kotomaki.rules"),
                folder("第1部/010_序章/_kotomaki.rules"),
            ]
        );
        assert_eq!(result.css, [folder("第1部/_kotomaki.css")]);
    }

    #[test]
    fn ignores_other_folders_and_other_names() {
        let mut inherited = every_folder();
        inherited.extend(paths(&[
            "第1部/010_序章/挿話/_kotomaki.rules",
            "第2部/_kotomaki.rules",
            "人物.rules",
        ]));
        let of = |file: &str| {
            let file = ProjectPath::new(file);
            inheritance(&inherited, &file, None, &paths(&[])).rules
        };
        assert_eq!(of("000_はじめに.md"), [folder("_kotomaki.rules")]);
        assert_eq!(
            of("第1部/000_扉.md"),
            [folder("_kotomaki.rules"), folder("第1部/_kotomaki.rules")]
        );
    }

    #[test]
    fn stop_keeps_its_own_folder_and_all_css() {
        let result = chain(&["第1部/_kotomaki.rules"], None);
        assert_eq!(
            result.rules,
            [
                folder("第1部/_kotomaki.rules"),
                folder("第1部/010_序章/_kotomaki.rules"),
            ]
        );
        assert_eq!(result.css, every_css());
    }

    #[test]
    fn nearest_stop_to_the_text_wins() {
        let result = chain(
            &[
                "_kotomaki.rules",
                "第1部/_kotomaki.rules",
                "第1部/010_序章/_kotomaki.rules",
            ],
            None,
        );
        assert_eq!(result.rules, [folder("第1部/010_序章/_kotomaki.rules")]);
        assert_eq!(result.css, every_css());
    }

    #[test]
    fn stop_outside_the_chain_has_no_effect() {
        let result = chain(&["第2部/_kotomaki.rules"], None);
        assert_eq!(result.rules, chain(&[], None).rules);
    }

    #[test]
    fn edition_layers_come_last_and_survive_stops() {
        let edition = edition(Some("../共通/文庫.rules"), Some("判型/文庫.css"));
        let result = chain(&["第1部/010_序章/_kotomaki.rules"], Some(&edition));
        assert_eq!(
            result.rules,
            [
                folder("第1部/010_序章/_kotomaki.rules"),
                last("../共通/文庫.rules"),
            ]
        );
        assert_eq!(
            result.css,
            [&every_css()[..], &[last("判型/文庫.css")]].concat()
        );
    }

    #[test]
    fn edition_layers_apply_without_folder_layers() {
        let file = ProjectPath::new(FILE);
        let edition = edition(Some("文庫.rules"), None);
        let result = inheritance(&paths(&[]), &file, Some(&edition), &paths(&[]));
        assert_eq!(result.rules, [last("文庫.rules")]);
        assert_eq!(result.css, []);
    }

    #[test]
    fn stop_in_the_edition_file_does_not_cut_folders() {
        let edition = edition(Some("判型/_kotomaki.rules"), None);
        let result = chain(&["判型/_kotomaki.rules"], Some(&edition));
        assert_eq!(
            result.rules,
            [&chain(&[], None).rules[..], &[last("判型/_kotomaki.rules")]].concat()
        );
    }

    #[test]
    fn file_used_as_both_folder_and_edition_layer_appears_twice() {
        let edition = edition(Some("_kotomaki.rules"), None);
        let result = chain(&["第1部/_kotomaki.rules"], Some(&edition));
        assert_eq!(
            result.rules,
            [
                folder("第1部/_kotomaki.rules"),
                folder("第1部/010_序章/_kotomaki.rules"),
                last("_kotomaki.rules"),
            ]
        );
        assert_eq!(chain(&[], Some(&edition)).rules.len(), 4);
    }

    #[test]
    fn serializes_the_origin_in_lowercase() {
        assert_eq!(
            serde_json::to_string(&[folder("a/_kotomaki.css"), last("../b.css")]).unwrap(),
            r#"[{"path":"a/_kotomaki.css","origin":"folder"},{"path":"../b.css","origin":"edition"}]"#
        );
    }
}
