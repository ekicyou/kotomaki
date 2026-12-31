//! 人が読む形式と JSON の書き出し。

use std::io::{ErrorKind, Write};

use kotomaki_core::project::{Layer, LayerOrigin};
use kotomaki_core::report::{FORMAT_VERSION, ProjectPath, Report, Severity, TextRange};
use serde::Serialize;

use crate::import::Counts;

/// コマンドの結果。書き出す文字列と、終了コード。
pub(crate) struct Outcome {
    stdout: String,
    stderr: String,
    code: u8,
}

impl Outcome {
    /// 終了コードは、エラーの報告があれば 1、なければ 0 とする。
    pub(crate) fn new(stdout: String, stderr: String, reports: &[Report]) -> Outcome {
        let failed = reports
            .iter()
            .any(|report| report.severity == Severity::Error);
        Outcome {
            stdout,
            stderr,
            code: failed.into(),
        }
    }

    /// 2つの出し先に書き、終了コードを返す。書けなければ、日本語の理由を返す。
    ///
    /// 標準出力に書けなければ、標準エラー出力には理由だけが出るように、何も書かない。
    pub(crate) fn write(
        &self,
        stdout: &mut impl Write,
        stderr: &mut impl Write,
    ) -> Result<u8, String> {
        write(stdout, &self.stdout)?;
        write(stderr, &self.stderr)?;
        Ok(self.code)
    }
}

/// 一覧の1件。本文のファイルと、それに効く注釈と CSS。
#[derive(Serialize)]
pub(crate) struct FileEntry {
    pub(crate) path: ProjectPath,
    pub(crate) rules: Vec<RulesEntry>,
    pub(crate) css: Vec<Layer>,
}

/// 効く注釈ファイルの1件。
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct RulesEntry {
    pub(crate) path: ProjectPath,
    /// 取り込まれたファイルでは、入口のファイルと同じ値。
    pub(crate) origin: LayerOrigin,
    /// 直接取り込んでいるファイル。取り込まれていなければ `None`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) included_from: Option<ProjectPath>,
}

#[derive(Serialize)]
struct CheckOutput<'a> {
    version: u32,
    reports: &'a [Report],
}

#[derive(Serialize)]
struct ListOutput<'a> {
    version: u32,
    files: &'a [FileEntry],
    reports: &'a [Report],
}

#[derive(Serialize)]
struct ImportOutput<'a> {
    version: u32,
    counts: Counts,
    reports: &'a [Report],
}

/// 一覧を、人が読む形式にする。
pub(crate) fn list_text(files: &[FileEntry]) -> String {
    if files.is_empty() {
        return "本文のファイルはありません\n".to_owned();
    }
    let mut text = String::new();
    for file in files {
        text += &format!("{}\n", escaped(file.path.as_str()));
        for entry in &file.rules {
            let from = entry.included_from.as_ref();
            text += &layer_line("注釈  ", &entry.path, entry.origin, from);
        }
        for layer in &file.css {
            text += &layer_line("CSS   ", &layer.path, layer.origin, None);
        }
    }
    text
}

fn layer_line(
    kind: &str,
    path: &ProjectPath,
    origin: LayerOrigin,
    included_from: Option<&ProjectPath>,
) -> String {
    let from = included_from.map(|from| format!("{} から取り込み", escaped(from.as_str())));
    let note = match (origin, from) {
        (LayerOrigin::Folder, None) => String::new(),
        (LayerOrigin::Folder, Some(from)) => format!("（{from}）"),
        (LayerOrigin::Edition, None) => "（出力の設定）".to_owned(),
        (LayerOrigin::Edition, Some(from)) => format!("（出力の設定、{from}）"),
    };
    format!("  {kind}{}{note}\n", escaped(path.as_str()))
}

/// 報告を、人が読む形式にする。`data` は出さない。
pub(crate) fn reports_text(reports: &[Report]) -> String {
    let mut text = String::new();
    for report in reports {
        let severity = match report.severity {
            Severity::Error => "エラー",
            Severity::Warning => "警告",
        };
        text += &format!(
            "{}: {severity}: {} [{}]\n",
            place(&report.path, report.range),
            escaped(&report.message),
            report.code.as_str()
        );
        for related in &report.related {
            text += &format!(
                "  {}: {}\n",
                place(&related.path, related.range),
                escaped(&related.message)
            );
        }
    }
    text
}

