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
    /// 字詰めの字数。
    Width(u16),
    /// 字下げの字数。`wrapped` は折り返した行の字数。
    Indent { first: u16, wrapped: Option<u16> },
    /// 地からの字上げの字数。地付きは 0。
    Bottom(u16),
    /// 改丁の類と、ページの左右中央。
    Break(&'static str),
}

/// 範囲の開始と終了を対応させる鍵。段階の値を含まない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PairKey {
    /// [`Style::key`] が返す、値を除いた指定。
    Style(Style),
    /// 見出しのレベル。
    Heading(u8),
}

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

const BREAKS: Classes = &[
    ("改丁", "aozora-break-leaf"),
    ("改ページ", "aozora-break-page"),
    ("改見開き", "aozora-break-spread"),
    ("改段", "aozora-break-column"),
    ("ページの左右中央", "aozora-page-middle"),
];

const LEFT_RUBY: &str = "文字の左に付くルビの注釈がありません";
const SIDE_NOTE: &str = "文字の横に添える注記に当たる注釈がありません";

impl Style {
    /// 定義名の種類。
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Style::Kenten { .. } => "kenten",
            Style::Line { .. } => "line",
            Style::Tcy => "tcy",
            Style::Class(_) | Style::Larger(_) | Style::Smaller(_) | Style::Width(_) => "style",
            Style::Indent { .. } => "indent",
            Style::Bottom(_) => "bottom",
            Style::Break(_) => "break",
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
            Style::Class(class) | Style::Break(class) => (None, vec![class.to_owned()]),
            Style::Larger(step) => (None, vec![format!("aozora-larger-{step}")]),
            Style::Smaller(step) => (None, vec![format!("aozora-smaller-{step}")]),
            Style::Width(count) => (None, vec![format!("aozora-width-{count}")]),
            Style::Indent { first, wrapped } => {
                let wrapped = wrapped.map(|count| format!("-{count}")).unwrap_or_default();
                (None, vec![format!("aozora-indent-{first}{wrapped}")])
            }
            Style::Bottom(count) => (None, vec![format!("aozora-bottom-{count}")]),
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
        PairKey::Style(match self {
            Style::Larger(_) => Style::Larger(0),
            Style::Smaller(_) => Style::Smaller(0),
            Style::Width(_) => Style::Width(0),
            Style::Indent { .. } => Style::Indent {
                first: 0,
                wrapped: None,
            },
            Style::Bottom(_) => Style::Bottom(0),
            style => style,
        })
    }
}

/// `［＃` と `］` のあいだの文字列を読む。
pub(crate) fn parse_note(text: &str) -> Note {
    let note = if text == "本文終わり" {
        Some(Note::EndOfBody)
    } else if text.starts_with('「') {
        quoted_note(text)
    } else if let Some(name) = text.strip_suffix("終わり") {
        closing_note(name)
    } else {
        opening_note(text)
    };
    note.or_else(|| unsupported_note(text))
        .or_else(|| remark(text))
        .unwrap_or(Note::Unknown)
}

fn quoted_note(text: &str) -> Option<Note> {
    let (word, rest) = split_quotation(text)?;
    let form = Form::Quoted(word.to_owned());
    let styles = if let Some(names) = rest.strip_prefix('は') {
        if let Some(level) = heading_level(names) {
            return Some(Note::Heading { form, level });
        }
        listed(names, |name| {
            plain_style(name).or_else(|| sized_style(name))
        })
    } else if let Some(names) = rest.strip_prefix('に') {
        listed(names, |name| side_style(name, false))
    } else {
        listed(rest.strip_prefix("の左に")?, |name| {
            side_style(name, true)
        })
    }?;
    Some(Note::Apply { form, styles })
}

