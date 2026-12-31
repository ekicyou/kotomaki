//! 本文の行から、段落と指定と報告を作る。

use std::collections::BTreeMap;
use std::ops::Range;

use kotomaki_core::report::{ProjectPath, Report};
use kotomaki_rules::model::{AttributeName, ContentItem};
use serde::Serialize;

use super::codes::{
    Kind, NO_TARGET, Outcome, UNCLOSED_MARK, UNKNOWN_GAIJI, UNKNOWN_NOTE, UNSUPPORTED_NOTE,
};
use super::decode::Source;
use super::notes::{Note, Target};
use super::parts::is_blank;
use super::scan::{Cell, Event, EventKind, scan};

/// 注記を扱い方ごとに数えた数。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct Counts {
    pub(crate) converted: usize,
    pub(crate) kept_as_info: usize,
    pub(crate) reported_only: usize,
}

/// 本文を変換した結果。
#[derive(Debug, Default)]
pub(super) struct Work {
    pub(super) paragraphs: Vec<Paragraph>,
    /// 元のファイルで注記が現れる順に並ぶ。
    pub(super) marks: Vec<Mark>,
    pub(super) reports: Vec<Report>,
    pub(super) counts: Counts,
}

/// 本文の段落か見出し。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Paragraph {
    /// 見出しのレベル。段落は 0。
    pub(super) level: u8,
    pub(super) text: String,
    /// 直前の段落とのあいだにある空行の数。最初の段落では 0。
    pub(super) blanks_before: usize,
}

/// 本文に付ける指定か情報。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Mark {
    /// 元のファイルでの注記の始まりの、文字の番号。囲む形では開始の注記。
    pub(super) source: usize,
    /// 対象の段落の番号。
    pub(super) paragraph: usize,
    /// 対象の、段落の中の文字の番号の範囲。
    pub(super) chars: Range<usize>,
    /// 段落の全体に付けるか。
    pub(super) whole: bool,
    /// 定義名の種類。
    pub(super) kind: &'static str,
    pub(super) items: Vec<ContentItem>,
}

/// 本文を、段落と指定と報告に変える。`body` は行の番号の範囲。
pub(super) fn convert(source: &Source, body: Range<usize>, path: &ProjectPath) -> Work {
    let mut converter = Converter::new(source, path);
    for line in &source.lines()[body] {
        converter.line(line.clone());
    }
    converter.finish()
}

/// 情報として残すルビか注記。
struct Info {
    /// 元のファイルでの、文字の番号の範囲。
    source: Range<usize>,
    /// 付ける段落の番号。まだない段落のときは、次の段落を指す。
    paragraph: usize,
    /// 付ける文字の、段落の中の番号の範囲。
    chars: Range<usize>,
    /// 定義名の種類。情報の名前は `aozora_` を付けたものになる。
    kind: &'static str,
    /// 警告の種別と理由。
    warning: Option<(Kind, &'static str)>,
}

/// 読んでいる行。
struct Row<'a> {
    /// 行の頭の、元のファイルでの文字の番号。
    start: usize,
    /// 行の段落の番号。注記だけの行では、次の段落の番号。
    paragraph: usize,
    /// 段落の文字。注記だけの行では空。
    cells: &'a [Cell],
}

impl Row<'_> {
    /// 注記が引用した文字列の、注記より前で最も近い一致。
    fn quoted(&self, event: &Event, quotation: &str) -> Option<Range<usize>> {
        let quotation: Vec<char> = quotation.chars().collect();
        let quotation = scan(&quotation, event.in_accent).cells;
        if quotation.is_empty() {
            return None;
        }
        let start = self.cells[..event.at.min(self.cells.len())]
            .windows(quotation.len())
            .rposition(|cells| {
                let chars = cells.iter().map(|cell| cell.c);
                chars.eq(quotation.iter().map(|cell| cell.c))
            })?;
        Some(start..start + quotation.len())
    }

    /// 注記のすぐ前の文字。段落の頭ではすぐ後ろの文字、注記だけの行では次の段落の最初の文字。
    fn neighbor(&self, event: &Event) -> Range<usize> {
        let start = event.at.min(self.cells.len()).saturating_sub(1);
        start..start + 1
    }
}

