//! 報告：根からの相対パス、位置と範囲、報告の型と並べ方。

mod path;
mod position;

use std::cmp::Ordering;

use serde::Serialize;

pub use path::ProjectPath;
pub use position::{LineIndex, Position, TextRange};

/// 報告の JSON の形式の版。
pub const FORMAT_VERSION: u32 = 1;

/// 報告の種別。`<区分>/<名前>` の形。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct Code(&'static str);

impl Code {
    /// 書き方が誤っていれば panic する。定数に入れると、ビルドの時点で誤りが見つかる。
    ///
    /// 区分と名前は、どちらも1文字以上の、半角の英小文字、数字、`-`。
    pub const fn new(code: &'static str) -> Self {
        assert!(
            is_code(code.as_bytes()),
            "報告の種別は `<区分>/<名前>` の形で、半角の英小文字、数字、`-` だけで書く"
        );
        Self(code)
    }

    /// 種別の文字列。
    pub const fn as_str(&self) -> &'static str {
        self.0
    }
}

const fn is_code(bytes: &[u8]) -> bool {
    let mut at = 0;
    let mut part_length = 0;
    let mut slashes = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'a'..=b'z' | b'0'..=b'9' | b'-' => part_length += 1,
            b'/' if part_length > 0 => {
                slashes += 1;
                part_length = 0;
            }
            _ => return false,
        }
        at += 1;
    }
    slashes == 1 && part_length > 0
}

/// 報告の重要度。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// 誤り。
    Error,
    /// 警告。
    Warning,
}

/// 報告の1件。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Report {
    /// 報告の種別。
    pub code: Code,
    /// 報告の重要度。
    pub severity: Severity,
    /// 人が読む日本語の説明。
    pub message: String,
    /// 問題のあるファイルかフォルダ。
    pub path: ProjectPath,
    /// ファイルの中の範囲。ファイルやフォルダの全体についての報告では `None`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<TextRange>,
    /// 関係するほかの場所。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Related>,
    /// 道具が使う付加の情報。キーの名前と意味は、種別ごとに決める。
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub data: serde_json::Map<String, serde_json::Value>,
}

impl Report {
    /// 誤りの報告。
    pub fn error(code: Code, path: ProjectPath, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, code, path, message.into())
    }

    /// 警告の報告。
    pub fn warning(code: Code, path: ProjectPath, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, code, path, message.into())
    }

    /// ファイルの中の範囲を付ける。
    pub fn with_range(mut self, range: TextRange) -> Self {
        self.range = Some(range);
        self
    }

    /// 関係する場所を1つ足す。
    pub fn with_related(mut self, related: Related) -> Self {
        self.related.push(related);
        self
    }

    /// 付加の情報を1つ足す。同じキーの値は置き換える。
    pub fn with_data(mut self, key: &str, value: serde_json::Value) -> Self {
        self.data.insert(key.to_owned(), value);
        self
    }

    fn new(severity: Severity, code: Code, path: ProjectPath, message: String) -> Self {
        Self {
            code,
            severity,
            message,
            path,
            range: None,
            related: Vec::new(),
            data: serde_json::Map::new(),
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        self.path
            .cmp(&other.path)
            .then_with(|| self.range.cmp(&other.range))
            .then_with(|| self.code.cmp(&other.code))
            .then_with(|| self.message.cmp(&other.message))
    }
}

/// 報告に関係するほかの場所。
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Related {
    /// 関係するファイルかフォルダ。
    pub path: ProjectPath,
    /// その場所についての日本語の説明。
    pub message: String,
    /// ファイルの中の範囲。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<TextRange>,
}

