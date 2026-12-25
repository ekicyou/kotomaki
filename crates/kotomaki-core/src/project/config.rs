//! `kotomaki.toml` の読み込みと報告。

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use serde_json::Value;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::codes::{CONFIG_NOT_UTF8, CONFIG_SYNTAX, CONFIG_TYPE, CONFIG_UNKNOWN_KEY, CONFIG_VALUE};
use crate::report::{
    Code, LineIndex, ProjectPath, Related, Report, Severity, TextRange, sort_reports,
};

pub(crate) const CONFIG_FILE: &str = "kotomaki.toml";

/// 表の1行：項目の名前と、値を `T` に読む関数。表にない名前は、知らない項目として警告する。
struct Item<T> {
    key: &'static str,
    read: fn(&mut Reader<'_>, &Spanned<DeValue<'_>>, &mut T),
}

const TOP: &[Item<Config>] = &[
    Item {
        key: "body",
        read: |reader, value, config| match value.get_ref() {
            DeValue::Table(table) => reader.read_table(BODY, table, config),
            _ => reader.type_error(value, "「body」は、[body] の見出しの下に書いてください"),
        },
    },
    Item {
        key: "edition",
        read: |reader, value, config| match value.get_ref() {
            DeValue::Array(elements) => config.editions = reader.read_editions(elements),
            _ => reader.type_error(value, EDITION_SHAPE),
        },
    },
];

const BODY: &[Item<Config>] = &[Item {
    key: "reading",
    read: |reader, value, config| {
        if let Some(reading) = reader.read_reading(value) {
            config.reading = reading;
        }
    },
}];

const EDITION: &[Item<EditionDraft>] = &[
    Item {
        key: EDITION_NAME,
        read: |reader, value, edition| edition.name = reader.read_text(value, EDITION_NAME),
    },
    Item {
        key: "rules",
        read: |reader, value, edition| edition.rules = reader.read_layer(value, "rules"),
    },
    Item {
        key: "css",
        read: |reader, value, edition| edition.css = reader.read_layer(value, "css"),
    },
];

const EDITION_NAME: &str = "name";
const EDITION_SHAPE: &str = "「edition」は、[[edition]] の見出しの下に書いてください";

/// `kotomaki.toml` の設定。
pub struct Config {
    /// 本文の読み方。文書の全体で1つ。
    pub reading: ReadingMode,
    /// 出力の設定。`kotomaki.toml` に書かれた順。
    pub editions: Vec<EditionSetting>,
}

/// 本文の読み方。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReadingMode {
    /// 技術文書。
    #[default]
    Technical,
    /// 小説。
    Novel,
}

/// 名前の付いた出力の設定。
pub struct EditionSetting {
    /// 出力の設定の名前。空ではなく、ほかの出力の設定と重ならない。
    pub name: String,
    /// 最後に重ねる注釈のファイル。
    pub rules: Option<LayerSetting>,
    /// 最後に重ねる CSS のファイル。
    pub css: Option<LayerSetting>,
}

/// 出力の設定に書かれたファイルのパス。
pub struct LayerSetting {
    /// `kotomaki.toml` に書かれたままのパス。
    pub path: String,
    /// `kotomaki.toml` の中の、値の範囲。
    pub range: TextRange,
}

/// `kotomaki.toml` の中身を読む。
///
/// 誤りがなければ、設定と警告を返す。誤りがあれば、警告も含む報告のすべてを返す。
pub(crate) fn parse(bytes: &[u8]) -> Result<(Config, Vec<Report>), Vec<Report>> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(vec![Report::error(
            CONFIG_NOT_UTF8,
            ProjectPath::new(CONFIG_FILE),
            "文字コードが UTF-8 ではないので、読み込めませんでした",
        )]);
    };
    let (table, errors) = DeTable::parse_recoverable(text);
    let mut reader = Reader {
        text,
        lines: LineIndex::new(text),
        reports: Vec::new(),
    };
    // `toml` は、書き方の誤りをすべて挙げてから、キーの重複などを挙げる。位置の順ではない。
    let first = errors
        .iter()
        .min_by_key(|error| error.span().map_or(usize::MAX, |span| span.start));
    if let Some(error) = first {
        return Err(vec![reader.syntax_error(error)]);
    }

    let mut config = Config {
        reading: ReadingMode::default(),
        editions: Vec::new(),
    };
    reader.read_table(TOP, table.get_ref(), &mut config);

    let mut reports = reader.reports;
    sort_reports(&mut reports);
    if reports
        .iter()
        .any(|report| report.severity == Severity::Error)
    {
        Err(reports)
    } else {
        Ok((config, reports))
    }
}