/// 行をまたいで持つ状態。
struct Converter<'a> {
    source: &'a Source,
    path: &'a ProjectPath,
    work: Work,
    /// 直前の段落の後ろにたまった空行の数。
    blanks: usize,
    infos: Vec<Info>,
}

impl<'a> Converter<'a> {
    fn new(source: &'a Source, path: &'a ProjectPath) -> Self {
        Self {
            source,
            path,
            work: Work::default(),
            blanks: 0,
            infos: Vec::new(),
        }
    }

    /// 1行を読む。`range` は、元のファイルでの文字の番号の範囲。
    fn line(&mut self, range: Range<usize>) {
        let line = scan(&self.source.chars[range.clone()], false);
        let text: String = line.cells.iter().map(|cell| cell.c).collect();
        let mut row = Row {
            start: range.start,
            paragraph: self.work.paragraphs.len(),
            cells: &[],
        };
        if !is_blank(&text) {
            row.cells = &line.cells;
            let blanks = std::mem::take(&mut self.blanks);
            let is_first = self.work.paragraphs.is_empty();
            self.work.paragraphs.push(Paragraph {
                level: 0,
                text,
                blanks_before: if is_first { 0 } else { blanks },
            });
        } else if line.events.is_empty() {
            self.blanks += 1;
        }
        for event in &line.events {
            self.event(&row, event);
        }
    }

    /// ルビと注記の出現を1つ処理し、変換した、情報、報告だけ、のどれか1つにする。
    fn event(&mut self, row: &Row, event: &Event) {
        let source = row.start + event.source.start..row.start + event.source.end;
        let mut chars = row.neighbor(event);
        let mut kind = "note";
        let mut warning = None;
        match &event.kind {
            EventKind::Bar | EventKind::AccentGroup { .. } => return,
            EventKind::Gaiji { known: true } => {
                self.work.counts.converted += 1;
                return;
            }
            EventKind::Unclosed => {
                self.report(
                    source,
                    (UNCLOSED_MARK, "閉じる記号がありません"),
                    Outcome::Text,
                );
                self.work.counts.reported_only += 1;
                return;
            }
            EventKind::Gaiji { known: false } => {
                if !event.in_reading {
                    chars = event.at..event.at + 1;
                }
                warning = Some((UNKNOWN_GAIJI, "文字が決まりません"));
            }
            EventKind::Note(note) => {
                let target = match note {
                    Note::Remark { target } => {
                        kind = "remark";
                        target.as_ref()
                    }
                    Note::Unsupported { target, reason } => {
                        warning = Some((UNSUPPORTED_NOTE, *reason));
                        target.as_ref()
                    }
                    Note::EndOfBody => {
                        warning = Some((
                            UNSUPPORTED_NOTE,
                            "1行に単独で書かれていないので、本文の終わりにできません",
                        ));
                        None
                    }
                    Note::Unknown => {
                        warning = Some((UNKNOWN_NOTE, "書式を読めません"));
                        None
                    }
                    Note::Apply { .. } | Note::Heading { .. } | Note::Close { .. } => None,
                };
                // 読みの中の注記が引用するのは読みなので、本文からは探さない。
                if !event.in_reading
                    && let Some(Target::Quoted(quotation)) = target
                    && let Some(found) = row.quoted(event, quotation)
                {
                    chars = found;
                }
            }
            EventKind::Ruby { .. } => {}
        }
        self.infos.push(Info {
            source,
            paragraph: row.paragraph,
            chars,
            kind,
            warning,
        });
    }

    fn report(&mut self, source: Range<usize>, warning: (Kind, &str), outcome: Outcome) {
        let (kind, reason) = warning;
        let original: String = self.source.chars[source.clone()].iter().collect();
        self.work.reports.push(kind.note_report(
            self.path.clone(),
            self.source.range(source),
            &original,
            reason,
            outcome,
        ));
    }

    fn finish(mut self) -> Work {
        self.keep_infos();
        self.work.marks.sort_by_key(|mark| mark.source);
        self.work
    }

