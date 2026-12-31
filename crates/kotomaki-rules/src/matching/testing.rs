//! 単体テストで使う、定義の一覧と文書を作る関数。

use std::fs;
use std::sync::Arc;

use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
use kotomaki_core::model::Document;
use kotomaki_core::project::Project;
use kotomaki_core::report::ProjectPath;

use crate::builtin::rule_file;
use crate::overlay::{DefinitionList, EntryId};
use crate::ruleset::RuleSet;
use crate::source::FsRuleSource;

/// 注釈の文と本文の Markdown から、定義の一覧と文書を作る。
///
/// `layers` は上の層から順に並べる。組み込みの定義の層は、いつもそれらより上にある。
/// 本文は小説として読む。注釈に報告があれば panic する。
pub(crate) fn load(layers: &[&str], markdown: &str) -> (Arc<DefinitionList>, Document) {
    let temp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(temp.path()).unwrap();
    fs::write(root.join("kotomaki.toml"), "").unwrap();
    let mut folder = String::new();
    for rules in layers {
        fs::create_dir_all(root.join(&folder)).unwrap();
        fs::write(root.join(&folder).join("_kotomaki.rules"), rules).unwrap();
        folder.push_str("d/");
    }
    // 本文は、すべての層のフォルダより下に置いたことにする。
    let path = format!("{folder}a.md");

    let project = Project::open(&root).unwrap();
    let source = FsRuleSource::new(&project);
    let mut set = RuleSet::load(&project, &source, &[], Some(rule_file()));
    assert_eq!(set.reports(), []);
    let inheritance = project.inheritance(&ProjectPath::new(&path), None, set.stops());
    let list = set.definitions(&inheritance.rules);
    assert_eq!(list.reports, []);

    let input = FileInput {
        path: &path,
        bytes: markdown.as_bytes(),
    };
    let profile = BodyProfile::Novel;
    let document = Document::assemble(vec![read_file(input, &ReadOptions { profile })]);
    (list, document)
}

/// `name` の有効な定義の番号。
pub(crate) fn entry_id(list: &DefinitionList, name: &str) -> EntryId {
    let entry = list.effective(name).expect(name);
    let at = list
        .entries
        .iter()
        .position(|other| std::ptr::eq(other, entry));
    EntryId(at.unwrap() as u32)
}