fn place(path: &ProjectPath, range: Option<TextRange>) -> String {
    let path = escaped(path.as_str());
    match range {
        Some(TextRange { start, .. }) => format!("{path}:{}:{}", start.line, start.column),
        None => path,
    }
}

/// 誤りと警告の件数の行。
pub(crate) fn count_line(reports: &[Report]) -> String {
    let errors = reports
        .iter()
        .filter(|report| report.severity == Severity::Error)
        .count();
    let warnings = reports.len() - errors;
    format!("エラー {errors} 件、警告 {warnings} 件\n")
}

/// 取り込みで、ルビと注記を扱い方ごとに数えた件数の行。
pub(crate) fn import_count_line(counts: Counts) -> String {
    format!(
        "変換 {} 件、情報として残した注記 {} 件、報告だけの注記 {} 件\n",
        counts.converted, counts.kept_as_info, counts.reported_only
    )
}

/// `check` の結果の JSON。
pub(crate) fn check_json(reports: &[Report]) -> String {
    json(&CheckOutput {
        version: FORMAT_VERSION,
        reports,
    })
}

/// `list` の結果の JSON。
pub(crate) fn list_json(files: &[FileEntry], reports: &[Report]) -> String {
    json(&ListOutput {
        version: FORMAT_VERSION,
        files,
        reports,
    })
}

/// `import` の結果の JSON。
pub(crate) fn import_json(counts: Counts, reports: &[Report]) -> String {
    json(&ImportOutput {
        version: FORMAT_VERSION,
        counts,
        reports,
    })
}

fn json(value: &impl Serialize) -> String {
    let mut text =
        serde_json::to_string_pretty(value).expect("キーが文字列の値だけなので、JSON にできる");
    text.push('\n');
    text
}

/// 制御文字を `\n` や `\u{1b}` の形にして、1行に収まる文字列にする。
pub(crate) fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() {
            escaped.extend(c.escape_default());
        } else {
            escaped.push(c);
        }
    }
    escaped
}

