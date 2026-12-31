//! 照合の結合テスト。

mod golden;
mod oracle;
mod speed;

use std::fs;
use std::sync::Arc;

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::Document;
use kotomaki_core::project::Project;
use kotomaki_core::report::ProjectPath;
use kotomaki_rules::builtin::rule_file;
use kotomaki_rules::overlay::DefinitionList;
use kotomaki_rules::ruleset::RuleSet;
use kotomaki_rules::source::FsRuleSource;

/// 注釈の文と本文の Markdown から、定義の一覧と、1つのファイルの文書を作る。注釈に報告があれば panic する。
fn load(rules: &str, markdown: &str, profile: BodyProfile) -> (Arc<DefinitionList>, Document) {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    fs::write(root.join("kotomaki.toml"), "").unwrap();
    fs::write(root.join("_kotomaki.rules"), rules).unwrap();

    let path = "a.md";
    let project = Project::open(&root).unwrap();
    let source = FsRuleSource::new(&project);
    let mut set = RuleSet::load(&project, &source, &[], Some(rule_file()));
    assert_eq!(set.reports(), []);
    let inheritance = project.inheritance(&ProjectPath::new(path), None, set.stops());
    let list = set.definitions(&inheritance.rules);
    assert_eq!(list.reports, []);

    let input = FileInput {
        path,
        bytes: markdown.as_bytes(),
    };
    let document = Document::assemble(vec![read_file(input, &ReadOptions { profile })]);
    (list, document)
}
