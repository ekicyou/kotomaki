//! 1つのファイルの検査：ほかのファイルを見ずに判定できる問題を報告にする。

use std::collections::BTreeSet;

use super::{
    ATTRIBUTE_MALFORMED, AssetLookup, AssetStatus, FOOTNOTE_UNDEFINED, FOOTNOTE_UNUSED,
    FORMAT_CLASS, FORMAT_EMPHASIS, FORMAT_HTML, FORMAT_INSTRUCTION, FRONT_MATTER_INVALID,
    IMAGE_ABSOLUTE_PATH, IMAGE_NOT_FOUND, INDENTED_CODE, INVALID_UTF8, SETEXT_HEADING,
    TRAILING_SPACE_BREAK, Target, UNDEFINED_LINK_REFERENCE, UNKNOWN_ALERT,
};
use crate::model::{
    Block, BlockId, BlockKind, Image, Inline, InlineKind, ResolvedImagePath, SourceSpan,
    SyntaxNoteKind,
};
use crate::report::{ProjectPath, Report};

/// 見つけた問題をすべて返す。並び順は決めない。
pub(super) fn check(target: &Target<'_>, assets: &dyn AssetLookup) -> Vec<Report> {
    let mut reports = Vec::new();
    reports.extend(invalid_utf8(target));
    reports.extend(syntax_notes(target));
    reports.extend(html(target));
    reports.extend(images(target, assets));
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
            SyntaxNoteKind::UnreadStrong => (FORMAT_EMPHASIS, unread_mark("**", "太字")),
            SyntaxNoteKind::UnreadStrikethrough => {
                (FORMAT_EMPHASIS, unread_mark("~~", "打ち消し線"))
            }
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

fn unread_mark(mark: &str, what: &str) -> String {
    format!(
        "「{mark}」を{what}の記号として読めないので、文字のまま本文に残ります。前後の「{mark}」を消してください"
    )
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

fn images(target: &Target<'_>, assets: &dyn AssetLookup) -> Vec<Report> {
    let mut reports = Vec::new();
    for block in target.file.blocks() {
        if let BlockKind::Figure { image, .. } = &block.kind {
            reports.extend(check_image(
                target,
                assets,
                image,
                image_line(target, block),
            ));
        }
        for inline in inlines(block) {
            if let InlineKind::Image(image) = &inline.kind {
                reports.extend(check_image(target, assets, image, inline.source));
            }
        }
    }
    reports
}

fn check_image(
    target: &Target<'_>,
    assets: &dyn AssetLookup,
    image: &Image,
    source: SourceSpan,
) -> Option<Report> {
    match &image.path.resolved {
        ResolvedImagePath::Url => None,
        ResolvedImagePath::Absolute => {
            let message = "画像のパスが絶対パスです。本文のファイルからの相対パスで書いてください";
            Some(target.report_at(IMAGE_ABSOLUTE_PATH, source, message.to_owned()))
        }
        ResolvedImagePath::Relative(path) => {
            if assets.lookup(path) == AssetStatus::Found {
                return None;
            }
            let searched = ProjectPath::new(path);
            let searched = searched.as_str();
            let message = format!(
                "画像のファイルがありません。探したパスは「{searched}」です。大文字と小文字も、実際の名前と同じに書いてください"
            );
            let report = target.report_at(IMAGE_NOT_FOUND, source, message);
            Some(report.with_data("searched-path", searched.into()))
        }
    }
}

/// 図のうち、キャプションを除いた、画像と波括弧の記法の範囲。
fn image_line(target: &Target<'_>, figure: &Block) -> SourceSpan {
    let caption = figure.children.first().map(|id| target.file.block(*id));
    let start = figure.source.start;
    let end = caption.map_or(figure.source.end, |caption| caption.source.start);
    // キャプションの前には、改行の記号と、続く行の頭の `> ` や字下げがある。画像も波括弧も、閉じる括弧で終わる。
    let line = target.written(SourceSpan { start, end });
    let line = line.trim_end_matches(|c| !matches!(c, ')' | ']' | '}'));
    SourceSpan {
        start,
        end: start + line.len(),
    }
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
