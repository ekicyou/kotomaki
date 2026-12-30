//! プロジェクトの注釈ファイルを、出力の設定と合わせて読む。

use kotomaki_core::project::{EditionLayers, Project};
use kotomaki_rules::ruleset::RuleSet;
use kotomaki_rules::source::FsRuleSource;

/// すべての `_kotomaki.rules` と `editions` の注釈ファイルを、取り込み先まで読む。
///
/// 継承の列を求めるときに使う出力の設定は、すべて `editions` に入れる。入れなかった設定の層は、空になる。
pub(crate) fn load(project: &Project, editions: &[&EditionLayers]) -> RuleSet {
    RuleSet::load(project, &FsRuleSource::new(project), editions, None)
}