/// まとめた出力を書く。相手が先に閉じたときは成功とし、ほかの失敗は日本語の理由を返す。
fn write(out: &mut impl Write, text: &str) -> Result<(), String> {
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(cause) if cause.kind() != ErrorKind::BrokenPipe => {
            Err(format!("結果を書き出せませんでした（{cause}）"))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use kotomaki_core::report::{Code, LineIndex, Related};
    use serde_json::json;

    use super::*;

    const MISSING: Code = Code::new("layout/edition-file-missing");
    const UNEVEN: Code = Code::new("layout/uneven-digits");

    fn layer(path: &str, origin: LayerOrigin) -> Layer {
        Layer {
            path: ProjectPath::new(path),
            origin,
        }
    }

    fn rules(path: &str, origin: LayerOrigin, included_from: Option<&str>) -> RulesEntry {
        RulesEntry {
            path: ProjectPath::new(path),
            origin,
            included_from: included_from.map(ProjectPath::new),
        }
    }

    fn entry() -> FileEntry {
        FileEntry {
            path: ProjectPath::new("020_第一章/010_出会い.md"),
            rules: vec![
                rules("_kotomaki.rules", LayerOrigin::Folder, None),
                rules("判型/文庫.rules", LayerOrigin::Edition, None),
            ],
            css: vec![layer("_kotomaki.css", LayerOrigin::Folder)],
        }
    }

    /// 4行目の9列目から始まる範囲。
    fn range() -> TextRange {
        let text = "a\nb\nc\nrules = \"x\"\n";
        LineIndex::new(text).range(14..17)
    }

    fn related(path: &str, message: &str, range: Option<TextRange>) -> Related {
        Related {
            path: ProjectPath::new(path),
            message: message.to_owned(),
            range,
        }
    }

    fn missing() -> Report {
        Report::error(
            MISSING,
            ProjectPath::new("kotomaki.toml"),
            "注釈のファイル「判型/文庫.rules」がありません",
        )
        .with_range(range())
    }

    fn uneven() -> Report {
        Report::warning(
            UNEVEN,
            ProjectPath::new("020_第一章"),
            "番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md）",
        )
        .with_related(related("020_第一章/2_再会.md", "1桁の番号", None))
        .with_related(related("020_第一章/10_別れ.md", "2桁の番号", None))
        .with_data("detail", json!("出さない情報"))
    }

    #[test]
    fn list_marks_the_kind_and_the_edition_layers() {
        assert_eq!(
            list_text(&[entry()]),
            "020_第一章/010_出会い.md\n\
             \x20 注釈  _kotomaki.rules\n\
             \x20 注釈  判型/文庫.rules（出力の設定）\n\
             \x20 CSS   _kotomaki.css\n"
        );
    }

    #[test]
    fn files_follow_each_other_and_may_have_no_layers() {
        let bare = |path| FileEntry {
            path: ProjectPath::new(path),
            rules: Vec::new(),
            css: Vec::new(),
        };
        assert_eq!(
            list_text(&[bare("010.md"), bare("020.md")]),
            "010.md\n020.md\n"
        );
    }

    #[test]
    fn empty_list_says_so() {
        assert_eq!(list_text(&[]), "本文のファイルはありません\n");
    }

    #[test]
    fn reports_show_the_position_and_the_related_places() {
        let reports = [missing(), uneven()];
        assert_eq!(
            reports_text(&reports) + &count_line(&reports),
            "kotomaki.toml:4:9: エラー: 注釈のファイル「判型/文庫.rules」がありません \
             [layout/edition-file-missing]\n\
             020_第一章: 警告: 番号の桁数がそろっていません（1桁: 2_再会.md、2桁: 10_別れ.md） \
             [layout/uneven-digits]\n\
             \x20 020_第一章/2_再会.md: 1桁の番号\n\
             \x20 020_第一章/10_別れ.md: 2桁の番号\n\
             エラー 1 件、警告 1 件\n"
        );
    }

    #[test]
    fn related_place_with_a_range_shows_line_and_column() {
        let report = Report::warning(UNEVEN, ProjectPath::root(), "説明").with_related(related(
            "a.md",
            "ここ",
            Some(range()),
        ));
        assert_eq!(
            reports_text(&[report]),
            ".: 警告: 説明 [layout/uneven-digits]\n  a.md:4:9: ここ\n"
        );
    }

    #[test]
    fn no_reports_are_counted_as_zero() {
        assert_eq!(reports_text(&[]), "");
        assert_eq!(count_line(&[]), "エラー 0 件、警告 0 件\n");
    }

    #[test]
    fn control_characters_are_escaped() {
        assert_eq!(
            escaped("a\nb\r\tc\u{1b}[0m\u{7f}\u{85} \\ \"文\u{3000}'"),
            "a\\nb\\r\\tc\\u{1b}[0m\\u{7f}\\u{85} \\ \"文\u{3000}'"
        );
    }

    #[test]
    fn each_report_and_entry_stays_on_its_line() {
        let report = Report::error(MISSING, ProjectPath::new("a\nb"), "名前「c\nd」")
            .with_related(related("e\u{1b}f", "g\rh", None));
        assert_eq!(
            reports_text(&[report]),
            "a\\nb: エラー: 名前「c\\nd」 [layout/edition-file-missing]\n  e\\u{1b}f: g\\rh\n"
        );
        let file = FileEntry {
            path: ProjectPath::new("a\nb.md"),
            rules: vec![rules("c\nd.rules", LayerOrigin::Folder, Some("g\nh.rules"))],
            css: vec![layer("e\nf.css", LayerOrigin::Edition)],
        };
        assert_eq!(
            list_text(&[file]),
            "a\\nb.md\n  注釈  c\\nd.rules（g\\nh.rules から取り込み）\n  CSS   e\\nf.css（出力の設定）\n"
        );
    }

    #[test]
    fn list_json_has_version_files_and_reports_in_order() {
        let text = list_json(&[entry()], &[]);
        assert!(text.ends_with("}\n") && !text.starts_with('\u{feff}'));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            json!({
                "version": 1,
                "files": [{
                    "path": "020_第一章/010_出会い.md",
                    "rules": [
                        { "path": "_kotomaki.rules", "origin": "folder" },
                        { "path": "判型/文庫.rules", "origin": "edition" }
                    ],
                    "css": [{ "path": "_kotomaki.css", "origin": "folder" }]
                }],
                "reports": []
            })
        );
        let order = [
            "\"version\"",
            "\"files\"",
            "\"path\"",
            "\"rules\"",
            "\"css\"",
            "\"reports\"",
        ]
        .map(|key| text.find(key).unwrap());
        assert!(order.is_sorted(), "{text}");
    }

    #[test]
    fn empty_arrays_are_not_omitted() {
        let file = FileEntry {
            path: ProjectPath::new("010.md"),
            rules: Vec::new(),
            css: Vec::new(),
        };
        let value: serde_json::Value = serde_json::from_str(&list_json(&[file], &[])).unwrap();
        assert_eq!(
            value["files"][0],
            json!({"path": "010.md", "rules": [], "css": []})
        );
        let value: serde_json::Value = serde_json::from_str(&list_json(&[], &[])).unwrap();
        assert_eq!(value, json!({"version": 1, "files": [], "reports": []}));
    }

    #[test]
    fn check_json_keeps_every_field_and_the_real_characters() {
        let odd = Report::error(MISSING, ProjectPath::new("a\nb"), "c\u{1b}d");
        let reports = [uneven(), odd];
        let text = check_json(&reports);
        assert!(text.ends_with("}\n"));
        assert!(text.find("\"version\"").unwrap() < text.find("\"reports\"").unwrap());
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            json!({"version": 1, "reports": serde_json::to_value(&reports).unwrap()})
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["reports"][1]["path"],
            "a\nb"
        );
    }

    fn counts() -> Counts {
        Counts {
            converted: 12,
            kept_as_info: 3,
            reported_only: 0,
        }
    }

    #[test]
    fn import_counts_are_one_line() {
        assert_eq!(
            import_count_line(counts()),
            "変換 12 件、情報として残した注記 3 件、報告だけの注記 0 件\n"
        );
    }

    #[test]
    fn import_json_has_version_counts_and_reports_in_order() {
        let reports = [uneven()];
        let text = import_json(counts(), &reports);
        assert!(text.ends_with("}\n"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            json!({
                "version": 1,
                "counts": { "converted": 12, "kept_as_info": 3, "reported_only": 0 },
                "reports": serde_json::to_value(&reports).unwrap()
            })
        );
        let order = ["\"version\"", "\"counts\"", "\"reports\""].map(|key| text.find(key).unwrap());
        assert!(order.is_sorted(), "{text}");
    }

    /// 書くときか、まとめて送るときに、決めた誤りを返す出力先。
    struct Failing {
        kind: io::ErrorKind,
        on_flush: bool,
    }

    impl Write for Failing {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.on_flush {
                Ok(bytes.len())
            } else {
                Err(io::Error::new(self.kind, "OS の説明"))
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(self.kind, "OS の説明"))
        }
    }

    #[test]
    fn writes_the_whole_text() {
        let mut out = Vec::new();
        assert_eq!(write(&mut out, "本文\n"), Ok(()));
        assert_eq!(out, "本文\n".as_bytes());
    }

    #[test]
    fn closed_reader_is_not_a_failure_but_other_errors_are() {
        for on_flush in [false, true] {
            let mut closed = Failing {
                kind: io::ErrorKind::BrokenPipe,
                on_flush,
            };
            assert_eq!(write(&mut closed, "a"), Ok(()));
            let mut full = Failing {
                kind: io::ErrorKind::StorageFull,
                on_flush,
            };
            assert_eq!(
                write(&mut full, "a"),
                Err("結果を書き出せませんでした（OS の説明）".to_owned())
            );
        }
    }
}
