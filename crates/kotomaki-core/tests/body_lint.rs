//! 本文のリンターの確認：報告の種類の表、種類ごとの報告、並び順。

use std::collections::BTreeSet;

use kotomaki_core::lint::{
    AssetLookup, AssetStatus, RULES, UNREADABLE_FILE, lint_document, lint_file,
};
use kotomaki_core::markdown::{FileInput, ReadOptions, read_file};
use kotomaki_core::model::{Document, ParsedFile};
use kotomaki_core::report::{LineIndex, ProjectPath, Report, Severity};
use serde_json::json;

/// 決めたパスの画像だけがある、メモリの上の AssetLookup。
struct MemoryAssets(BTreeSet<&'static str>);

impl MemoryAssets {
    fn new(paths: &[&'static str]) -> Self {
        Self(paths.iter().copied().collect())
    }
}

impl AssetLookup for MemoryAssets {
    fn lookup(&self, path: &str) -> AssetStatus {
        if self.0.contains(path) {
            AssetStatus::Found
        } else {
            AssetStatus::Missing
        }
    }
}

fn read(path: &str, bytes: &[u8]) -> ParsedFile {
    read_file(FileInput { path, bytes }, &ReadOptions::default())
}

fn lint_one(path: &str, bytes: &[u8]) -> Vec<Report> {
    lint_file(&read(path, bytes), &MemoryAssets::new(&[]))
}

fn lint_all(files: &[(&str, &[u8])]) -> Vec<Report> {
    let files = files.iter().map(|(path, bytes)| read(path, bytes));
    let document = Document::assemble(files.collect());
    lint_document(&document, &MemoryAssets::new(&[]))
}

fn places(reports: &[Report]) -> Vec<(&str, &str)> {
    reports
        .iter()
        .map(|report| (report.path.as_str(), report.code.as_str()))
        .collect()
}

#[test]
fn every_rule_has_a_fixed_name_and_severity() {
    use Severity::{Error, Warning};
    let rules: Vec<_> = RULES
        .iter()
        .map(|rule| (rule.code.as_str(), rule.severity))
        .collect();
    assert_eq!(
        rules,
        [
            ("body/invalid-utf8", Error),
            ("body/unreadable-file", Error),
            ("body/front-matter-invalid", Error),
            ("body/format-emphasis", Warning),
            ("body/format-class", Warning),
            ("body/format-html", Warning),
            ("body/format-instruction", Warning),
            ("body/attribute-malformed", Warning),
            ("body/setext-heading", Warning),
            ("body/indented-code", Warning),
            ("body/trailing-space-break", Warning),
            ("body/unknown-alert", Warning),
            ("body/undefined-link-reference", Warning),
            ("body/image-not-found", Error),
            ("body/image-absolute-path", Warning),
            ("body/footnote-undefined", Error),
            ("body/footnote-unused", Warning),
            ("body/duplicate-id", Error),
            ("body/unresolved-reference", Error),
            ("body/attribute-conflict", Error),
        ]
    );
}

#[test]
fn a_rule_makes_a_report_outside_the_linter() {
    let report = UNREADABLE_FILE.report(ProjectPath::new("本文/010.md"), "説明");
    assert_eq!(
        serde_json::to_value(report).unwrap(),
        json!({
            "code": "body/unreadable-file",
            "severity": "error",
            "message": "説明",
            "path": "本文/010.md",
        })
    );
}

#[test]
fn reports_where_a_file_stops_being_utf8_without_a_range() {
    for (bytes, offset, message) in [
        (
            &b"\xFF"[..],
            0,
            "先頭から 1 バイト目から UTF-8 として読めません",
        ),
        (
            b"\xEF\xBB\xBFa\n\xE3\x81",
            5,
            "先頭から 6 バイト目から UTF-8 として読めません",
        ),
    ] {
        assert_eq!(
            serde_json::to_value(lint_one("本文/010.md", bytes)).unwrap(),
            json!([{
                "code": "body/invalid-utf8",
                "severity": "error",
                "message": message,
                "path": "本文/010.md",
                "data": { "offset": offset },
            }])
        );
    }
}

#[test]
fn reports_an_unreadable_front_matter_with_its_position() {
    let source = "\u{feff}---\r\n題: a\r\n題: b\r\n---\r\n本文\r\n";
    let reports = lint_one("010.md", source.as_bytes());
    assert_eq!(places(&reports), [("010.md", "body/front-matter-invalid")]);
    let report = &reports[0];
    assert_eq!(report.severity, Severity::Error);
    assert_eq!(
        report.message,
        "front matter を読めません。同じキーが2回あります"
    );
    let second = source.rfind('題').unwrap();
    let expected = LineIndex::new(source).range(second..second + '題'.len_utf8());
    assert_eq!((expected.start.line, expected.start.column), (3, 1));
    assert_eq!(report.range, Some(expected));
    assert!(report.data.is_empty());
}

#[test]
fn a_yaml_syntax_error_is_explained_in_our_own_words() {
    let reports = lint_one("010.md", "---\na: [\n---\n".as_bytes());
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].message,
        "front matter を読めません。YAML の書き方が正しくありません"
    );
}

#[test]
fn a_sound_file_has_no_reports() {
    for source in ["", "\n\n", "\u{feff}---\n題: a\n---\n# 題\n\n本文\n"] {
        assert_eq!(lint_one("010.md", source.as_bytes()), [], "{source:?}");
    }
}

#[test]
fn file_names_are_not_checked() {
    let files: [(&str, &[u8]); 3] = [("2_a.md", b"a"), ("10_b.md", b"b"), ("A.MD", b"c")];
    assert_eq!(lint_all(&files), []);
}

#[test]
fn reports_follow_the_order_of_the_files_in_the_document() {
    let invalid_yaml = "---\na\n---\n".as_bytes();
    let files: [(&str, &[u8]); 4] = [
        ("c.md", invalid_yaml),
        ("b.md", "本文".as_bytes()),
        ("a.md", b"\xFF"),
        ("b/a.md", invalid_yaml),
    ];
    let reports = lint_all(&files);
    assert_eq!(
        places(&reports),
        [
            ("c.md", "body/front-matter-invalid"),
            ("a.md", "body/invalid-utf8"),
            ("b/a.md", "body/front-matter-invalid"),
        ]
    );
    assert_eq!(reports, lint_all(&files));
    let each: Vec<Report> = files
        .iter()
        .flat_map(|(path, bytes)| lint_one(path, bytes))
        .collect();
    assert_eq!(reports, each);
}
