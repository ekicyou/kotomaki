//! 本文の行から、段落と指定と報告を作る。

use std::ops::Range;

use kotomaki_core::report::{ProjectPath, Report};
use kotomaki_rules::model::ContentItem;
use serde::Serialize;

use super::codes::{Outcome, UNCLOSED_MARK};
use super::decode::Source;
use super::parts::is_blank;
use super::scan::{Event, EventKind, scan};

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

/// 行をまたいで持つ状態。
struct Converter<'a> {
    source: &'a Source,
    path: &'a ProjectPath,
    work: Work,
    /// 直前の段落の後ろにたまった空行の数。
    blanks: usize,
}

impl<'a> Converter<'a> {
    fn new(source: &'a Source, path: &'a ProjectPath) -> Self {
        Self {
            source,
            path,
            work: Work::default(),
            blanks: 0,
        }
    }

    /// 1行を読む。`range` は、元のファイルでの文字の番号の範囲。
    fn line(&mut self, range: Range<usize>) {
        let line = scan(&self.source.chars[range.clone()], false);
        let text: String = line.cells.iter().map(|cell| cell.c).collect();
        if !is_blank(&text) {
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
            self.event(range.start, event);
        }
    }

    /// ルビと注記の出現を1つ処理し、扱い方のどれか1つに数える。`line_start` は行の頭の文字の番号。
    fn event(&mut self, line_start: usize, event: &Event) {
        let source = line_start + event.source.start..line_start + event.source.end;
        let counts = &mut self.work.counts;
        let count = match &event.kind {
            EventKind::Bar | EventKind::AccentGroup { .. } => return,
            EventKind::Gaiji { known: true } => &mut counts.converted,
            EventKind::Gaiji { known: false } | EventKind::Ruby { .. } | EventKind::Note(_) => {
                &mut counts.kept_as_info
            }
            EventKind::Unclosed => {
                let original: String = self.source.chars[source.clone()].iter().collect();
                self.work.reports.push(UNCLOSED_MARK.note_report(
                    self.path.clone(),
                    self.source.range(source),
                    &original,
                    "閉じる記号がありません",
                    Outcome::Text,
                ));
                &mut counts.reported_only
            }
        };
        *count += 1;
    }

    fn finish(mut self) -> Work {
        self.work.marks.sort_by_key(|mark| mark.source);
        self.work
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
            ("《よみ》", [0, 1, 0]),
            ("甲［＃「甲」に傍点］［＃「甲」はママ］［＃謎］", [0, 3, 0]),
            ("［＃改丁］\n甲", [0, 1, 0]),
            (
                "※［＃「口＋世」、第3水準1-14-1］※［＃「口＋世」、21-3］",
                [1, 1, 0],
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
