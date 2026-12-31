//! 青空文庫の注記の書式を読む。

use kotomaki_rules::model::{ContentItem, Instruction};

/// 注記を読んだ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Note {
    /// 本文に付ける指定。
    Apply { form: Form, styles: Vec<Style> },
    /// 本文の見出し。
    Heading { form: Form, level: u8 },
    /// 終了の注記。
    Close { block: bool, key: PairKey },
    /// 本文の終わり。
    EndOfBody,
    /// 底本との違いとママ。
    Remark { target: Option<Target> },
    /// 変換しない注記。
    Unsupported {
        target: Option<Target>,
        reason: &'static str,
    },
    /// 書式を読めない注記。
    Unknown,
}

/// 注記が対象を示す形。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Form {
    /// 前の語の引用。
    Quoted(String),
    /// 文字の範囲の開始。
    Open,
    /// 段落の範囲の開始。
    OpenBlock,
    /// 注記のある行。
    Line,
}

/// 情報だけを残す注記の対象。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// 前の語の引用。
    Quoted(String),
    /// 前のルビ。
    Ruby,
}

/// 注記の指定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// 傍点。種類の付かない傍点にはクラスがない。
    Kenten {
        class: Option<&'static str>,
        left: bool,
    },
    /// 傍線。
    Line { class: &'static str, left: bool },
    /// 縦中横。
    Tcy,
    /// 値のないクラスだけを付ける指定。
    Class(&'static str),
    /// 大きな文字の段階。
    Larger(u16),
    /// 小さな文字の段階。
    Smaller(u16),
}

/// 範囲の開始と終了を対応させる鍵。段階の値を含まない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PairKey(Style);

type Classes = &'static [(&'static str, &'static str)];

const KENTEN: Classes = &[
    ("白ゴマ傍点", "aozora-kenten-sesame-open"),
    ("丸傍点", "aozora-kenten-circle"),
    ("白丸傍点", "aozora-kenten-circle-open"),
    ("黒三角傍点", "aozora-kenten-triangle"),
    ("白三角傍点", "aozora-kenten-triangle-open"),
    ("二重丸傍点", "aozora-kenten-double-circle"),
    ("蛇の目傍点", "aozora-kenten-fisheye"),
    ("ばつ傍点", "aozora-kenten-cross"),
];

const LINES: Classes = &[
    ("傍線", "aozora-line-solid"),
    ("二重傍線", "aozora-line-double"),
    ("鎖線", "aozora-line-chain"),
    ("破線", "aozora-line-dashed"),
    ("波線", "aozora-line-wavy"),
];

const INLINE_CLASSES: Classes = &[
    ("上付き小文字", "aozora-superscript"),
    ("下付き小文字", "aozora-subscript"),
    ("行右小書き", "aozora-small-right"),
    ("行左小書き", "aozora-small-left"),
];

/// `ここから` の形でも書ける指定。
const BLOCK_CLASSES: Classes = &[
    ("太字", "aozora-bold"),
    ("斜体", "aozora-italic"),
    ("横組み", "aozora-horizontal"),
    ("横書き", "aozora-horizontal"),
    ("中央揃え", "aozora-center"),
    ("罫囲み", "aozora-box"),
];

impl Style {
    /// 定義名の種類。
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Style::Kenten { .. } => "kenten",
            Style::Line { .. } => "line",
            Style::Tcy => "tcy",
            Style::Class(_) | Style::Larger(_) | Style::Smaller(_) => "style",
        }
    }

    /// 注釈内容の指示とクラス。
    pub(crate) fn items(self) -> Vec<ContentItem> {
        let left_class = |left: bool| left.then(|| "aozora-left".to_owned());
        let (instruction, classes) = match self {
            Style::Kenten { class, left } => (
                Some(Instruction::Kenten),
                class
                    .map(str::to_owned)
                    .into_iter()
                    .chain(left_class(left))
                    .collect(),
            ),
            Style::Line { class, left } => (
                None,
                [class.to_owned()]
                    .into_iter()
                    .chain(left_class(left))
                    .collect(),
            ),
            Style::Tcy => (Some(Instruction::Tcy), Vec::new()),
            Style::Class(class) => (None, vec![class.to_owned()]),
            Style::Larger(step) => (None, vec![format!("aozora-larger-{step}")]),
            Style::Smaller(step) => (None, vec![format!("aozora-smaller-{step}")]),
        };
        let class = (!classes.is_empty()).then_some(Instruction::Class(classes));
        instruction
            .into_iter()
            .chain(class)
            .map(|instruction| ContentItem::Instruction {
                instruction,
                target: None,
            })
            .collect()
    }

    /// 終了の注記と対応させる鍵。
    pub(crate) fn key(self) -> PairKey {
        PairKey(match self {
            Style::Larger(_) => Style::Larger(0),
            Style::Smaller(_) => Style::Smaller(0),
            style => style,
        })
    }
}

