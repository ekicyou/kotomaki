//! 1つのファイルの検査：ほかのファイルを見ずに判定できる問題を報告にする。

use std::collections::BTreeSet;

use super::{
    ATTRIBUTE_MALFORMED, AssetLookup, FOOTNOTE_UNDEFINED, FOOTNOTE_UNUSED, FORMAT_CLASS,
    FORMAT_EMPHASIS, FORMAT_HTML, FORMAT_INSTRUCTION, FRONT_MATTER_INVALID, INDENTED_CODE,
    INVALID_UTF8, SETEXT_HEADING, TRAILING_SPACE_BREAK, Target, UNDEFINED_LINK_REFERENCE,
    UNKNOWN_ALERT,
};
use crate::model::{Block, BlockId, BlockKind, Inline, InlineKind, SourceSpan, SyntaxNoteKind};
use crate::report::Report;

/// 見つけた問題をすべて返す。並び順は決めない。
pub(super) fn check(target: &Target<'_>, _assets: &dyn AssetLookup) -> Vec<Report> {
    let mut reports = Vec::new();
    reports.extend(invalid_utf8(target));
    reports.extend(syntax_notes(target));
    reports.extend(html(target));
    reports.extend(footnotes(target));
    reports
}

fn invalid_utf8(target: &Target<'_>) -> Option<Report> {
    let offset = target.file.utf8_failure()?.valid_up_to;
    let message = format!(
        "先頭から {} バイト目から UTF-8 として読めません",
        offset + 1
    );
    let report = target.report(INVALID_UTF8, message);
    Some(report.with_data("offset", offset.into()))
}

fn syntax_notes(target: &Target<'_>) -> impl Iterator<Item = Report> {
    target.file.notes().iter().map(|note| {
        let (rule, message) = match &note.kind {
            SyntaxNoteKind::Emphasis => (FORMAT_EMPHASIS, formatting("強調")),
            SyntaxNoteKind::Strong => (FORMAT_EMPHASIS, formatting("太字")),
            SyntaxNoteKind::Strikethrough => (FORMAT_EMPHASIS, formatting("打ち消し線")),
            SyntaxNoteKind::HtmlInAltText => (
                FORMAT_HTML,
                html_message(target, note.source, "代替テキストの中の HTML "),
            ),
            SyntaxNoteKind::ClassSpec => (FORMAT_CLASS, formatting("クラス")),
            SyntaxNoteKind::InstructionAttribute { name } => {
                (FORMAT_INSTRUCTION, formatting(&format!("属性「{name}」")))
            }
            // 書き損じ、同じ名前の属性の重なり、図の2つ目の固定ID のどれにも、この所見が付く。
            SyntaxNoteKind::MalformedAttributes => (
                ATTRIBUTE_MALFORMED,
                "波括弧の指定を読めません。書き方が正しくないか、同じ名前の属性が重なっているか、1つの図に固定ID が2つ以上あります".to_owned(),
            ),
            SyntaxNoteKind::SetextHeading => {
                let (underline, mark) = if target.written(note.source).trim_end().ends_with('=') {
                    ('=', "#")
                } else {
                    ('-', "##")
                };
                let message = format!(
                    "「{underline}」の下線で書いた見出しです。下線を消し、行の頭に「{mark} 」を付けてください"
                );
                (SETEXT_HEADING, message)
            }
            SyntaxNoteKind::IndentedCode => (
                INDENTED_CODE,
                "字下げだけで書いたコードブロックです。「```」の行で囲んでください".to_owned(),
            ),
            SyntaxNoteKind::TrailingSpaceBreak => (
                TRAILING_SPACE_BREAK,
                "行末の空白で書いた改行です。空白の代わりに「\\」を行末に書いてください".to_owned(),
            ),
            // 空白の数や書く行が違うだけで、名前は決まった5つのどれかのこともある。
            SyntaxNoteKind::UnknownAlert { name } => (
                UNKNOWN_ALERT,
                format!(
                    "「[!{name}]」を注記として読めません。引用の最初の行に「> [!NOTE]」の形で書き、種類は NOTE・TIP・IMPORTANT・WARNING・CAUTION から選んでください"
                ),
            ),
            SyntaxNoteKind::UndefinedLinkReference { label } => (
                UNDEFINED_LINK_REFERENCE,
                format!("参照リンクの定義「{label}」がありません"),
            ),
            SyntaxNoteKind::FrontMatterInvalid { detail } => {
                let detail = detail.trim_end_matches('。');
                let message = format!("front matter を読めません。{detail}");
                (FRONT_MATTER_INVALID, message)
            }
        };
        target.report_at(rule, note.source, message)
    })
}

fn formatting(what: &str) -> String {
    format!("{what}は、書式の指定です。本文に書かず、注釈に書いてください")
}

fn html(target: &Target<'_>) -> impl Iterator<Item = Report> {
    let blocks = target.file.blocks().iter();
    let written = blocks.flat_map(|block| {
        let whole = matches!(block.kind, BlockKind::HtmlBlock { .. }).then_some(block.source);
        let tags = inlines(block)
            .filter(|inline| matches!(inline.kind, InlineKind::RawHtml { .. }))
            .map(|inline| inline.source);
        whole.into_iter().chain(tags)
    });
    written.map(|source| {
        let message = html_message(target, source, "HTML ");
        target.report_at(FORMAT_HTML, source, message)
    })
}

fn html_message(target: &Target<'_>, source: SourceSpan, tag: &str) -> String {
    if is_only_comments(target.written(source)) {
        "HTML のコメントです。本文には書かないでください".to_owned()
    } else {
        formatting(tag)
    }
}

/// `<!-- 甲 --><b>乙</b>` のように、コメントで始まるブロックにタグが続くこともある。
fn is_only_comments(html: &str) -> bool {
    let mut rest = html.trim();
    while let Some(comment) = rest.strip_prefix("<!") {
        if !comment.starts_with("--") {
            return false;
        }
        let Some((_, after)) = comment.split_once("-->") else {
            return true;
        };
        rest = after.trim_start();
    }
    rest.is_empty()
}

/// 脚注の本文の中に書いた参照も、脚注を指すものとして数える。
fn footnotes(target: &Target<'_>) -> Vec<Report> {
    let mut reports = Vec::new();
    let mut used = BTreeSet::new();
    for inline in target.file.blocks().iter().flat_map(inlines) {
        match &inline.kind {
            InlineKind::FootnoteRef {
                target: Some(body), ..
            } => {
                used.insert(*body);
            }
            InlineKind::FootnoteRef {
                label,
                target: None,
            } => {
                let message = format!("脚注「{label}」の本文が、このファイルにありません");
                reports.push(target.report_at(FOOTNOTE_UNDEFINED, inline.source, message));
            }
            _ => {}
        }
    }
    for (id, block) in (0..).map(BlockId).zip(target.file.blocks()) {
        if let BlockKind::Footnote { label } = &block.kind
            && !used.contains(&id)
        {
            let message = format!(
                "脚注「{label}」のこの本文を指す参照が、このファイルにありません。同じ名前の本文が2つ以上あるときは、最初のものだけを使います"
            );
            reports.push(target.report_at(FOOTNOTE_UNUSED, block.source, message));
        }
    }
    reports
}

fn inlines(block: &Block) -> impl Iterator<Item = &Inline> {
    block.text.iter().flat_map(|text| text.inlines())
}