fn opening_note(text: &str) -> Option<Note> {
    let block_names = text.strip_prefix("ここから");
    if let Some(level) = heading_level(block_names.unwrap_or(text)) {
        let form = match block_names {
            Some(_) => Form::OpenBlock,
            None => Form::Open,
        };
        return Some(Note::Heading { form, level });
    }
    let (form, styles) = if let Some(names) = block_names {
        (Form::OpenBlock, block_styles(names)?)
    } else if let Some(styles) = listed(text, |name| {
        inline_style(name).or_else(|| sized_style(name))
    }) {
        (Form::Open, styles)
    } else {
        (Form::Line, listed(text, line_style)?)
    };
    Some(Note::Apply { form, styles })
}

fn closing_note(text: &str) -> Option<Note> {
    let block_name = text.strip_prefix("ここで");
    let block = block_name.is_some();
    let name = block_name.unwrap_or(text);
    if let Some(level) = heading_level(name) {
        let key = PairKey::Heading(level);
        return Some(Note::Close { block, key });
    }
    let style = match name {
        "大きな文字" => Some(Style::Larger(0)),
        "小さな文字" => Some(Style::Smaller(0)),
        "字詰め" if block => Some(Style::Width(0)),
        "字下げ" if block => Some(Style::Indent {
            first: 0,
            wrapped: None,
        }),
        "地付き" | "字上げ" if block => Some(Style::Bottom(0)),
        name if block => block_style(name),
        name => inline_style(name),
    }?;
    Some(Note::Close {
        block,
        key: style.key(),
    })
}

/// 変換しないと定めた注記。
fn unsupported_note(text: &str) -> Option<Note> {
    let (target, reason) = if let Some(reason) = unsupported_mark(text) {
        (None, reason)
    } else if text.starts_with('「') {
        let (word, rest) = split_uneven_quotation(text)?;
        let reason = if let Some(names) = rest.strip_prefix('は') {
            unsupported_names(names)
        } else if rest.starts_with("の左に「") && rest.ends_with("」のルビ") {
            Some(LEFT_RUBY)
        } else {
            let side = rest.strip_prefix("の左").unwrap_or(rest);
            (side.starts_with("に「")
                && side.ends_with("」の注記")
                && !side.ends_with("「ママ」の注記"))
            .then_some(SIDE_NOTE)
        }?;
        (Some(Target::Quoted(word.to_owned())), reason)
    } else {
        let names = match (text.strip_prefix("ここから"), text.strip_suffix("終わり")) {
            (Some(names), _) => names,
            (None, Some(name)) => name.strip_prefix("ここで").unwrap_or(name),
            (None, None) => text,
        };
        (None, unsupported_names(names)?)
    };
    Some(Note::Unsupported { target, reason })
}

/// 前の語を対象にしない、変換しない注記の理由。
fn unsupported_mark(text: &str) -> Option<&'static str> {
    let is_return_mark = |c| "一二三四五六七八九十レ上中下甲乙丙丁天地人".contains(c);
    let right = text.strip_prefix("左に").unwrap_or(text);
    if text == "左にルビ付き" || text.starts_with("左に「") && text.ends_with("」のルビ付き終わり")
    {
        Some(LEFT_RUBY)
    } else if right == "注記付き"
        || right.starts_with('「') && right.ends_with("」の注記付き終わり")
    {
        Some(SIDE_NOTE)
    } else if text == "改行" {
        Some("割り注の中の改行に当たる注釈がありません")
    } else if text.contains("（fig") && text.ends_with("）入る") {
        Some("画像に当たる注釈がありません")
    } else if !text.is_empty() && text.chars().all(is_return_mark) {
        Some("漢文の返り点に当たる注釈がありません")
    } else {
        let kana = text.strip_prefix('（')?.strip_suffix('）')?;
        (!kana.is_empty() && !mentions_source_book(kana))
            .then_some("漢文の訓点送り仮名に当たる注釈がありません")
    }
}

fn unsupported_names(names: &str) -> Option<&'static str> {
    names.split('、').find_map(|name| match name {
        "割り注" => Some("割り注に当たる注釈がありません"),
        "キャプション" => Some("キャプションに当たる注釈がありません"),
        _ => {
            let size = name
                .strip_prefix("同行")
                .or_else(|| name.strip_prefix('窓'))?;
            heading_level(size).map(|_| "1行の一部だけを見出しにする書き方がありません")
        }
    })
}

