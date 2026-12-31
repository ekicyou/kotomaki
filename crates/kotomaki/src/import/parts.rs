//! 元のファイルを、冒頭の記載・記号の説明・本文・末尾の情報に分ける。

use std::ops::Range;

use kotomaki_core::report::{ProjectPath, Report};

use super::codes::{MISSING_AUTHOR, MISSING_COLOPHON, MISSING_TITLE, UNKNOWN_HEADER};
use super::decode::Source;

/// 記号の説明がないファイルで、冒頭の記載とみなす行の数の上限。
const MAX_HEADER_LINES: usize = 6;

/// 元のファイルを分けた結果。
#[derive(Debug)]
pub(super) struct Parts {
    pub(super) front: FrontMatter,
    /// 本文の行の番号の範囲。
    pub(super) body: Range<usize>,
    pub(super) reports: Vec<Report>,
}

/// 冒頭の記載と末尾の情報。書き出す順の、項目の名前と値。値のない項目は入れない。
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct FrontMatter {
    pub(super) entries: Vec<(&'static str, Vec<String>)>,
}

/// 元のファイルを、冒頭の記載・本文・末尾の情報に分ける。
pub(super) fn split(source: &Source, path: &ProjectPath) -> Parts {
    let lines: Vec<String> = source
        .lines()
        .iter()
        .map(|line| source.chars[line.clone()].iter().collect())
        .collect();
    let legend = find_legend(&lines);
    let after_legend = legend.as_ref().map_or(0, |legend| legend.end);
    let (body_end, colophon_start) = find_end(&lines, after_legend);
    let (header_end, body_start) = match legend {
        Some(legend) => (legend.start, legend.end),
        None => {
            let end = header_end_without_legend(&lines, body_end);
            (end, end)
        }
    };

    let mut reports = Vec::new();
    let mut front = read_header(&lines[..header_end], |line, message| {
        let range = source.range(source.lines()[line].clone());
        reports.push(UNKNOWN_HEADER.report(path.clone(), Some(range), message));
    });
    let colophon = lines[colophon_start..].join("\n");
    if !colophon.lines().all(is_blank) {
        front.entries.push(("aozora_colophon", vec![colophon]));
    }
    for (name, kind, label) in [
        ("title", MISSING_TITLE, "表題"),
        ("author", MISSING_AUTHOR, "著者"),
        ("aozora_colophon", MISSING_COLOPHON, "末尾の底本などの情報"),
    ] {
        if !front.entries.iter().any(|(entry, _)| *entry == name) {
            reports.push(kind.report(path.clone(), None, format!("{label}が見つかりません")));
        }
    }
    Parts {
        front,
        body: body_start..body_end,
        reports,
    }
}

/// 記号の説明の、2つの線を含む行の範囲。
fn find_legend(lines: &[String]) -> Option<Range<usize>> {
    let rules: Vec<usize> = (0..lines.len())
        .filter(|&n| lines[n].len() >= 10 && lines[n].bytes().all(|byte| byte == b'-'))
        .collect();
    rules
        .windows(2)
        .map(|pair| pair[0]..pair[1] + 1)
        .find(|legend| {
            lines[legend.clone()]
                .iter()
                .any(|line| line.contains("テキスト中に現れる記号について"))
        })
}

/// `from` 行目から後ろで、本文が終わる行と、末尾の情報が始まる行。
fn find_end(lines: &[String], from: usize) -> (usize, usize) {
    let find = |matches: fn(&str) -> bool| (from..lines.len()).find(|&n| matches(&lines[n]));
    if let Some(end) = find(is_end_of_body) {
        return (end, end + 1);
    }
    let end = find(|line| line.starts_with("底本：")).unwrap_or(lines.len());
    (end, end)
}

/// 本文を終わらせる注記の行か。
pub(super) fn is_end_of_body(line: &str) -> bool {
    line.trim() == "［＃本文終わり］"
}

/// 記号の説明がないファイルの、冒頭の記載の後ろの行。冒頭の記載がなければ 0。
fn header_end_without_legend(lines: &[String], body_end: usize) -> usize {
    // 改行で終わるファイルの最後にある空の行は、空行ではない。
    let is_file_end = |n: usize| n + 1 == lines.len() && lines[n].is_empty();
    (0..body_end)
        .find(|&n| is_blank(&lines[n]) && !is_file_end(n))
        .filter(|&end| end <= MAX_HEADER_LINES)
        .unwrap_or(0)
}

/// 冒頭の行を項目に分ける。項目が決まらない行は、行の番号と説明を `undecided` に渡す。
fn read_header(lines: &[String], mut undecided: impl FnMut(usize, String)) -> FrontMatter {
    let numbered: Vec<(usize, &str)> = (0..)
        .zip(lines.iter().map(String::as_str))
        .filter(|(_, line)| !is_blank(line))
        .collect();
    let (title, rest) = numbered.split_at(numbered.len().min(1));
    let contributors = rest
        .iter()
        .rposition(|(_, line)| !is_translator(line) && !is_editor(line))
        .map_or(0, |last| last + 1);
    let (rest, contributors) = rest.split_at(contributors);
    let (rest, author) = rest.split_at(rest.len().saturating_sub(1));
    let original = rest.first().is_some_and(|(_, line)| !has_japanese(line));
    let (original_title, rest) = rest.split_at(usize::from(original));
    let (subtitle, header) = rest.split_at(usize::from(rest.len() == 1));
    for (number, line) in header {
        undecided(
            *number,
            format!(
                "冒頭の記載「{line}」は、どの項目か決められません。\
                 aozora_header として残しました"
            ),
        );
    }

    let (translators, editors): (Vec<_>, Vec<_>) = contributors
        .iter()
        .copied()
        .partition(|(_, line)| is_translator(line));
    let entries = [
        ("title", title),
        ("original_title", original_title),
        ("subtitle", subtitle),
        ("author", author),
        ("editor", &editors),
        ("translator", &translators),
        ("aozora_header", header),
    ]
    .into_iter()
    .filter(|(_, lines)| !lines.is_empty())
    .map(|(name, lines)| (name, lines.iter().map(|(_, line)| (*line).into()).collect()))
    .collect();
    FrontMatter { entries }
}

pub(super) fn is_blank(line: &str) -> bool {
    line.chars().all(|c| matches!(c, ' ' | '\t' | '\u{3000}'))
}

fn is_translator(line: &str) -> bool {
    line.trim_end().ends_with('訳')
}

fn is_editor(line: &str) -> bool {
    let line = line.trim_end();
    line.ends_with('編') || line.ends_with("校訂")
}

/// ひらがな・カタカナ・漢字を含むかどうか。`・` は、欧文の名前の区切りにも使うので数えない。
fn has_japanese(line: &str) -> bool {
    line.chars().any(|c| {
        matches!(c,
            '々'..='〇'
            | '\u{3041}'..='\u{309F}'
            | '\u{30A1}'..='\u{30FA}'
            | '\u{30FC}'..='\u{30FF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF66}'..='\u{FF9F}'
            | '\u{20000}'..='\u{323AF}'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::super::decode::decode;
    use super::*;

    const LEGEND: &str = "\
-------------------------------------------------------
【テキスト中に現れる記号について】

《》：ルビ
（例）下人《げにん》
-------------------------------------------------------
";
    const COLOPHON: &str = "底本：「全集1」文庫\n　　　1986（昭和61）年\n\n入力：某\n";

    struct Outcome {
        entries: Vec<(&'static str, Vec<String>)>,
        body: String,
        reports: Vec<Report>,
    }

    impl Outcome {
        fn codes(&self) -> Vec<&'static str> {
            let codes = self.reports.iter().map(|report| report.code.as_str());
            codes.collect()
        }
    }

    fn split_text(text: &str) -> Outcome {
        let source = decode(text.as_bytes()).unwrap();
        let parts = split(&source, &ProjectPath::new("a.txt"));
        let body: Vec<String> = source.lines()[parts.body]
            .iter()
            .map(|line| source.chars[line.clone()].iter().collect())
            .collect();
        Outcome {
            entries: parts.front.entries,
            body: body.join("\n"),
            reports: parts.reports,
        }
    }

    fn entries(expected: &[(&'static str, &[&str])]) -> Vec<(&'static str, Vec<String>)> {
        expected
            .iter()
            .map(|(name, values)| (*name, values.iter().map(|v| (*v).to_owned()).collect()))
            .collect()
    }

    /// 冒頭の記載だけを変えたファイルの、末尾の情報を除いた項目と報告の種別。
    #[track_caller]
    fn check_header(header: &str, expected: &[(&'static str, &[&str])], codes: &[&str]) {
        for legend in [LEGEND, ""] {
            let outcome = split_text(&format!("{header}\n{legend}\n本文\n{COLOPHON}"));
            let mut expected = entries(expected);
            expected.push(("aozora_colophon", vec![COLOPHON.to_owned()]));
            assert_eq!(outcome.entries, expected, "{header}");
            assert_eq!(outcome.body.trim(), "本文", "{header}");
            assert_eq!(outcome.codes(), codes, "{header}");
        }
    }

    #[test]
    fn legend_is_in_neither_header_nor_body() {
        let text = format!("題\n著者\n\n{LEGEND}\n　本文\n\n\n{COLOPHON}");
        let outcome = split_text(&text);
        assert_eq!(outcome.body, "\n　本文\n\n");
        assert_eq!(
            outcome.entries,
            entries(&[
                ("title", &["題"]),
                ("author", &["著者"]),
                ("aozora_colophon", &[COLOPHON]),
            ])
        );
        assert_eq!(outcome.codes(), [""; 0]);
    }

    #[test]
    fn rules_without_the_explanation_stay_in_the_body() {
        for between in [
            "----------\n甲\n----------",
            "---------\nテキスト中に現れる記号について\n---------",
            "----------\nテキスト中に現れる記号について",
        ] {
            let outcome = split_text(&format!("題\n著者\n\n{between}\n乙\n{COLOPHON}"));
            assert_eq!(outcome.body, format!("\n{between}\n乙"));
        }
    }

    #[test]
    fn header_of_two_to_five_lines() {
        check_header(
            "題\n著者\n",
            &[("title", &["題"]), ("author", &["著者"])],
            &[],
        );
        check_header(
            "題\nThe Title\n著者\n",
            &[
                ("title", &["題"]),
                ("original_title", &["The Title"]),
                ("author", &["著者"]),
            ],
            &[],
        );
        check_header(
            "題\n――副題――\n著者\n",
            &[
                ("title", &["題"]),
                ("subtitle", &["――副題――"]),
                ("author", &["著者"]),
            ],
            &[],
        );
        check_header(
            "題\n著者　Washington Irving\n某訳\n",
            &[
                ("title", &["題"]),
                ("author", &["著者　Washington Irving"]),
                ("translator", &["某訳"]),
            ],
            &[],
        );
        check_header(
            "題\n〔A` LA CARTE〕\n副題\n著者\n某訳\n",
            &[
                ("title", &["題"]),
                ("original_title", &["〔A` LA CARTE〕"]),
                ("subtitle", &["副題"]),
                ("author", &["著者"]),
                ("translator", &["某訳"]),
            ],
            &[],
        );
    }

    #[test]
    fn contributors_of_one_kind_keep_the_order_of_the_file() {
        check_header(
            "題\n著者\n甲訳\n乙編\n丙編訳\n丁校訂\n",
            &[
                ("title", &["題"]),
                ("author", &["著者"]),
                ("editor", &["乙編", "丁校訂"]),
                ("translator", &["甲訳", "丙編訳"]),
            ],
            &[],
        );
    }

    #[test]
    fn translation_without_an_author() {
        check_header(
            "題\n某訳\n",
            &[("title", &["題"]), ("translator", &["某訳"])],
            &["import/missing-author"],
        );
    }

    #[test]
    fn values_are_kept_as_written() {
        check_header(
            "　題《だい》［＃「題」は大見出し］ \n　著者\n某訳　\n",
            &[
                ("title", &["　題《だい》［＃「題」は大見出し］ "]),
                ("author", &["　著者"]),
                ("translator", &["某訳　"]),
            ],
            &[],
        );
    }

    #[test]
    fn undecided_lines_are_kept_and_reported_one_by_one() {
        let header = "題\nThe Title\n甲の巻\n乙の巻\n著者\n";
        check_header(
            header,
            &[
                ("title", &["題"]),
                ("original_title", &["The Title"]),
                ("author", &["著者"]),
                ("aozora_header", &["甲の巻", "乙の巻"]),
            ],
            &["import/unknown-header"; 2],
        );
        let outcome = split_text(&format!("{header}\n本文\n{COLOPHON}"));
        let places: Vec<_> = outcome
            .reports
            .iter()
            .map(|report| report.range.unwrap())
            .map(|range| (range.start.line, range.start.column, range.end.column))
            .collect();
        assert_eq!(places, [(3, 1, 4), (4, 1, 4)]);
        assert!(outcome.reports[0].message.contains("甲の巻"));
    }

    #[test]
    fn long_header_is_a_header_only_with_a_legend() {
        let six = "題\n一\n二\n三\n四\n著者\n";
        let undecided = &["一", "二", "三", "四"];
        check_header(
            six,
            &[
                ("title", &["題"]),
                ("author", &["著者"]),
                ("aozora_header", undecided),
            ],
            &["import/unknown-header"; 4],
        );

        let seven = "題\n一\n二\n三\n四\n五\n著者";
        let with_legend = split_text(&format!("{seven}\n\n{LEGEND}本文\n{COLOPHON}"));
        assert_eq!(with_legend.body, "本文");
        assert_eq!(with_legend.codes(), ["import/unknown-header"; 5]);

        let without = split_text(&format!("{seven}\n\n本文\n{COLOPHON}"));
        assert_eq!(without.body, format!("{seven}\n\n本文"));
        assert_eq!(
            without.entries,
            entries(&[("aozora_colophon", &[COLOPHON])])
        );
        assert_eq!(
            without.codes(),
            ["import/missing-title", "import/missing-author"]
        );
        assert!(without.reports.iter().all(|report| report.range.is_none()));
    }

    #[test]
    fn lines_of_only_spaces_are_blank() {
        for blank in [" ", "\t", "　", "　 \t"] {
            let outcome = split_text(&format!("題\n著者\n{blank}\n本文\n{COLOPHON}"));
            assert_eq!(outcome.entries[1], ("author", vec!["著者".to_owned()]));
            assert_eq!(outcome.body, format!("{blank}\n本文"));

            let outcome = split_text(&format!("題\n{blank}\n著者\n{blank}\n{LEGEND}本文"));
            assert_eq!(outcome.entries.len(), 2);
            assert_eq!(outcome.body, "本文");
        }
    }

    #[test]
    fn without_a_blank_line_everything_is_the_body() {
        for (text, body) in [
            ("甲\n乙", "甲\n乙"),
            ("甲\n乙\n", "甲\n乙\n"),
            ("", ""),
            ("甲\n底本：乙\n\n丙", "甲"),
        ] {
            let outcome = split_text(text);
            assert_eq!(outcome.body, body, "{text:?}");
            assert!(!outcome.entries.iter().any(|(name, _)| *name == "title"));
        }
    }

    #[test]
    fn header_ends_at_a_blank_line_even_if_the_body_is_empty() {
        for rest in ["\n", "　", COLOPHON, "［＃本文終わり］\n"] {
            let outcome = split_text(&format!("題\n著者\n\n{rest}"));
            assert_eq!(outcome.entries[0], ("title", vec!["題".to_owned()]));
            assert_eq!(outcome.body.trim(), "", "{rest:?}");
        }
        assert_eq!(split_text("題\n　").entries[0].0, "title");
    }

    #[test]
    fn body_ends_before_the_end_note() {
        let end = format!("\n\n{COLOPHON}");
        for legend in [LEGEND, ""] {
            let outcome = split_text(&format!(
                "題\n著者\n\n{legend}甲\n底本：と書く本文\n［＃本文終わり］\n{end}"
            ));
            assert_eq!(outcome.body.trim_start(), "甲\n底本：と書く本文");
            assert_eq!(
                outcome.entries.last(),
                Some(&("aozora_colophon", vec![end.clone()]))
            );
            assert_eq!(outcome.codes(), [""; 0]);
        }
    }

    #[test]
    fn missing_colophon_is_reported() {
        for tail in ["", "\n", "\n［＃本文終わり］", "\n［＃本文終わり］\n　\n"] {
            let outcome = split_text(&format!("題\n著者\n\n本文{tail}"));
            assert_eq!(outcome.body.trim(), "本文", "{tail:?}");
            assert_eq!(outcome.entries.len(), 2, "{tail:?}");
            assert_eq!(outcome.codes(), ["import/missing-colophon"], "{tail:?}");
            assert_eq!(outcome.reports[0].range, None);
            assert_eq!(outcome.reports[0].path, ProjectPath::new("a.txt"));
        }
    }

    #[test]
    fn empty_header_misses_title_and_author() {
        let outcome = split_text(&format!("{LEGEND}本文\n{COLOPHON}"));
        assert_eq!(outcome.body, "本文");
        assert_eq!(
            outcome.codes(),
            ["import/missing-title", "import/missing-author"]
        );
    }
}
