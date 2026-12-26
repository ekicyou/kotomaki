//! 検査：本文のリンター。依存は 報告 → モデル → 読み込み → 検査 の向きの終わりで、前の3つはここを参照しない。

mod asset;
mod document_rules;
mod file_rules;

pub use asset::{AssetLookup, AssetStatus, FsAssetLookup};

use crate::model::{Document, ParsedFile, SourceSpan};
use crate::report::{Code, LineIndex, ProjectPath, Report, Severity, sort_reports};

/// 報告の種類：名前と、いつも同じ重さ。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct Rule {
    /// 種類の名前。
    pub code: Code,
    /// 重さ。
    pub severity: Severity,
}

impl Rule {
    /// この種類の報告を作る。
    pub fn report(self, path: ProjectPath, message: impl Into<String>) -> Report {
        match self.severity {
            Severity::Error => Report::error(self.code, path, message),
            Severity::Warning => Report::warning(self.code, path, message),
        }
    }

    const fn error(code: &'static str) -> Self {
        Self {
            code: Code::new(code),
            severity: Severity::Error,
        }
    }

    const fn warning(code: &'static str) -> Self {
        Self {
            code: Code::new(code),
            severity: Severity::Warning,
        }
    }
}

const INVALID_UTF8: Rule = Rule::error("body/invalid-utf8");
/// 開けない本文のファイル。リンターは返さない。ファイルを開く側が、この種類で報告を作る。
pub const UNREADABLE_FILE: Rule = Rule::error("body/unreadable-file");
const FRONT_MATTER_INVALID: Rule = Rule::error("body/front-matter-invalid");
const FORMAT_EMPHASIS: Rule = Rule::warning("body/format-emphasis");
const FORMAT_CLASS: Rule = Rule::warning("body/format-class");
const FORMAT_HTML: Rule = Rule::warning("body/format-html");
const FORMAT_INSTRUCTION: Rule = Rule::warning("body/format-instruction");
const ATTRIBUTE_MALFORMED: Rule = Rule::warning("body/attribute-malformed");
const SETEXT_HEADING: Rule = Rule::warning("body/setext-heading");
const INDENTED_CODE: Rule = Rule::warning("body/indented-code");
const TRAILING_SPACE_BREAK: Rule = Rule::warning("body/trailing-space-break");
const UNKNOWN_ALERT: Rule = Rule::warning("body/unknown-alert");
const UNDEFINED_LINK_REFERENCE: Rule = Rule::warning("body/undefined-link-reference");
const IMAGE_NOT_FOUND: Rule = Rule::error("body/image-not-found");
const IMAGE_ABSOLUTE_PATH: Rule = Rule::warning("body/image-absolute-path");
const FOOTNOTE_UNDEFINED: Rule = Rule::error("body/footnote-undefined");
const FOOTNOTE_UNUSED: Rule = Rule::warning("body/footnote-unused");
const DUPLICATE_ID: Rule = Rule::error("body/duplicate-id");
const UNRESOLVED_REFERENCE: Rule = Rule::error("body/unresolved-reference");
const ATTRIBUTE_CONFLICT: Rule = Rule::error("body/attribute-conflict");

/// 本文についての報告の種類の一覧。
pub const RULES: &[Rule] = &[
    INVALID_UTF8,
    UNREADABLE_FILE,
    FRONT_MATTER_INVALID,
    FORMAT_EMPHASIS,
    FORMAT_CLASS,
    FORMAT_HTML,
    FORMAT_INSTRUCTION,
    ATTRIBUTE_MALFORMED,
    SETEXT_HEADING,
    INDENTED_CODE,
    TRAILING_SPACE_BREAK,
    UNKNOWN_ALERT,
    UNDEFINED_LINK_REFERENCE,
    IMAGE_NOT_FOUND,
    IMAGE_ABSOLUTE_PATH,
    FOOTNOTE_UNDEFINED,
    FOOTNOTE_UNUSED,
    DUPLICATE_ID,
    UNRESOLVED_REFERENCE,
    ATTRIBUTE_CONFLICT,
];

/// 文書を検査する。1つのファイルで判定できる項目と、文書で判定する項目の両方を返す。
///
/// 文書のファイルの順、ソースの範囲の始め、終わり、種類の名前の順に並べ、範囲のない報告をそのファイルの先頭に置く。
pub fn lint_document(document: &Document, assets: &dyn AssetLookup) -> Vec<Report> {
    let targets: Vec<_> = document.files().iter().map(Target::new).collect();
    let mut found: Vec<_> = targets
        .iter()
        .map(|target| file_rules::check(target, assets))
        .collect();
    for (file, report) in document_rules::check(document, &targets) {
        found[file.0 as usize].push(report);
    }
    in_order(found)
}

/// 1つのファイルだけを検査する。ファイルの中だけで判定できる項目を、[`lint_document`] と同じ順で返す。
pub fn lint_file(file: &ParsedFile, assets: &dyn AssetLookup) -> Vec<Report> {
    in_order(vec![file_rules::check(&Target::new(file), assets)])
}

/// 検査するファイル。行の表を1つだけ作り、そのファイルを指すすべての範囲に使う。
struct Target<'a> {
    file: &'a ParsedFile,
    path: ProjectPath,
    lines: LineIndex<'a>,
}

impl<'a> Target<'a> {
    fn new(file: &'a ParsedFile) -> Self {
        Self {
            file,
            path: ProjectPath::new(file.path()),
            lines: LineIndex::new(file.source_text()),
        }
    }

    fn written(&self, source: SourceSpan) -> &'a str {
        &self.file.source_text()[source.start..source.end]
    }

    fn report(&self, rule: Rule, message: String) -> Report {
        rule.report(self.path.clone(), message)
    }

    fn report_at(&self, rule: Rule, at: SourceSpan, message: String) -> Report {
        self.report(rule, message)
            .with_range(self.lines.range(at.start..at.end))
    }
}

/// ファイルごとの報告を、ファイルの順を変えずに、ファイルの中で並べてつなぐ。
fn in_order(mut found: Vec<Vec<Report>>) -> Vec<Report> {
    for reports in &mut found {
        sort_reports(reports);
    }
    found.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(path: &str, rule: Rule, range: Option<(usize, usize)>, message: &str) -> Report {
        let report = rule.report(ProjectPath::new(path), message);
        match range {
            Some((start, end)) => report.with_range(LineIndex::new("一\n二\n三").range(start..end)),
            None => report,
        }
    }

    #[test]
    fn sorts_inside_each_file_and_keeps_the_order_of_files() {
        let expected = vec![
            vec![
                report("b.md", INVALID_UTF8, None, "説明"),
                report("b.md", SETEXT_HEADING, Some((0, 3)), "説明"),
                report("b.md", FORMAT_CLASS, Some((0, 7)), "説明"),
                report("b.md", FORMAT_HTML, Some((0, 7)), "a"),
                report("b.md", FORMAT_HTML, Some((0, 7)), "b"),
                report("b.md", DUPLICATE_ID, Some((8, 8)), "説明"),
            ],
            vec![],
            vec![
                report("a.md", UNREADABLE_FILE, None, "説明"),
                report("a.md", ATTRIBUTE_CONFLICT, Some((4, 7)), "説明"),
            ],
        ];
        let mut found = expected.clone();
        found.iter_mut().for_each(|reports| reports.reverse());
        assert_eq!(in_order(found), expected.concat());
    }
}