/// 底本との違いとママ。
fn remark(text: &str) -> Option<Note> {
    let quotation = split_uneven_quotation(text.strip_prefix("ルビの").unwrap_or(text));
    let outside = quotation.map_or(text, |(_, rest)| rest);
    let is_remark = mentions_source_book(outside)
        || text.ends_with("はママ")
        || text.ends_with("「ママ」の注記");
    let target = if text.starts_with("ルビ") {
        Some(Target::Ruby)
    } else {
        quotation.map(|(word, _)| Target::Quoted(word.to_owned()))
    };
    is_remark.then_some(Note::Remark { target })
}

/// 引用の外に `底本` があるか。
fn mentions_source_book(text: &str) -> bool {
    let mut depth = 0usize;
    text.char_indices().any(|(at, c)| {
        match c {
            '「' => depth += 1,
            '」' => depth = depth.saturating_sub(1),
            _ => {}
        }
        depth == 0 && text[at..].starts_with("底本")
    })
}

/// 釣り合いだけでは決まらない引用を、決まった言い回しの手前で切る。
// 括弧の誤植を示す `「甲」は底本では「「乙」` や `「「」は底本では「」」` では、
// 釣り合いで決めると、引用が最後の `」` まで延びる。
fn split_uneven_quotation(text: &str) -> Option<(&str, &str)> {
    let quoted = text.strip_prefix('「')?;
    let whole = split_quotation(text).is_some_and(|(_, rest)| rest.is_empty());
    if whole || !is_balanced(text) {
        for marker in ["」は底本", "」はママ", "」に「", "」の左に「"] {
            if let Some(end) = quoted.find(marker).filter(|&end| end > 0) {
                return Some((&quoted[..end], &quoted[end + '」'.len_utf8()..]));
            }
        }
    }
    split_quotation(text)
}

