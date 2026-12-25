//! 設定、本文のファイルの列挙、出力の設定のパスの検査。

use kotomaki_core::project::Project;
use kotomaki_core::report::Report;

/// プロジェクトを開いたときの報告と、すべての出力の設定のパスの報告を返す。
pub(crate) fn check(project: &Project) -> Vec<Report> {
    let mut reports = project.reports().to_vec();
    for setting in &project.config().editions {
        reports.extend(project.edition_layers(setting).1);
    }
    reports
}