/// 報告を決まった順に並べる。
///
/// パス、範囲の開始、範囲の終了、種別、説明の順に比べ、範囲のない報告を先に置く。
/// どれも同じ報告は、渡された順のままにする。
pub fn sort_reports(reports: &mut [Report]) {
    reports.sort_by(Report::compare);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CODE: Code = Code::new("layout/link");

    fn range(start: usize, end: usize) -> TextRange {
        LineIndex::new("abcdef").range(start..end)
    }

    fn report(path: &str, message: &str) -> Report {
        Report::warning(CODE, ProjectPath::new(path), message)
    }

    #[test]
    fn code_keeps_a_well_formed_text() {
        for text in ["layout/link", "body/a", "a-1/2-b", "0/-"] {
            assert_eq!(Code::new(text).as_str(), text);
        }
    }

    #[test]
    fn code_rejects_a_malformed_text() {
        for text in [
            "",
            "/",
            "layout",
            "layout/",
            "/link",
            "layout/link/more",
            "layout//link",
            "Layout/link",
            "layout/Link",
            "layout/not_nfc",
            "layout/not nfc",
            "layout.link",
            "layout\\link",
            "layout/リンク",
            "layout/link\n",
        ] {
            assert!(
                std::panic::catch_unwind(|| Code::new(text)).is_err(),
                "{text:?}"
            );
        }
    }

    #[test]
    fn format_version_is_one() {
        assert_eq!(FORMAT_VERSION, 1);
    }

    #[test]
    fn serializes_without_empty_fields() {
        let error = Report::error(CODE, ProjectPath::root(), "説明");
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "code": "layout/link",
                "severity": "error",
                "message": "説明",
                "path": ".",
            })
        );
        assert_eq!(
            serde_json::to_value(report("本文", "説明")).unwrap()["severity"],
            json!("warning")
        );
    }

    #[test]
    fn serializes_all_fields() {
        let full = report("本文/010.md", "説明")
            .with_range(range(1, 2))
            .with_related(Related {
                path: ProjectPath::new("本文/020.md"),
                message: "一つ目".to_owned(),
                range: Some(range(0, 0)),
            })
            .with_related(Related {
                path: ProjectPath::new("本文/030.md"),
                message: "二つ目".to_owned(),
                range: None,
            })
            .with_data("detail", json!("text"))
            .with_data("count", json!(2));
        assert_eq!(
            serde_json::to_value(full).unwrap(),
            json!({
                "code": "layout/link",
                "severity": "warning",
                "message": "説明",
                "path": "本文/010.md",
                "range": {
                    "start": { "offset": 1, "line": 1, "column": 2 },
                    "end": { "offset": 2, "line": 1, "column": 3 },
                },
                "related": [
                    {
                        "path": "本文/020.md",
                        "message": "一つ目",
                        "range": {
                            "start": { "offset": 0, "line": 1, "column": 1 },
                            "end": { "offset": 0, "line": 1, "column": 1 },
                        },
                    },
                    { "path": "本文/030.md", "message": "二つ目" },
                ],
                "data": { "detail": "text", "count": 2 },
            })
        );
    }

    #[test]
    fn sorts_by_path_range_code_and_message() {
        let coded = |code, message| {
            Report::error(Code::new(code), ProjectPath::new("a"), message).with_range(range(2, 3))
        };
        let expected = vec![
            report(".", "z"),
            report("a", "z"),
            report("a", "a").with_range(range(1, 4)),
            report("a", "a").with_range(range(2, 2)),
            coded("layout/a", "z"),
            coded("layout/b", "a"),
            coded("layout/b", "b"),
            report("a/b", "a"),
            report("a.md", "a"),
        ];
        let mut reports = expected.clone();
        reports.reverse();
        sort_reports(&mut reports);
        assert_eq!(reports, expected);
    }

    #[test]
    fn sort_keeps_the_order_of_equal_keys() {
        let mut reports: Vec<Report> = (0..64)
            .map(|index| {
                let path = if index % 2 == 0 { "b" } else { "a" };
                report(path, "同じ").with_data("index", json!(index))
            })
            .collect();
        sort_reports(&mut reports);
        let order: Vec<u64> = reports
            .iter()
            .map(|report| report.data["index"].as_u64().unwrap())
            .collect();
        let expected: Vec<u64> = (1..64).step_by(2).chain((0..64).step_by(2)).collect();
        assert_eq!(order, expected);
    }
}
