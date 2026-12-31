//! 組み込みの定義の中身。
#![allow(dead_code)]

mod bracket;
mod context;
mod effects;

use kotomaki_core::model::{BlockRef, Document, TextSpan};
use kotomaki_core::report::ProjectPath;

use crate::model::AttributeName;
use crate::normalize::UnitText;
use crate::syntax::{RuleFile, parse_file};

/// Rust で評価する組み込みの定義と、まだ中身のない定義に書く、何にも一致しない仮の正規表現。
pub(crate) const PLACEHOLDER: &str = r"[^\s\S]";

/// Rust で評価する組み込みの定義の処理。空の範囲を返せるのは、文字のないブロックだけである。
pub(crate) type Native = fn(&Document, BlockRef, &UnitText<'_>) -> Vec<NativeMatch>;

/// Rust の処理が見つけた範囲と、その範囲だけに付く情報。
pub(crate) struct NativeMatch {
    /// 論理テキストの範囲。
    pub range: TextSpan,
    /// この範囲だけに付く情報。
    pub info: Vec<(AttributeName, String)>,
}

/// 組み込みの定義を読んだ結果。`RuleSet::load` の `builtin` に渡す。
pub fn rule_file() -> RuleFile {
    const TEXT: &str = concat!(
        include_str!("matching.rules"),
        include_str!("effects.rules"),
        include_str!("context.rules"),
    );
    parse_file(&ProjectPath::new("組み込み"), TEXT.as_bytes())
}

/// 名前に対応する処理。`effects::native` と `context::native` も引く。
pub(crate) fn native(name: &str) -> Option<Native> {
    match name {
        "bracket" => Some(bracket::bracket),
        "body.block" => Some(bracket::body_block),
        _ => effects::native(name).or_else(|| context::native(name)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use kotomaki_core::project::Project;

    use super::*;
    use crate::model::BUILTIN_NAMES;
    use crate::overlay::DefinitionList;
    use crate::ruleset::RuleSet;
    use crate::source::FsRuleSource;
    use crate::syntax::LineKind;

    /// `rules` を `_kotomaki.rules` に書き、組み込みの定義の下に重ねた一覧。
    fn load(rules: &str) -> std::sync::Arc<DefinitionList> {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        fs::write(root.join("kotomaki.toml"), "").unwrap();
        fs::write(root.join("_kotomaki.rules"), rules).unwrap();
        let project = Project::open(&root).unwrap();
        let source = FsRuleSource::new(&project);
        let mut set = RuleSet::load(&project, &source, &[], Some(rule_file()));
        assert_eq!(set.reports(), []);
        let inheritance = project.inheritance(&ProjectPath::new("a.md"), None, set.stops());
        set.definitions(&inheritance.rules)
    }

    #[test]
    fn rule_file_has_no_report_and_every_builtin_name_is_evaluable() {
        let file = rule_file();
        assert_eq!(file.reports, []);
        let list = load("");
        assert_eq!(list.reports, []);
        assert_eq!(list.entries.len(), BUILTIN_NAMES.len());
        for name in BUILTIN_NAMES {
            let entry = list.effective(name).expect(name);
            assert!(entry.evaluable, "{name}");
        }
    }

    #[test]
    fn every_builtin_name_can_be_redefined_with_a_self_reference() {
        for name in BUILTIN_NAMES {
            let list = load(&format!("{name} : {name} | \"x\" :\n"));
            assert_eq!(list.reports, [], "{name}");
            let entry = list.effective(name).expect(name);
            assert!(entry.evaluable && entry.previous.is_some(), "{name}");
        }
    }

    #[test]
    fn only_sentence_end_checks_the_alphanumeric_boundary() {
        for entry in &load("").entries {
            let definition = &entry.definition.definition;
            let name = definition.name.as_str();
            assert_eq!(
                definition.conditions.is_empty(),
                name == "sentence_end",
                "{name}"
            );
        }
    }

    #[test]
    fn definitions_without_a_match_in_rules_are_written_with_the_placeholder() {
        let line = format!("x : /{PLACEHOLDER}/ boundary=none :");
        let expected = parse_file(&ProjectPath::new("x"), line.as_bytes());
        let LineKind::Definition(expected) = &expected.lines[0].kind else {
            panic!("{line}");
        };
        let list = load("");
        for name in BUILTIN_NAMES {
            let classes = [
                "sentence_end",
                "kanji",
                "hiragana",
                "katakana",
                "alpha",
                "digit",
                "alnum",
                "punct",
                "space",
                "any",
            ];
            if !classes.contains(name) {
                let definition = &list.effective(name).unwrap().definition.definition;
                assert_eq!(definition.pattern, expected.definition.pattern, "{name}");
            }
        }
    }

    #[test]
    fn native_is_wired_for_bracket_and_body_block_only() {
        for name in BUILTIN_NAMES {
            let wired = matches!(*name, "bracket" | "body.block");
            assert_eq!(native(name).is_some(), wired, "{name}");
        }
    }
}
