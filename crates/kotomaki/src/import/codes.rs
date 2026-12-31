//! `import/…` の種別と、報告を作る関数。

use kotomaki_core::report::{Code, ProjectPath, Report, Severity, TextRange};

/// 報告の種類：種別と、いつも同じ重さ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kind {
    pub(crate) code: Code,
    pub(crate) severity: Severity,
}

/// 変換できない注記かルビの、元の書き方の行き先。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// 情報 `aozora_note` に残した。
    Note,
    /// 本文に文字として残した。
    Text,
    /// どこにも残せなかった。
    Dropped,
}

impl Kind {
    /// この種類の報告を作る。
    pub(crate) fn report(
        self,
        path: ProjectPath,
        range: Option<TextRange>,
        message: impl Into<String>,
    ) -> Report {
        let report = match self.severity {
            Severity::Error => Report::error(self.code, path, message),
            Severity::Warning => Report::warning(self.code, path, message),
        };
        match range {
            Some(range) => report.with_range(range),
            None => report,
        }
    }

    /// 注記かルビの報告を作る。`reason` は、句点のない1文。
    pub(crate) fn note_report(
        self,
        path: ProjectPath,
        range: TextRange,
        original: &str,
        reason: &str,
        outcome: Outcome,
    ) -> Report {
        let subject = if original.starts_with('《') {
            "ルビ"
        } else {
            "注記"
        };
        let kept = match outcome {
            Outcome::Note => "情報 aozora_note として残しました",
            Outcome::Text => "本文に文字として残しました",
            Outcome::Dropped => "残せませんでした",
        };
        let message =
            format!("{subject}{original}は変換できません。{reason}。元の書き方は、{kept}");
        self.report(path, Some(range), message)
            .with_data("note", original.into())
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

pub(crate) const UNDECODABLE: Kind = Kind::error("import/undecodable");
pub(crate) const UNREADABLE_FILE: Kind = Kind::error("import/unreadable-file");
pub(crate) const MISSING_TITLE: Kind = Kind::warning("import/missing-title");
pub(crate) const MISSING_AUTHOR: Kind = Kind::warning("import/missing-author");
pub(crate) const MISSING_COLOPHON: Kind = Kind::warning("import/missing-colophon");
pub(crate) const UNKNOWN_HEADER: Kind = Kind::warning("import/unknown-header");
pub(crate) const UNSUPPORTED_NOTE: Kind = Kind::warning("import/unsupported-note");
pub(crate) const UNKNOWN_NOTE: Kind = Kind::warning("import/unknown-note");
pub(crate) const NO_TARGET: Kind = Kind::warning("import/no-target");
pub(crate) const UNPAIRED_NOTE: Kind = Kind::warning("import/unpaired-note");
pub(crate) const UNKNOWN_GAIJI: Kind = Kind::warning("import/unknown-gaiji");
pub(crate) const RUBY: Kind = Kind::warning("import/ruby");
pub(crate) const UNCLOSED_MARK: Kind = Kind::warning("import/unclosed-mark");

#[cfg(test)]
const ALL: [Kind; 13] = [
    UNDECODABLE,
    UNREADABLE_FILE,
    MISSING_TITLE,
    MISSING_AUTHOR,
    MISSING_COLOPHON,
    UNKNOWN_HEADER,
    UNSUPPORTED_NOTE,
    UNKNOWN_NOTE,
    NO_TARGET,
    UNPAIRED_NOTE,
    UNKNOWN_GAIJI,
    RUBY,
    UNCLOSED_MARK,
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use kotomaki_core::report::LineIndex;

    use super::*;

    fn range() -> TextRange {
        let index = LineIndex::new("あい");
        TextRange {
            start: index.position(0),
            end: index.position(3),
        }
    }

    #[test]
    fn codes_are_distinct_import_codes_with_two_errors() {
        let distinct: HashSet<&str> = ALL.iter().map(|kind| kind.code.as_str()).collect();
        assert_eq!(distinct.len(), 13);
        for code in distinct {
            assert!(code.starts_with("import/"), "{code}");
        }
        let errors: Vec<&str> = ALL
            .iter()
            .filter(|kind| kind.severity == Severity::Error)
            .map(|kind| kind.code.as_str())
            .collect();
        assert_eq!(errors, ["import/undecodable", "import/unreadable-file"]);
    }

    #[test]
    fn report_takes_severity_from_kind_and_range_only_when_given() {
        let whole = UNREADABLE_FILE.report(ProjectPath::new("a.txt"), None, "開けません");
        assert_eq!(whole.severity, Severity::Error);
        assert_eq!(whole.code, UNREADABLE_FILE.code);
        assert_eq!(whole.message, "開けません");
        assert_eq!(whole.range, None);
        assert!(whole.data.is_empty());

        let part = MISSING_TITLE.report(ProjectPath::new("a.txt"), Some(range()), "ありません");
        assert_eq!(part.severity, Severity::Warning);
        assert_eq!(part.range, Some(range()));
    }

    #[test]
    fn note_report_names_original_and_reason() {
        let report = UNSUPPORTED_NOTE.note_report(
            ProjectPath::new("a.txt"),
            range(),
            "［＃割り注］",
            "割り注に当たる注釈がありません",
            Outcome::Note,
        );
        assert_eq!(
            report.message,
            "注記［＃割り注］は変換できません。割り注に当たる注釈がありません。\
             元の書き方は、情報 aozora_note として残しました"
        );
        assert_eq!(report.severity, Severity::Warning);
        assert_eq!(report.path, ProjectPath::new("a.txt"));
        assert_eq!(report.range, Some(range()));
        assert_eq!(report.data["note"], "［＃割り注］");
    }

    #[test]
    fn note_report_says_ruby_and_where_the_original_went() {
        let message = |kind: Kind, original, reason, outcome| {
            kind.note_report(
                ProjectPath::new("a.txt"),
                range(),
                original,
                reason,
                outcome,
            )
            .message
        };
        assert_eq!(
            message(RUBY, "《》", "読みがありません", Outcome::Dropped),
            "ルビ《》は変換できません。読みがありません。元の書き方は、残せませんでした"
        );
        for (original, start) in [("《わがはい", "ルビ《"), ("［＃傍点", "注記［＃")]
        {
            let text = message(
                UNCLOSED_MARK,
                original,
                "閉じる記号がありません",
                Outcome::Text,
            );
            assert!(text.starts_with(start), "{text}");
            assert!(
                text.ends_with("元の書き方は、本文に文字として残しました"),
                "{text}"
            );
        }
    }
}