fn is_balanced(text: &str) -> bool {
    let depth = text.chars().try_fold(0usize, |depth, c| match c {
        '「' => Some(depth + 1),
        '」' => depth.checked_sub(1),
        _ => Some(depth),
    });
    depth == Some(0)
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

/// `、` で並ぶ指定。1つでも読めなければ、全体を読めないものとする。
fn listed(names: &str, read: impl Fn(&str) -> Option<Style>) -> Option<Vec<Style>> {
    names.split('、').map(read).collect()
}

fn block_styles(names: &str) -> Option<Vec<Style>> {
    let mut names = names.split('、').peekable();
    let mut styles = Vec::new();
    while let Some(name) = names.next() {
        let wrapped = names
            .peek()
            .and_then(|next| next.strip_prefix("折り返して"));
        let style = if let Some(wrapped) = wrapped {
            names.next();
            Style::Indent {
                first: match name {
                    "改行天付き" => 0,
                    name => counted(name, "字下げ")?,
                },
                wrapped: Some(counted(wrapped, "字下げ")?),
            }
        } else {
            block_style(name)
                .or_else(|| sized_style(name))
                .or_else(|| indent_style(name))
                .or_else(|| counted(name, "字詰め").map(Style::Width))?
        };
        styles.push(style);
    }
    Some(styles)
}

fn line_style(name: &str) -> Option<Style> {
    indent_style(name).or_else(|| class_of(BREAKS, name).map(Style::Break))
}

/// 字下げ、地付き、字上げ。
fn indent_style(name: &str) -> Option<Style> {
    if name == "地付き" {
        return Some(Style::Bottom(0));
    }
    if let Some(name) = name.strip_prefix("地から") {
        return counted(name, "字上げ").map(Style::Bottom);
    }
    let first = counted(name, "字下げ")?;
    Some(Style::Indent {
        first,
        wrapped: None,
    })
}

fn heading_level(name: &str) -> Option<u8> {
    match name {
        "大見出し" => Some(1),
        "中見出し" => Some(2),
        "小見出し" => Some(3),
        _ => None,
    }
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

/// 数字の後ろが `unit` だけのときの、その数字。
fn counted(text: &str, unit: &str) -> Option<u16> {
    let (count, rest) = leading_number(text)?;
    (rest == unit).then_some(count)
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

    const HEADINGS: [(&str, u8); 3] = [("大見出し", 1), ("中見出し", 2), ("小見出し", 3)];

    fn styles(text: &str) -> (Form, Vec<Style>) {
        match parse_note(text) {
            Note::Apply { form, styles } => (form, styles),
            note => panic!("{text}: {note:?}"),
        }
    }

    fn remark(target: Option<Target>) -> Note {
        Note::Remark { target }
    }

    fn quoted_target(text: &str) -> Option<Target> {
        Some(Target::Quoted(text.to_owned()))
    }

    fn unsupported(text: &str) -> (Option<Target>, &'static str) {
        match parse_note(text) {
            Note::Unsupported { target, reason } => (target, reason),
            note => panic!("{text}: {note:?}"),
        }
    }

    #[test]
    fn headings_are_read_in_all_three_forms() {
        for (word, level) in HEADINGS {
            for (text, form) in [
                (format!("「一　二」は{word}"), quoted("一　二")),
                (word.to_owned(), Form::Open),
                (format!("ここから{word}"), Form::OpenBlock),
            ] {
                assert_eq!(parse_note(&text), Note::Heading { form, level }, "{text}");
            }
            let key = PairKey::Heading(level);
            assert_eq!(close(&format!("{word}終わり")), (false, key));
            assert_eq!(close(&format!("ここで{word}終わり")), (true, key));
        }
    }

    #[test]
    fn widths_and_indents_keep_the_numbers_in_the_class() {
        for (text, kind, class, end) in [
            (
                "ここから２０字詰め",
                "style",
                "aozora-width-20",
                "ここで字詰め終わり",
            ),
            (
                "ここから10字下げ",
                "indent",
                "aozora-indent-10",
                "ここで字下げ終わり",
            ),
            (
                "ここから２字下げ、折り返して３字下げ",
                "indent",
                "aozora-indent-2-3",
                "ここで字下げ終わり",
            ),
            (
                "ここから改行天付き、折り返して１字下げ",
                "indent",
                "aozora-indent-0-1",
                "ここで字下げ終わり",
            ),
            (
                "ここから地付き",
                "bottom",
                "aozora-bottom-0",
                "ここで地付き終わり",
            ),
            (
                "ここから地から１字上げ",
                "bottom",
                "aozora-bottom-1",
                "ここで字上げ終わり",
            ),
        ] {
            assert_forms(
                &[(text.to_owned(), Form::OpenBlock)],
                &[(end.to_owned(), true)],
                kind,
                &items(None, &[class]),
            );
        }
    }

    #[test]
    fn line_notes_apply_to_the_line() {
        for (text, kind, class) in [
            ("３字下げ", "indent", "aozora-indent-3"),
            ("１２字下げ", "indent", "aozora-indent-12"),
            ("地付き", "bottom", "aozora-bottom-0"),
            ("地から３字上げ", "bottom", "aozora-bottom-3"),
            ("改丁", "break", "aozora-break-leaf"),
            ("改ページ", "break", "aozora-break-page"),
            ("改見開き", "break", "aozora-break-spread"),
            ("改段", "break", "aozora-break-column"),
            ("ページの左右中央", "break", "aozora-page-middle"),
        ] {
            assert_forms(
                &[(text.to_owned(), Form::Line)],
                &[],
                kind,
                &items(None, &[class]),
            );
        }
        assert_eq!(parse_note("本文終わり"), Note::EndOfBody);
    }

    #[test]
    fn listed_styles_are_read_together() {
        let (form, read) = styles("ここから４字下げ、横書き、中央揃え、罫囲み");
        assert_eq!(form, Form::OpenBlock);
        let classes: Vec<_> = read.iter().flat_map(|style| style.items()).collect();
        let expected = [
            "aozora-indent-4",
            "aozora-horizontal",
            "aozora-center",
            "aozora-box",
        ];
        let expected: Vec<_> = expected
            .iter()
            .flat_map(|&class| items(None, &[class]))
            .collect();
        assert_eq!(classes, expected);
        assert_eq!(close("ここで字下げ終わり"), (true, read[0].key()));

        let wrapped = Style::Indent {
            first: 2,
            wrapped: Some(3),
        };
        for (text, form, expected) in [
            (
                "ここから２字下げ、折り返して３字下げ、２８字詰め",
                Form::OpenBlock,
                vec![wrapped, Style::Width(28)],
            ),
            (
                "ここから罫囲み、２字下げ、折り返して３字下げ",
                Form::OpenBlock,
                vec![Style::Class("aozora-box"), wrapped],
            ),
            (
                "「甲」は太字、２段階大きな文字",
                quoted("甲"),
                vec![Style::Class("aozora-bold"), Style::Larger(2)],
            ),
            (
                "太字、斜体",
                Form::Open,
                vec![Style::Class("aozora-bold"), Style::Class("aozora-italic")],
            ),
            (
                "改ページ、ページの左右中央",
                Form::Line,
                vec![
                    Style::Break("aozora-break-page"),
                    Style::Break("aozora-page-middle"),
                ],
            ),
        ] {
            assert_eq!(styles(text), (form, expected), "{text}");
        }
    }

    #[test]
    fn one_unreadable_item_makes_the_whole_list_unconvertible() {
        for text in [
            "ここから４字下げ、横書き、中くらい、罫囲み",
            "ここから４字下げ、",
            "ここから、４字下げ",
            "ここから横書き、折り返して３字下げ",
            "ここから２字下げ、横書き、折り返して３字下げ",
            "ここから２字下げ、折り返して３字下げ、折り返して４字下げ",
            "ここから２字下げ、折り返して",
            "ここから改行天付き",
            "ここから改行天付き、横書き",
            "ここから折り返して３字下げ",
            "２字下げ、折り返して３字下げ",
            "３字下げ、太字",
            "「甲」は太字、傍点",
            "ここから大見出し、２字下げ",
        ] {
            assert_eq!(parse_note(text), Note::Unknown, "{text}");
        }
        assert_eq!(unsupported("ここから２字下げ、割り注").0, None);
        assert_eq!(
            unsupported("「甲」は太字、キャプション").0,
            quoted_target("甲")
        );
    }

    #[test]
    fn differences_from_the_source_book_are_remarks() {
        for (text, target) in [
            (
                "「紋附だとか」は底本では「絞附だとか」",
                quoted_target("紋附だとか"),
            ),
            ("「広場へに」はママ", quoted_target("広場へに")),
            ("「喋」に「ママ」の注記", quoted_target("喋")),
            (
                "「大空文庫」の左に「ママ」の注記",
                quoted_target("大空文庫"),
            ),
            ("「甲」は大見出し、底本では中見出し", quoted_target("甲")),
            ("「甲」は底本では「「乙」", quoted_target("甲")),
            ("「甲」は底本では「乙」」", quoted_target("甲")),
            ("「甲「」は底本では「甲」", quoted_target("甲「")),
            (
                "「行く」と」は底本では「「行く」と」",
                quoted_target("行く」と"),
            ),
            ("「「」は底本では「」」", quoted_target("「")),
            ("「」」は底本では「「」", quoted_target("」")),
            ("「「行く」は底本では「行く」」", quoted_target("「行く")),
            ("「行く「」は底本では「行く」」", quoted_target("行く「")),
            ("ルビの「「」は底本では「」」", Some(Target::Ruby)),
            ("ルビの「ざる」は底本では「さる」", Some(Target::Ruby)),
            ("ルビの「ざる」は底本では「「さる」", Some(Target::Ruby)),
            ("ルビの「ゆう」はママ", Some(Target::Ruby)),
            ("「」は底本では「甲」", None),
            ("底本では改行", None),
            ("「。」の後ろは底本では空白", quoted_target("。")),
        ] {
            assert_eq!(parse_note(text), remark(target), "{text}");
        }
        for text in [
            "「底本」",
            "「底本」の字",
            "「「甲」は底本」は不明",
            "挿絵「底本」",
        ] {
            assert_eq!(parse_note(text), Note::Unknown, "{text}");
        }
        assert_eq!(apply("「底本」に傍点").0, quoted("底本"));
    }

    #[test]
    fn unsupported_notes_name_what_is_missing() {
        for (texts, reason) in [
            (
                &[
                    "同行大見出し",
                    "同行中見出し終わり",
                    "窓小見出し",
                    "窓大見出し終わり",
                ][..],
                "1行の一部だけを見出しにする書き方がありません",
            ),
            (
                &["左にルビ付き", "左に「れんじ、まど」のルビ付き終わり"],
                "文字の左に付くルビの注釈がありません",
            ),
            (
                &[
                    "注記付き",
                    "「（銘々）」の注記付き終わり",
                    "左に注記付き",
                    "左に「本ト麟太郎※［＃コト、1-2-24］」の注記付き終わり",
                ],
                "文字の横に添える注記に当たる注釈がありません",
            ),
            (
                &[
                    "割り注",
                    "割り注終わり",
                    "ここから割り注",
                    "ここで割り注終わり",
                ],
                "割り注に当たる注釈がありません",
            ),
            (&["改行"], "割り注の中の改行に当たる注釈がありません"),
            (
                &["一", "レ", "一レ", "上レ", "丁"],
                "漢文の返り点に当たる注釈がありません",
            ),
            (
                &["（ノ）", "（シクシテ）", "（弖）"],
                "漢文の訓点送り仮名に当たる注釈がありません",
            ),
            (
                &[
                    "コンドル博士の図（fig47728_06.png、横320×縦322）入る",
                    "石鏃二つの図（fig42154_01.png）入る",
                    "「第一七圖」のキャプション付きの図（fig4990_07.png、横564×縦424）入る",
                    "底本の扉の写真（fig1_01.png）入る",
                ],
                "画像に当たる注釈がありません",
            ),
            (
                &[
                    "キャプション",
                    "キャプション終わり",
                    "ここからキャプション",
                    "ここでキャプション終わり",
                ],
                "キャプションに当たる注釈がありません",
            ),
        ] {
            for text in texts {
                assert_eq!(unsupported(text), (None, reason), "{text}");
            }
        }
        for (rest, reason) in [
            (
                "は同行中見出し",
                "1行の一部だけを見出しにする書き方がありません",
            ),
            (
                "は窓中見出し",
                "1行の一部だけを見出しにする書き方がありません",
            ),
            (
                "の左に「ザル」のルビ",
                "文字の左に付くルビの注釈がありません",
            ),
            (
                "に「〔呎〕」の注記",
                "文字の横に添える注記に当たる注釈がありません",
            ),
            (
                "の左に「「北」の注記",
                "文字の横に添える注記に当たる注釈がありません",
            ),
            ("はキャプション", "キャプションに当たる注釈がありません"),
        ] {
            let text = format!("「未」{rest}");
            assert_eq!(unsupported(&text), (quoted_target("未"), reason), "{text}");
        }
    }

    #[test]
    fn near_misses_of_the_other_forms_are_unknown() {
        for text in [
            "字下げ",
            "○字下げ",
            "１２３４字下げ",
            "１０字詰め",
            "地から字上げ",
            "「甲」は３字下げ",
            "「甲」に大見出し",
            "ここから改丁",
            "字下げ終わり",
            "地付き終わり",
            "ここで３字下げ終わり",
            "改丁終わり",
            "ここで本文終わり",
            "同行見出し",
            "「甲」に「乙」のルビ",
            "ルビ付き",
            "ここから改行",
            "挿絵入る",
            "（）",
            "一番",
        ] {
            assert_eq!(parse_note(text), Note::Unknown, "{text}");
        }
    }
}