/// `［＃` と `］` のあいだの文字列を読む。
pub(crate) fn parse_note(text: &str) -> Note {
    let note = if text.starts_with('「') {
        quoted_note(text)
    } else if let Some(name) = text.strip_suffix("終わり") {
        closing_note(name)
    } else {
        opening_note(text)
    };
    note.unwrap_or(Note::Unknown)
}

fn quoted_note(text: &str) -> Option<Note> {
    let (word, rest) = split_quotation(text)?;
    let style = if let Some(name) = rest.strip_prefix('は') {
        plain_style(name).or_else(|| sized_style(name))
    } else if let Some(name) = rest.strip_prefix('に') {
        side_style(name, false)
    } else {
        side_style(rest.strip_prefix("の左に")?, true)
    }?;
    Some(Note::Apply {
        form: Form::Quoted(word.to_owned()),
        styles: vec![style],
    })
}

fn opening_note(text: &str) -> Option<Note> {
    let (form, name, style) = match text.strip_prefix("ここから") {
        Some(name) => (Form::OpenBlock, name, block_style(name)),
        None => (Form::Open, text, inline_style(text)),
    };
    Some(Note::Apply {
        form,
        styles: vec![style.or_else(|| sized_style(name))?],
    })
}

fn closing_note(text: &str) -> Option<Note> {
    let block_name = text.strip_prefix("ここで");
    let style = match block_name.unwrap_or(text) {
        "大きな文字" => Some(Style::Larger(0)),
        "小さな文字" => Some(Style::Smaller(0)),
        name if block_name.is_some() => block_style(name),
        name => inline_style(name),
    }?;
    Some(Note::Close {
        block: block_name.is_some(),
        key: style.key(),
    })
}

/// 先頭の引用を、引用した文字列と後ろに分ける。
// 引用は文の切れ端のこともあり、中の `「」` が釣り合うとは限らないので、後ろの釣り合いで終わりを決める。
fn split_quotation(text: &str) -> Option<(&str, &str)> {
    let quoted = text.strip_prefix('「')?;
    let mut end = None;
    let mut depth = 0usize;
    for (at, c) in quoted.char_indices().rev() {
        match c {
            '」' => {
                if depth == 0 {
                    end = Some(at);
                }
                depth += 1;
            }
            '「' if depth == 0 => break,
            '「' => depth -= 1,
            _ => {}
        }
    }
    let end = end.filter(|&end| end > 0)?;
    Some((&quoted[..end], &quoted[end + '」'.len_utf8()..]))
}

/// 傍点と傍線。
fn side_style(name: &str, left: bool) -> Option<Style> {
    if name == "傍点" {
        return Some(Style::Kenten { class: None, left });
    }
    let kenten = class_of(KENTEN, name).map(|class| Style::Kenten {
        class: Some(class),
        left,
    });
    kenten.or_else(|| class_of(LINES, name).map(|class| Style::Line { class, left }))
}

/// 値がなく、`は` で語に付く指定。
fn plain_style(name: &str) -> Option<Style> {
    if name == "縦中横" {
        return Some(Style::Tcy);
    }
    class_of(INLINE_CLASSES, name)
        .map(Style::Class)
        .or_else(|| block_style(name))
}

fn inline_style(name: &str) -> Option<Style> {
    match name.strip_prefix("左に") {
        Some(name) => side_style(name, true),
        None => side_style(name, false).or_else(|| plain_style(name)),
    }
}

fn block_style(name: &str) -> Option<Style> {
    class_of(BLOCK_CLASSES, name).map(Style::Class)
}

fn sized_style(name: &str) -> Option<Style> {
    let (step, rest) = leading_number(name)?;
    match rest {
        "段階大きな文字" => Some(Style::Larger(step)),
        "段階小さな文字" => Some(Style::Smaller(step)),
        _ => None,
    }
}

fn class_of(classes: Classes, name: &str) -> Option<&'static str> {
    let (_, class) = classes.iter().find(|(key, _)| *key == name)?;
    Some(class)
}