#[derive(Default)]
struct EditionDraft {
    name: Option<(String, TextRange)>,
    rules: Option<LayerSetting>,
    css: Option<LayerSetting>,
}

struct Reader<'a> {
    text: &'a str,
    lines: LineIndex<'a>,
    reports: Vec<Report>,
}

impl Reader<'_> {
    fn read_table<T>(&mut self, items: &[Item<T>], table: &DeTable<'_>, target: &mut T) {
        for (key, value) in table {
            if let Some(item) = items.iter().find(|item| item.key == key.get_ref()) {
                (item.read)(self, value, target);
            } else {
                let written = &self.text[key.span()];
                let report = Report::warning(
                    CONFIG_UNKNOWN_KEY,
                    ProjectPath::new(CONFIG_FILE),
                    format!("「{written}」は、知らない項目です"),
                );
                self.reports
                    .push(report.with_range(self.lines.range(key.span())));
            }
        }
    }

    fn read_reading(&mut self, value: &Spanned<DeValue<'_>>) -> Option<ReadingMode> {
        let (text, _) = self.read_text(value, "reading")?;
        match text.as_str() {
            "technical" => Some(ReadingMode::Technical),
            "novel" => Some(ReadingMode::Novel),
            _ => {
                self.value_error(
                    value,
                    "「reading」には、\"technical\" か \"novel\" を書いてください",
                );
                None
            }
        }
    }

    fn read_editions(&mut self, elements: &[Spanned<DeValue<'_>>]) -> Vec<EditionSetting> {
        let mut editions = Vec::new();
        let mut first_names: HashMap<String, TextRange> = HashMap::new();
        for element in elements {
            let DeValue::Table(table) = element.get_ref() else {
                self.type_error(element, EDITION_SHAPE);
                continue;
            };
            let mut draft = EditionDraft::default();
            self.read_table(EDITION, table, &mut draft);
            if !table.contains_key(EDITION_NAME) {
                self.value_error(element, "出力の設定に名前（name）がありません");
            }
            let Some((name, range)) = draft.name else {
                continue;
            };
            if name.is_empty() {
                self.error(CONFIG_VALUE, range, "出力の設定の名前（name）が空です");
                continue;
            }
            match first_names.entry(name.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(range);
                }
                Entry::Occupied(entry) => {
                    let path = ProjectPath::new(CONFIG_FILE);
                    let report = Report::error(
                        CONFIG_VALUE,
                        path.clone(),
                        format!("出力の設定の名前「{name}」が重複しています"),
                    );
                    self.reports
                        .push(report.with_range(range).with_related(Related {
                            path,
                            message: "先に書かれた同じ名前".to_owned(),
                            range: Some(*entry.get()),
                        }));
                }
            }
            editions.push(EditionSetting {
                name,
                rules: draft.rules,
                css: draft.css,
            });
        }
        editions
    }

    fn read_layer(&mut self, value: &Spanned<DeValue<'_>>, key: &str) -> Option<LayerSetting> {
        let (path, range) = self.read_text(value, key)?;
        Some(LayerSetting { path, range })
    }

    fn read_text(
        &mut self,
        value: &Spanned<DeValue<'_>>,
        key: &str,
    ) -> Option<(String, TextRange)> {
        let Some(text) = value.get_ref().as_str() else {
            self.type_error(value, &format!("「{key}」の値は、文字列で書いてください"));
            return None;
        };
        Some((text.to_owned(), self.lines.range(value.span())))
    }

    fn type_error(&mut self, value: &Spanned<DeValue<'_>>, message: &str) {
        self.error(CONFIG_TYPE, self.lines.range(value.span()), message);
    }

    fn value_error(&mut self, value: &Spanned<DeValue<'_>>, message: &str) {
        self.error(CONFIG_VALUE, self.lines.range(value.span()), message);
    }

    fn error(&mut self, code: Code, range: TextRange, message: &str) {
        let report = Report::error(code, ProjectPath::new(CONFIG_FILE), message);
        self.reports.push(report.with_range(range));
    }

    fn syntax_error(&self, error: &toml::de::Error) -> Report {
        let report = Report::error(
            CONFIG_SYNTAX,
            ProjectPath::new(CONFIG_FILE),
            "TOML の書き方に誤りがあります",
        )
        .with_data("detail", Value::from(error.message()));
        match error.span() {
            Some(span) => report.with_range(self.lines.range(span)),
            None => report,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;
    use crate::report::{Code, Position, Severity};

    fn read(text: &str) -> (Config, Vec<Report>) {
        match parse(text.as_bytes()) {
            Ok(read) => read,
            Err(reports) => panic!("{text:?}: {reports:?}"),
        }
    }

    fn read_silently(text: &str) -> Config {
        let (config, reports) = read(text);
        assert_eq!(reports, [], "{text:?}");
        config
    }

    fn reject(text: &str) -> Vec<Report> {
        match parse(text.as_bytes()) {
            Ok((_, reports)) => panic!("{text:?}: {reports:?}"),
            Err(reports) => reports,
        }
    }

    /// `text` の中の、`nth` 番目（0 から）の `part` の範囲。
    fn nth(text: &str, part: &str, nth: usize) -> Option<Range<usize>> {
        let (start, _) = text.match_indices(part).nth(nth).unwrap();
        Some(start..start + part.len())
    }

    fn found(reports: &[Report]) -> Vec<(Code, Option<Range<usize>>)> {
        reports
            .iter()
            .map(|report| {
                assert_eq!(report.path.as_str(), "kotomaki.toml");
                let severity = if report.code == CONFIG_UNKNOWN_KEY {
                    Severity::Warning
                } else {
                    Severity::Error
                };
                assert_eq!(report.severity, severity, "{report:?}");
                assert!(!report.message.is_empty());
                let range = report.range.map(|r| r.start.offset..r.end.offset);
                (report.code, range)
            })
            .collect()
    }

    fn at(offset: usize, line: usize, column: usize) -> Position {
        Position {
            offset,
            line,
            column,
        }
    }

    #[test]
    fn file_without_settings_uses_defaults() {
        for text in [
            "",
            "\u{feff}",
            "\r\n",
            "# 覚え書き\n",
            "[body]\n",
            "edition = []\n",
        ] {
            let config = read_silently(text);
            assert_eq!(config.reading, ReadingMode::Technical, "{text:?}");
            assert!(config.editions.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn reads_the_reading_mode() {
        for (text, expected) in [
            ("[body]\nreading = \"technical\"\n", ReadingMode::Technical),
            ("[body]\nreading = \"novel\"\n", ReadingMode::Novel),
            ("body.reading = 'novel'", ReadingMode::Novel),
            ("body = { reading = \"novel\" }", ReadingMode::Novel),
        ] {
            assert_eq!(read_silently(text).reading, expected, "{text:?}");
        }
    }

    #[test]
    fn reads_editions_in_written_order() {
        let text = "\
[[edition]]
name = \"文庫\"
rules = \"判型/文庫.rules\"
css = \"../共通/文庫.css\"

[[edition]]
name = \"A5\"

[[edition]]
css = \"a5.css\"
name = \"A5 二段\"
";
        let editions = read_silently(text).editions;
        let names: Vec<&str> = editions.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["文庫", "A5", "A5 二段"]);

        let rules = editions[0].rules.as_ref().unwrap();
        assert_eq!(rules.path, "判型/文庫.rules");
        assert_eq!(rules.range.start, at(36, 3, 9));
        assert_eq!(rules.range.end, at(57, 3, 22));
        assert_eq!(editions[0].css.as_ref().unwrap().path, "../共通/文庫.css");
        assert!(editions[1].rules.is_none() && editions[1].css.is_none());
        assert!(editions[2].rules.is_none());
        assert_eq!(editions[2].css.as_ref().unwrap().path, "a5.css");
    }

    #[test]
    fn ranges_count_bom_and_crlf() {
        let text = "\u{feff}[body]\r\nreading = \"縦\"\r\n";
        let reports = reject(text);
        assert_eq!(found(&reports), [(CONFIG_VALUE, nth(text, "\"縦\"", 0))]);
        let range = reports[0].range.unwrap();
        assert_eq!((range.start, range.end), (at(21, 2, 11), at(26, 2, 14)));

        let text = "\u{feff}boddy = 1\r\n";
        let (_, reports) = read(text);
        let range = reports[0].range.unwrap();
        assert_eq!((range.start, range.end), (at(3, 1, 1), at(8, 1, 6)));

        let text = "\u{feff}[[edition]]\r\nname = \"文庫\"\r\nrules = \"a\"\r\n";
        let editions = read_silently(text).editions;
        let range = editions[0].rules.as_ref().unwrap().range;
        assert_eq!((range.start, range.end), (at(41, 3, 9), at(44, 3, 12)));
    }

    #[test]
    fn unknown_keys_are_warnings() {
        let text = "\
title = \"本\"
[body]
\"redi\\u006eg\" = \"novel\"
reading = \"novel\"
[[edition]]
name = \"文庫\"
styles = []
[extra.more]
name = 1
";
        let (config, reports) = read(text);
        assert_eq!(config.reading, ReadingMode::Novel);
        assert_eq!(config.editions.len(), 1);
        assert_eq!(
            found(&reports),
            [
                (CONFIG_UNKNOWN_KEY, nth(text, "title", 0)),
                (CONFIG_UNKNOWN_KEY, nth(text, "\"redi\\u006eg\"", 0)),
                (CONFIG_UNKNOWN_KEY, nth(text, "styles", 0)),
                (CONFIG_UNKNOWN_KEY, nth(text, "extra", 0)),
            ]
        );
        assert!(reports[0].message.contains("title"));
    }

    #[test]
    fn unknown_reading_is_a_value_error() {
        for value in ["\"縦書き\"", "\"Novel\"", "\"\"", "\" novel\""] {
            let text = format!("[body]\nreading = {value}\n");
            assert_eq!(
                found(&reject(&text)),
                [(CONFIG_VALUE, nth(&text, value, 0))]
            );
        }
    }

    #[test]
    fn wrong_types_are_reported_at_the_value() {
        for (text, value) in [
            ("body = \"novel\"", "\"novel\""),
            ("[[body]]\nreading = \"novel\"", "[[body]]"),
            ("[body]\nreading = 1", "1"),
            ("[body]\nreading = [\"novel\"]", "[\"novel\"]"),
            ("[body.reading]", "[body.reading]"),
            ("edition = \"文庫\"", "\"文庫\""),
            ("[edition]\nname = \"文庫\"", "[edition]"),
            ("edition = [{ name = \"文庫\" }, 2]", "2"),
            ("[[edition]]\nname = true", "true"),
            ("[[edition]]\nname = \"a\"\nrules = 1.5", "1.5"),
            ("[[edition]]\nname = \"a\"\ncss = 2026-12-25", "2026-12-25"),
        ] {
            assert_eq!(
                found(&reject(text)),
                [(CONFIG_TYPE, nth(text, value, 0))],
                "{text:?}"
            );
        }
    }

    #[test]
    fn missing_name_is_reported_at_the_header() {
        let text = "[[edition]]\nname = \"a\"\n[[edition]]\nrules = \"b\"\n";
        assert_eq!(
            found(&reject(text)),
            [(CONFIG_VALUE, nth(text, "[[edition]]", 1))]
        );
        let text = "edition = [{ rules = \"b\" }]";
        assert_eq!(
            found(&reject(text)),
            [(CONFIG_VALUE, nth(text, "{ rules = \"b\" }", 0))]
        );
    }

    #[test]
    fn empty_names_are_not_duplicates() {
        let text = "[[edition]]\nname = \"\"\n[[edition]]\nname = \"\"\n";
        let reports = reject(text);
        assert_eq!(
            found(&reports),
            [
                (CONFIG_VALUE, nth(text, "\"\"", 0)),
                (CONFIG_VALUE, nth(text, "\"\"", 1)),
            ]
        );
        assert!(reports.iter().all(|report| report.related.is_empty()));
    }

    #[test]
    fn duplicate_names_point_to_the_first() {
        let text = "\
[[edition]]
name = \"文庫\"
[[edition]]
name = '文庫'
[[edition]]
name = \"\"\"文庫\"\"\"
";
        let reports = reject(text);
        assert_eq!(
            found(&reports),
            [
                (CONFIG_VALUE, nth(text, "'文庫'", 0)),
                (CONFIG_VALUE, nth(text, "\"\"\"文庫\"\"\"", 0)),
            ]
        );
        let first = LineIndex::new(text).range(nth(text, "\"文庫\"", 0).unwrap());
        for report in &reports {
            assert!(report.message.contains("文庫"));
            assert_eq!(report.related.len(), 1);
            assert_eq!(report.related[0].path, report.path);
            assert_eq!(report.related[0].range, Some(first));
        }
    }

    #[test]
    fn reports_every_type_and_value_error_with_warnings() {
        let text = "\
[[edition]]
name = 1
rules = 2
css = 3
[[edition]]
rules = 4
size = \"A6\"
[body]
reading = \"poem\"
";
        assert_eq!(
            found(&reject(text)),
            [
                (CONFIG_TYPE, nth(text, "1", 0)),
                (CONFIG_TYPE, nth(text, "2", 0)),
                (CONFIG_TYPE, nth(text, "3", 0)),
                (CONFIG_VALUE, nth(text, "[[edition]]", 1)),
                (CONFIG_TYPE, nth(text, "4", 0)),
                (CONFIG_UNKNOWN_KEY, nth(text, "size", 0)),
                (CONFIG_VALUE, nth(text, "\"poem\"", 0)),
            ]
        );
    }

    #[test]
    fn syntax_error_is_one_report_with_the_parser_detail() {
        let text = "\u{feff}unknown = 1\r\nbody = \r\nb = \r\n";
        let reports = reject(text);
        let end_of_line = text.find("\r\nb = ").unwrap();
        assert_eq!(
            found(&reports),
            [(CONFIG_SYNTAX, Some(end_of_line..end_of_line))]
        );
        assert_eq!(reports[0].range.unwrap().start, at(end_of_line, 2, 8));
        let detail = reports[0].data["detail"].as_str().unwrap();
        assert!(!detail.is_empty());
        assert!(!reports[0].message.contains(detail));
        assert_eq!(reports[0].data.len(), 1);
    }

    #[test]
    fn syntax_error_is_the_first_in_the_file() {
        let text = "a = 1\na = 2\nb = [\n";
        assert_eq!(found(&reject(text)), [(CONFIG_SYNTAX, nth(text, "a", 1))]);
    }

    #[test]
    fn other_syntax_errors() {
        for (text, range) in [
            ("名前 = 1\n", 0..6),
            ("a = 1\rb = 2\n", 6..6),
            ("[body]\n[body]\n", 8..12),
            ("a", 1..1),
        ] {
            assert_eq!(
                found(&reject(text)),
                [(CONFIG_SYNTAX, Some(range))],
                "{text:?}"
            );
        }
    }

    #[test]
    fn non_utf8_file_has_no_range() {
        for bytes in [
            b"[body]\nreading = \"\x8f\x63\"\n".as_slice(),
            b"\xff\xfe[\0",
        ] {
            let reports = parse(bytes).err().unwrap();
            assert_eq!(found(&reports), [(CONFIG_NOT_UTF8, None)]);
            assert!(reports[0].data.is_empty());
        }
    }
}
