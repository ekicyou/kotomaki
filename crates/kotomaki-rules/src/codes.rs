//! `rules/…` の報告の種別と重さの表。

use kotomaki_core::report::{Code, ProjectPath, Report, Severity};

/// 報告の種類：名前と、いつも同じ重さ。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub struct RuleCode {
    /// 種類の名前。
    pub code: Code,
    /// 重さ。
    pub severity: Severity,
}

impl RuleCode {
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

/// 注釈ファイルを UTF-8 として読めない。
pub const INVALID_UTF8: RuleCode = RuleCode::error("rules/invalid-utf8");
/// 注釈ファイルを開けない。
pub const UNREADABLE_FILE: RuleCode = RuleCode::error("rules/unreadable-file");
/// 定義の行が文法に合わない（欄の数、使えない記号、エスケープ、後ろのコメントなど）。
pub const SYNTAX: RuleCode = RuleCode::error("rules/syntax");
/// 指定の行が文法に合わない。
pub const DIRECTIVE_SYNTAX: RuleCode = RuleCode::error("rules/directive-syntax");
/// 定義名・ラベル・属性の名前に使えない文字がある。
pub const NAME_INVALID: RuleCode = RuleCode::error("rules/name-invalid");
/// 定義名が予約語（`when`・`speaker`・指示の名前・`priority`）である。
pub const NAME_RESERVED: RuleCode = RuleCode::error("rules/name-reserved");
/// 正規表現の書き方に誤りがある。
pub const REGEX_SYNTAX: RuleCode = RuleCode::error("rules/regex-syntax");
/// 正規表現が範囲の外の機能を使っている。
pub const REGEX_UNSUPPORTED: RuleCode = RuleCode::error("rules/regex-unsupported");
/// 知らないブロックの種類の名前である。
pub const UNKNOWN_BLOCK: RuleCode = RuleCode::error("rules/unknown-block");
/// 知らない条件のキーか、予約されたキーである。
pub const UNKNOWN_CONDITION: RuleCode = RuleCode::error("rules/unknown-condition");
/// 条件の値が形に合わない、一緒に書く条件がない、同じ条件を2回書いている。
pub const CONDITION_VALUE: RuleCode = RuleCode::error("rules/condition-value");
/// 注釈内容か、引き継いだ属性が、マッチにないラベルを指している。
pub const LABEL_UNKNOWN: RuleCode = RuleCode::error("rules/label-unknown");
/// 同じラベルを2回付けている。繰り返しの中に付けている。
pub const LABEL_DUPLICATE: RuleCode = RuleCode::error("rules/label-duplicate");
/// 指示・情報・優先度の値が形に合わない。
pub const ATTRIBUTE_VALUE: RuleCode = RuleCode::error("rules/attribute-value");
/// 同じ名前の属性を2回書いている。
pub const ATTRIBUTE_DUPLICATE: RuleCode = RuleCode::error("rules/attribute-duplicate");
/// マッチが空で、注釈内容が空でない。
pub const EMPTY_MATCH: RuleCode = RuleCode::error("rules/empty-match");
/// 自分の名前を参照しているが、1つ前の定義がない。
pub const SELF_REFERENCE_WITHOUT_PREVIOUS: RuleCode =
    RuleCode::error("rules/self-reference-without-previous");
/// 参照した名前の定義がなく、組み込みの名前でもない。
pub const UNDEFINED_NAME: RuleCode = RuleCode::error("rules/undefined-name");
/// 定義の参照が循環している。
pub const REFERENCE_CYCLE: RuleCode = RuleCode::error("rules/reference-cycle");
/// include のパスが絶対パスか、`\` を含むか、`.rules` で終わらない。
pub const INCLUDE_PATH: RuleCode = RuleCode::error("rules/include-path");
/// 取り込み先のファイルがない。
pub const INCLUDE_MISSING: RuleCode = RuleCode::error("rules/include-missing");
/// 取り込みが循環している。
pub const INCLUDE_CYCLE: RuleCode = RuleCode::error("rules/include-cycle");
/// 継承を止める指定が、効かないファイルに書かれている。
pub const NO_INHERIT_INEFFECTIVE: RuleCode = RuleCode::warning("rules/no-inherit-ineffective");
/// 継承を止める指定が、1つのファイルに2回以上書かれている。
pub const NO_INHERIT_DUPLICATE: RuleCode = RuleCode::warning("rules/no-inherit-duplicate");

/// 注釈ルールについての報告の種類の一覧。
pub const RULE_CODES: &[RuleCode] = &[
    INVALID_UTF8,
    UNREADABLE_FILE,
    SYNTAX,
    DIRECTIVE_SYNTAX,
    NAME_INVALID,
    NAME_RESERVED,
    REGEX_SYNTAX,
    REGEX_UNSUPPORTED,
    UNKNOWN_BLOCK,
    UNKNOWN_CONDITION,
    CONDITION_VALUE,
    LABEL_UNKNOWN,
    LABEL_DUPLICATE,
    ATTRIBUTE_VALUE,
    ATTRIBUTE_DUPLICATE,
    EMPTY_MATCH,
    SELF_REFERENCE_WITHOUT_PREVIOUS,
    UNDEFINED_NAME,
    REFERENCE_CYCLE,
    INCLUDE_PATH,
    INCLUDE_MISSING,
    INCLUDE_CYCLE,
    NO_INHERIT_INEFFECTIVE,
    NO_INHERIT_DUPLICATE,
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn table_has_these_names_and_severities() {
        use Severity::{Error, Warning};
        let expected = [
            ("rules/invalid-utf8", Error),
            ("rules/unreadable-file", Error),
            ("rules/syntax", Error),
            ("rules/directive-syntax", Error),
            ("rules/name-invalid", Error),
            ("rules/name-reserved", Error),
            ("rules/regex-syntax", Error),
            ("rules/regex-unsupported", Error),
            ("rules/unknown-block", Error),
            ("rules/unknown-condition", Error),
            ("rules/condition-value", Error),
            ("rules/label-unknown", Error),
            ("rules/label-duplicate", Error),
            ("rules/attribute-value", Error),
            ("rules/attribute-duplicate", Error),
            ("rules/empty-match", Error),
            ("rules/self-reference-without-previous", Error),
            ("rules/undefined-name", Error),
            ("rules/reference-cycle", Error),
            ("rules/include-path", Error),
            ("rules/include-missing", Error),
            ("rules/include-cycle", Error),
            ("rules/no-inherit-ineffective", Warning),
            ("rules/no-inherit-duplicate", Warning),
        ];
        let actual: Vec<_> = RULE_CODES
            .iter()
            .map(|rule| (rule.code.as_str(), rule.severity))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn names_are_distinct_under_rules_with_22_errors_and_2_warnings() {
        let names: HashSet<_> = RULE_CODES.iter().map(|rule| rule.code.as_str()).collect();
        assert_eq!(names.len(), RULE_CODES.len());
        assert!(names.iter().all(|name| name.starts_with("rules/")));
        let count = |severity| RULE_CODES.iter().filter(|r| r.severity == severity).count();
        assert_eq!(count(Severity::Error), 22);
        assert_eq!(count(Severity::Warning), 2);
    }

    #[test]
    fn report_takes_code_and_severity_from_the_rule() {
        for &rule in RULE_CODES {
            let report = rule.report(ProjectPath::new("a.rules"), "説明");
            assert_eq!(report.code, rule.code);
            assert_eq!(report.severity, rule.severity);
            assert_eq!(report.path, ProjectPath::new("a.rules"));
            assert_eq!(report.message, "説明");
        }
    }
}