/// 先頭の1〜3桁の数字と、その後ろの文字列。
fn leading_number(text: &str) -> Option<(u16, &str)> {
    let mut number = None;
    let mut chars = text.chars();
    for _ in 0..3 {
        let Some(digit) = chars.clone().next().and_then(digit) else {
            break;
        };
        number = Some(number.unwrap_or(0) * 10 + digit);
        chars.next();
    }
    Some((number?, chars.as_str()))
}

fn digit(c: char) -> Option<u16> {
    let index = "0123456789０１２３４５６７８９"
        .chars()
        .position(|d| d == c)?;
    u16::try_from(index % 10).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KENTEN: [(&str, &[&str]); 9] = [
        ("傍点", &[]),
        ("白ゴマ傍点", &["aozora-kenten-sesame-open"]),
        ("丸傍点", &["aozora-kenten-circle"]),
        ("白丸傍点", &["aozora-kenten-circle-open"]),
        ("黒三角傍点", &["aozora-kenten-triangle"]),
        ("白三角傍点", &["aozora-kenten-triangle-open"]),
        ("二重丸傍点", &["aozora-kenten-double-circle"]),
        ("蛇の目傍点", &["aozora-kenten-fisheye"]),
        ("ばつ傍点", &["aozora-kenten-cross"]),
    ];
    const LINES: [(&str, &str); 5] = [
        ("傍線", "aozora-line-solid"),
        ("二重傍線", "aozora-line-double"),
        ("鎖線", "aozora-line-chain"),
        ("破線", "aozora-line-dashed"),
        ("波線", "aozora-line-wavy"),
    ];
    const BLOCK_CLASSES: [(&str, &str); 6] = [
        ("太字", "aozora-bold"),
        ("斜体", "aozora-italic"),
        ("横組み", "aozora-horizontal"),
        ("横書き", "aozora-horizontal"),
        ("中央揃え", "aozora-center"),
        ("罫囲み", "aozora-box"),
    ];
    const INLINE_CLASSES: [(&str, &str); 4] = [
        ("上付き小文字", "aozora-superscript"),
        ("下付き小文字", "aozora-subscript"),
        ("行右小書き", "aozora-small-right"),
        ("行左小書き", "aozora-small-left"),
    ];

    fn apply(text: &str) -> (Form, Style) {
        match parse_note(text) {
            Note::Apply { form, styles } if styles.len() == 1 => (form, styles[0]),
            note => panic!("{text}: {note:?}"),
        }
    }

    fn close(text: &str) -> (bool, PairKey) {
        match parse_note(text) {
            Note::Close { block, key } => (block, key),
            note => panic!("{text}: {note:?}"),
        }
    }

    fn quoted(text: &str) -> Form {
        Form::Quoted(text.to_owned())
    }

    fn items(instruction: Option<Instruction>, classes: &[&str]) -> Vec<ContentItem> {
        let classes: Vec<_> = classes.iter().map(|&class| class.to_owned()).collect();
        let class = (!classes.is_empty()).then_some(Instruction::Class(classes));
        instruction
            .into_iter()
            .chain(class)
            .map(|instruction| ContentItem::Instruction {
                instruction,
                target: None,
            })
            .collect()
    }

    /// 書き方ごとに、形・種類・注釈内容と、終了の注記との対応を確かめる。
    fn assert_forms(
        forms: &[(String, Form)],
        closes: &[(String, bool)],
        kind: &str,
        expected: &[ContentItem],
    ) {
        for (text, form) in forms {
            let (actual, style) = apply(text);
            assert_eq!(&actual, form, "{text}");
            assert_eq!(style.kind(), kind, "{text}");
            assert_eq!(style.items(), expected, "{text}");
            for (text, block) in closes {
                assert_eq!(close(text), (*block, style.key()), "{text}");
            }
        }
    }

    #[test]
    fn kenten_and_lines_are_read_on_both_sides() {
        let kenten = KENTEN.map(|(word, classes)| (word, "kenten", classes.to_vec()));
        let lines = LINES.map(|(word, class)| (word, "line", vec![class]));
        for (word, kind, mut classes) in kenten.into_iter().chain(lines) {
            let instruction = (kind == "kenten").then_some(Instruction::Kenten);
            assert_forms(
                &[
                    (format!("「責」に{word}"), quoted("責")),
                    (word.to_owned(), Form::Open),
                ],
                &[(format!("{word}終わり"), false)],
                kind,
                &items(instruction.clone(), &classes),
            );
            classes.push("aozora-left");
            assert_forms(
                &[
                    (format!("「責」の左に{word}"), quoted("責")),
                    (format!("左に{word}"), Form::Open),
                ],
                &[(format!("左に{word}終わり"), false)],
                kind,
                &items(instruction, &classes),
            );
        }
    }

    #[test]
    fn tate_chu_yoko_and_small_letters_have_no_block_form() {
        let tcy = ("縦中横", "tcy", items(Some(Instruction::Tcy), &[]));
        let classes = INLINE_CLASSES.map(|(word, class)| (word, "style", items(None, &[class])));
        for (word, kind, expected) in [tcy].into_iter().chain(classes) {
            assert_forms(
                &[
                    (format!("「29」は{word}"), quoted("29")),
                    (word.to_owned(), Form::Open),
                ],
                &[(format!("{word}終わり"), false)],
                kind,
                &expected,
            );
            assert_eq!(parse_note(&format!("ここから{word}")), Note::Unknown);
            assert_eq!(parse_note(&format!("ここで{word}終わり")), Note::Unknown);
        }
    }

    #[test]
    fn classes_are_read_in_all_three_forms() {
        for (word, class) in BLOCK_CLASSES {
            assert_forms(
                &[
                    (format!("「選考」は{word}"), quoted("選考")),
                    (word.to_owned(), Form::Open),
                    (format!("ここから{word}"), Form::OpenBlock),
                ],
                &[
                    (format!("{word}終わり"), false),
                    (format!("ここで{word}終わり"), true),
                ],
                "style",
                &items(None, &[class]),
            );
        }
    }

    #[test]
    fn letter_sizes_keep_the_step_in_the_class() {
        for (word, class) in [
            ("大きな文字", "aozora-larger-"),
            ("小さな文字", "aozora-smaller-"),
        ] {
            for (digits, step) in [("２", "2"), ("2", "2"), ("１0", "10"), ("１２３", "123")] {
                assert_forms(
                    &[
                        (format!("「青空」は{digits}段階{word}"), quoted("青空")),
                        (format!("{digits}段階{word}"), Form::Open),
                        (format!("ここから{digits}段階{word}"), Form::OpenBlock),
                    ],
                    &[
                        (format!("{word}終わり"), false),
                        (format!("ここで{word}終わり"), true),
                    ],
                    "style",
                    &items(None, &[&format!("{class}{step}")]),
                );
            }
        }
    }

    #[test]
    fn pair_keys_tell_kinds_apart() {
        let texts = [
            "傍点",
            "丸傍点",
            "左に傍点",
            "左に丸傍点",
            "傍線",
            "左に傍線",
            "波線",
            "縦中横",
            "太字",
            "斜体",
            "横組み",
            "中央揃え",
            "罫囲み",
            "大きな文字",
            "小さな文字",
            "上付き小文字",
            "下付き小文字",
            "行右小書き",
            "行左小書き",
        ];
        let keys = texts.map(|text| close(&format!("{text}終わり")).1);
        for (i, key) in keys.iter().enumerate() {
            assert!(!keys[..i].contains(key), "{}", texts[i]);
        }
    }

    #[test]
    fn mama_can_be_the_quoted_word() {
        let (form, style) = apply("「ママ」に傍点");
        assert_eq!(form, quoted("ママ"));
        assert_eq!(style.items(), items(Some(Instruction::Kenten), &[]));
    }

    #[test]
    fn quotation_ends_at_the_matching_bracket() {
        for word in [
            "※［＃「口＋世」、U+546D］",
            "「甲」と「乙」",
            "甲「乙」丙",
            "「吾輩",
            "甲「",
            "行く」と",
            "」",
            "第一部　最終戦争論",
            "a, 「b」に傍点",
        ] {
            assert_eq!(apply(&format!("「{word}」に傍点")).0, quoted(word));
        }
    }

    #[test]
    fn unlisted_forms_are_unknown() {
        for text in [
            "",
            "「",
            "「」",
            "」",
            "「」に傍点",
            "「甲」",
            "「甲に傍点",
            "「甲」傍点",
            "「甲」は傍点",
            "「甲」に太字",
            "「甲」の傍点",
            "「甲」の左に太字",
            "「甲」に傍点、「乙」に傍点",
            "「甲」は底本では「乙」",
            "に傍点",
            "の左に傍点",
            "左に太字",
            "星傍点",
            "終わり",
            "傍点終わり終わり",
            "ここから",
            "ここから傍点",
            "ここから左に傍線",
            "ここで終わり",
            "ここで傍点終わり",
            "ここで太字",
            "ここから太字終わり",
            "大きな文字",
            "段階大きな文字",
            "１２３４段階大きな文字",
            "一段階大きな文字",
            "２段階大きな文字終わり",
        ] {
            assert_eq!(parse_note(text), Note::Unknown, "{text}");
        }
    }
}
