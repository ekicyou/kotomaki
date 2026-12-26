//! 1つのファイルの検査：ほかのファイルを見ずに判定できる問題を報告にする。

use super::{AssetLookup, FRONT_MATTER_INVALID, INVALID_UTF8, Target};
use crate::model::SyntaxNoteKind;
use crate::report::Report;

/// 見つけた問題をすべて返す。並び順は決めない。
pub(super) fn check(target: &Target<'_>, _assets: &dyn AssetLookup) -> Vec<Report> {
    let mut reports = Vec::new();
    reports.extend(invalid_utf8(target));
    reports.extend(syntax_notes(target));
    reports
}

fn invalid_utf8(target: &Target<'_>) -> Option<Report> {
    let offset = target.file.utf8_failure()?.valid_up_to;
    let message = format!(
        "先頭から {} バイト目から UTF-8 として読めません",
        offset + 1
    );
    let report = target.report(INVALID_UTF8, message);
    Some(report.with_data("offset", offset.into()))
}

fn syntax_notes(target: &Target<'_>) -> impl Iterator<Item = Report> {
    target.file.notes().iter().filter_map(|note| {
        let (rule, message) = match &note.kind {
            SyntaxNoteKind::FrontMatterInvalid { detail } => {
                let detail = detail.trim_end_matches('。');
                let message = format!("front matter を読めません。{detail}");
                (FRONT_MATTER_INVALID, message)
            }
            _ => return None,
        };
        Some(target.report_at(rule, note.source, message))
    })
}