    /// 情報を付ける文字を決め、同じ文字に付く同じ名前の情報を、元の順につないで1つにする。
    fn keep_infos(&mut self) {
        let mut infos = std::mem::take(&mut self.infos);
        infos.sort_by_key(|info| info.source.start);
        let count = self.work.paragraphs.len();
        let last = self.work.paragraphs.last();
        let last_len = last.map_or(0, |paragraph| paragraph.text.chars().count());
        let mut joined = BTreeMap::new();
        for info in infos {
            if count == 0 {
                let no_text = (NO_TARGET, "付ける文字が本文にありません");
                let warning = info.warning.unwrap_or(no_text);
                self.report(info.source, warning, Outcome::Dropped);
                self.work.counts.reported_only += 1;
                continue;
            }
            let (paragraph, chars) = if info.paragraph < count {
                (info.paragraph, info.chars)
            } else {
                (count - 1, last_len - 1..last_len)
            };
            let (_, value) = joined
                .entry((paragraph, chars.start, chars.end, info.kind))
                .or_insert_with(|| (info.source.start, String::new()));
            value.extend(&self.source.chars[info.source.clone()]);
            if let Some(warning) = info.warning {
                self.report(info.source, warning, Outcome::Note);
            }
            self.work.counts.kept_as_info += 1;
        }
        for ((paragraph, start, end, kind), (source, value)) in joined {
            let name = AttributeName::new(&format!("aozora_{kind}")).expect("空でない");
            self.work.marks.push(Mark {
                source,
                paragraph,
                chars: start..end,
                whole: false,
                kind,
                items: vec![ContentItem::Info {
                    name,
                    value,
                    target: None,
                }],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use kotomaki_core::report::Severity;

    use super::*;
    use crate::import::decode::decode;

    fn convert_text(text: &str) -> Work {
        let source = decode(text.as_bytes()).unwrap();
        convert(&source, 0..source.lines().len(), &ProjectPath::new("a.txt"))
    }

    #[track_caller]
    fn check_paragraphs(text: &str, expected: &[(usize, &str)]) {
        let work = convert_text(text);
        let paragraphs: Vec<(usize, &str)> = work
            .paragraphs
            .iter()
            .map(|paragraph| (paragraph.blanks_before, paragraph.text.as_str()))
            .collect();
        assert_eq!(paragraphs, expected, "{text}");
        assert!(work.paragraphs.iter().all(|paragraph| paragraph.level == 0));
    }

    /// `expected` は、変換した数、情報として残した数、報告だけの数。
    #[track_caller]
    fn check_counts(text: &str, expected: [usize; 3]) {
        let counts = convert_text(text).counts;
        assert_eq!(
            [counts.converted, counts.kept_as_info, counts.reported_only],
            expected,
            "{text}"
        );
    }

    #[test]
    fn one_line_is_one_paragraph_with_its_leading_spaces() {
        check_paragraphs(
            "　一行目。\n「二行目」\n 　三行目　\n",
            &[(0, "　一行目。"), (0, "「二行目」"), (0, " 　三行目　")],
        );
    }

    #[test]
    fn blank_lines_between_paragraphs_are_counted() {
        check_paragraphs(
            "\n　\n甲\n\n　　\n \t\n乙\n丙\n\n丁\n\n　\n",
            &[(0, "甲"), (3, "乙"), (0, "丙"), (1, "丁")],
        );
        check_paragraphs("\n　\n\n", &[]);
        check_paragraphs("", &[]);
    }

    #[test]
    fn lines_with_only_notes_are_neither_paragraphs_nor_blank_lines() {
        check_paragraphs(
            "甲\n\n［＃改ページ］\n　\n乙\n　［＃改丁］　\n丙\n《よみ》\n丁",
            &[(0, "甲"), (2, "乙"), (0, "丙"), (0, "丁")],
        );
        check_paragraphs("\n［＃改丁］\n\n甲\n\n［＃改丁］\n", &[(0, "甲")]);
    }

    #[test]
    fn body_range_limits_the_lines() {
        let source = decode("題\n\n甲\n\n乙\n底本：丙".as_bytes()).unwrap();
        let work = convert(&source, 1..5, &ProjectPath::new("a.txt"));
        let texts: Vec<&str> = work.paragraphs.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts, ["甲", "乙"]);
        assert_eq!(work.paragraphs[1].blanks_before, 1);
    }

    #[test]
    fn marks_are_removed_and_characters_are_replaced() {
        check_paragraphs(
            "　｜吾輩《わがはい》は［＃「は」に傍点］〔e'tiquette〕※［＃「口＋亞」、U+5516］※［＃「口＋世」、21-3］",
            &[(0, "　吾輩はétiquette唖〓")],
        );
    }

    #[test]
    fn every_ruby_and_note_is_counted_once() {
        for (text, expected) in [
            ("甲\n\n　\n乙", [0, 0, 0]),
            // ルビの始まりの記号とアクセント分解の括弧は、ルビでも注記でもない。
            ("｜吾輩《わがはい》は〔cafe'〕", [0, 1, 0]),
            ("《よみ》", [0, 0, 1]),
            ("甲［＃「甲」に傍点］［＃「甲」はママ］［＃謎］", [0, 3, 0]),
            ("［＃改丁］\n甲", [0, 1, 0]),
            (
                "※［＃「口＋世」、第3水準1-14-1］※［＃「口＋世」、21-3］",
                [1, 1, 0],
            ),
            // 1つの情報につないでも、注記ごとに数える。
            ("噛［＃（テ）］［＃二］", [0, 2, 0]),
            ("甲\n［＃謎］\n［＃割り注］", [0, 2, 0]),
            (
                "［＃謎］\n　［＃「甲」はママ］\n《※［＃濁点付き片仮名ヷ、1-7-82］》",
                [1, 0, 3],
            ),
            // 読みの中の外字は、ルビと別に数える。
            ("甲《※［＃濁点付き片仮名ヷ、1-7-82］》", [1, 1, 0]),
            ("甲《よみ》乙［＃傍点", [0, 1, 1]),
            (
                "［＃改丁］\n　甲《よみ》※［＃U+5516］\n\n　\n［＃ここから２字下げ］\n乙［＃「乙」に傍点］《おつ\n［＃ここで字下げ終わり］\n",
                [1, 5, 1],
            ),
        ] {
            check_counts(text, expected);
        }
    }

    #[test]
    fn unclosed_marks_stay_as_text_with_a_warning() {
        for (text, original, columns) in [
            ("前\n　甲［＃傍点《よ》", "［＃傍点《よ》", (3, 10)),
            ("前\n甲《よみ", "《よみ", (2, 5)),
        ] {
            let work = convert_text(text);
            assert_eq!(work.paragraphs[1].text, text.lines().nth(1).unwrap());
            let [report] = &work.reports[..] else {
                panic!("{:?}", work.reports);
            };
            assert_eq!(report.code, UNCLOSED_MARK.code);
            assert_eq!(report.severity, Severity::Warning);
            assert_eq!(report.path, ProjectPath::new("a.txt"));
            assert_eq!(report.data["note"], original);
            assert!(
                report.message.ends_with("本文に文字として残しました"),
                "{}",
                report.message
            );
            let range = report.range.unwrap();
            assert_eq!((range.start.line, range.end.line), (2, 2));
            assert_eq!((range.start.column, range.end.column), columns);
            check_counts(text, [0, 0, 1]);
        }
    }

    /// `expected` は、段落の番号、文字の範囲、情報の名前、値。
    #[track_caller]
    fn check_infos(text: &str, expected: &[(usize, Range<usize>, &str, &str)]) -> Work {
        let work = convert_text(text);
        let infos: Vec<_> = work
            .marks
            .iter()
            .map(|mark| {
                let [
                    ContentItem::Info {
                        name,
                        value,
                        target,
                    },
                ] = &mark.items[..]
                else {
                    panic!("{text}: {mark:?}");
                };
                assert_eq!(*target, None);
                assert!(!mark.whole);
                assert_eq!(name.as_str(), format!("aozora_{}", mark.kind));
                (
                    mark.paragraph,
                    mark.chars.clone(),
                    name.as_str(),
                    value.as_str(),
                )
            })
            .collect();
        assert_eq!(infos, expected, "{text}");
        work
    }

    /// `expected` は、種別、元の書き方、理由、行、列の範囲。
    #[track_caller]
    fn check_reports(work: &Work, expected: &[(Kind, &str, &str, usize, Range<usize>)]) {
        let reports: Vec<_> = work
            .reports
            .iter()
            .map(|report| {
                let range = report.range.unwrap();
                assert_eq!(report.severity, Severity::Warning);
                assert_eq!(range.start.line, range.end.line);
                (
                    report.code,
                    report.data["note"].as_str().unwrap(),
                    report.message.split('。').nth(1).unwrap(),
                    range.start.line,
                    range.start.column..range.end.column,
                )
            })
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(kind, note, reason, line, columns)| {
                (kind.code, *note, *reason, *line, columns.clone())
            })
            .collect();
        assert_eq!(reports, expected);
    }

    #[test]
    fn quoted_notes_are_attached_to_the_nearest_match_before_them() {
        for (text, chars, note) in [
            (
                "甲乙甲乙［＃「甲乙」はママ］甲乙",
                2..4,
                "［＃「甲乙」はママ］",
            ),
            // 重なる一致でも、注記に最も近いものにする。
            ("甲甲甲［＃「甲甲」はママ］", 1..3, "［＃「甲甲」はママ］"),
            (
                "乙《おつ》［＃「丙」に傍点］丙［＃「乙《おつ》丙」は底本では「丙」］",
                0..2,
                "［＃「乙《おつ》丙」は底本では「丙」］",
            ),
            (
                "唖乙※［＃「口＋亞」、U+5516］乙［＃「※［＃「口＋亞」、U+5516］乙」はママ］",
                2..4,
                "［＃「※［＃「口＋亞」、U+5516］乙」はママ］",
            ),
            (
                "ふら／＼と［＃「ふら／＼」はママ］",
                0..4,
                "［＃「ふら／＼」はママ］",
            ),
            (
                "〔cafe'［＃「cafe'」は底本では「cafe」］〕",
                0..4,
                "［＃「cafe'」は底本では「cafe」］",
            ),
        ] {
            let work = convert_text(text);
            let remarks: Vec<_> = work
                .marks
                .iter()
                .filter(|mark| mark.kind == "remark")
                .collect();
            let [remark] = remarks[..] else {
                panic!("{text}: {remarks:?}");
            };
            assert_eq!(remark.chars, chars, "{text}");
            let ContentItem::Info { value, .. } = &remark.items[0] else {
                panic!("{text}: {remark:?}");
            };
            assert_eq!(value, note);
            check_reports(&work, &[]);
        }
    }

    #[test]
    fn unsupported_notes_are_kept_as_info_with_one_warning() {
        let work = check_infos(
            "　甲乙［＃「甲乙」は同行中見出し］丙［＃「丁」は窓小見出し］\n戊［＃謎］",
            &[
                (0, 1..3, "aozora_note", "［＃「甲乙」は同行中見出し］"),
                (0, 3..4, "aozora_note", "［＃「丁」は窓小見出し］"),
                (1, 0..1, "aozora_note", "［＃謎］"),
            ],
        );
        let heading = "1行の一部だけを見出しにする書き方がありません";
        check_reports(
            &work,
            &[
                (
                    UNSUPPORTED_NOTE,
                    "［＃「甲乙」は同行中見出し］",
                    heading,
                    1,
                    4..18,
                ),
                (
                    UNSUPPORTED_NOTE,
                    "［＃「丁」は窓小見出し］",
                    heading,
                    1,
                    19..31,
                ),
                (UNKNOWN_NOTE, "［＃謎］", "書式を読めません", 2, 2..6),
            ],
        );
        for report in &work.reports {
            assert!(
                report
                    .message
                    .ends_with("元の書き方は、情報 aozora_note として残しました"),
                "{}",
                report.message
            );
        }
    }

    #[test]
    fn end_of_body_beside_text_is_an_unsupported_note() {
        let note = "［＃本文終わり］";
        let work = check_infos(&format!("甲{note}乙"), &[(0, 0..1, "aozora_note", note)]);
        let reason = "1行に単独で書かれていないので、本文の終わりにできません";
        check_reports(&work, &[(UNSUPPORTED_NOTE, note, reason, 1, 2..10)]);
    }

    #[test]
    fn notes_without_a_target_are_attached_to_a_neighboring_character() {
        for (text, paragraph, chars) in [
            ("甲乙［＃謎］丙", 0, 1..2),
            ("甲乙［＃謎］", 0, 1..2),
            ("［＃謎］甲乙", 0, 0..1),
            ("甲\n\n　［＃謎］\n　\n乙丙", 1, 0..1),
            ("甲乙\n丙丁［＃「甲」に傍点］\n［＃謎］　\n\n", 1, 1..2),
        ] {
            let work = convert_text(text);
            let last = work.marks.last().unwrap();
            assert_eq!(
                (last.paragraph, last.chars.clone()),
                (paragraph, chars),
                "{text}"
            );
            assert_eq!(work.reports.len(), 1, "{text}");
        }
        // 見つからない引用。底本との違いは、見つからなくても警告しない。
        let work = check_infos(
            "甲乙［＃「丙」はママ］丙\n［＃「丙」は底本では「丁」］丙",
            &[
                (0, 1..2, "aozora_remark", "［＃「丙」はママ］"),
                (1, 0..1, "aozora_remark", "［＃「丙」は底本では「丁」］"),
            ],
        );
        check_reports(&work, &[]);
    }

    #[test]
    fn infos_on_the_same_characters_are_joined_in_the_order_of_their_notes() {
        check_infos(
            "噛［＃（テ）］［＃二］",
            &[(0, 0..1, "aozora_note", "［＃（テ）］［＃二］")],
        );
        check_infos(
            "［＃謎］\n［＃「甲」はママ］\n［＃割り注］甲［＃二］乙［＃レ］\n［＃一］",
            &[
                (0, 0..1, "aozora_note", "［＃謎］［＃割り注］［＃二］"),
                (0, 0..1, "aozora_remark", "［＃「甲」はママ］"),
                (0, 1..2, "aozora_note", "［＃レ］［＃一］"),
            ],
        );
    }

    #[test]
    fn unknown_gaiji_are_attached_to_their_substitute() {
        let gaiji = "※［＃「口＋世」、21-3］";
        let work = check_infos(&format!("甲{gaiji}乙"), &[(0, 1..2, "aozora_note", gaiji)]);
        assert_eq!(work.paragraphs[0].text, "甲〓乙");
        check_reports(
            &work,
            &[(UNKNOWN_GAIJI, gaiji, "文字が決まりません", 1, 2..16)],
        );
    }

    #[test]
    fn notes_in_a_reading_are_attached_to_the_text_with_the_ruby() {
        let gaiji = "※［＃「口＋世」、21-3］";
        let remark = "［＃「み」はママ］";
        let work = convert_text(&format!("み甲《よ{gaiji}み{remark}》乙"));
        for (kind, note) in [("note", gaiji), ("remark", remark)] {
            let mark = work.marks.iter().find(|mark| mark.kind == kind).unwrap();
            assert_eq!(mark.chars, 1..2, "{note}");
            assert!(
                matches!(&mark.items[..], [ContentItem::Info { value, .. }] if value.contains(note)),
                "{mark:?}"
            );
        }
        assert_eq!(work.reports.len(), 1);
    }

    #[test]
    fn text_between_unsupported_notes_stays() {
        let work = convert_text("甲［＃割り注］乙［＃改行］丙［＃割り注終わり］丁");
        assert_eq!(work.paragraphs[0].text, "甲乙丙丁");
        assert_eq!(work.reports.len(), 3);
        assert!(
            work.reports
                .iter()
                .all(|report| report.code == UNSUPPORTED_NOTE.code)
        );
    }

    #[test]
    fn notes_are_only_reported_without_any_text() {
        let work = check_infos("［＃謎］\n　［＃「甲」はママ］\n", &[]);
        assert!(work.paragraphs.is_empty());
        check_reports(
            &work,
            &[
                (UNKNOWN_NOTE, "［＃謎］", "書式を読めません", 1, 1..5),
                (
                    NO_TARGET,
                    "［＃「甲」はママ］",
                    "付ける文字が本文にありません",
                    2,
                    2..11,
                ),
            ],
        );
        for report in &work.reports {
            assert!(
                report.message.ends_with("元の書き方は、残せませんでした"),
                "{}",
                report.message
            );
        }
    }

    #[test]
    fn marks_are_returned_in_the_order_of_their_notes() {
        let source = decode("甲".as_bytes()).unwrap();
        let path = ProjectPath::new("a.txt");
        let mut converter = Converter::new(&source, &path);
        // 囲む形の指定は、閉じた順に作られる。
        let mark = |source, paragraph, kind| Mark {
            source,
            paragraph,
            chars: 0..1,
            whole: false,
            kind,
            items: Vec::new(),
        };
        converter.work.marks = vec![
            mark(5, 0, "kenten"),
            mark(0, 0, "style"),
            mark(0, 1, "style"),
        ];
        let order: Vec<(usize, usize)> = converter
            .finish()
            .marks
            .iter()
            .map(|mark| (mark.source, mark.paragraph))
            .collect();
        assert_eq!(order, [(0, 0), (0, 1), (5, 0)]);
    }
}
