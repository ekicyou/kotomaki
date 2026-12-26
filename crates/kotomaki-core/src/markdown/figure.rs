//! 図：画像だけの行を図にし、続く行をキャプションにする。画像のパスを解決する。

use std::borrow::Cow;

use super::extensions::ids_in_braces;
use super::inlines::trailing_spaces;
use super::{Draft, DraftBlock, DraftText, Fragment, FragmentKind};
use crate::model::{
    BlockKind, FixedId, Image, InlineKind, ResolvedImagePath, SourceSpan, SyntaxNote,
    SyntaxNoteKind,
};

/// 画像だけの行で始まる段落を、図とキャプションに作り直す。
pub(super) fn read(source: &str, draft: &mut Draft) {
    for index in 0..draft.blocks.len() {
        if let Some(caption) = read_figure(source, &mut draft.blocks[index]) {
            let caption = draft.add(caption);
            draft.blocks[index].children.push(caption);
        }
    }
}

/// 段落を図に直し、続く行があればキャプションのブロックを返す。図にならない段落は変えない。
fn read_figure(source: &str, block: &mut DraftBlock) -> Option<DraftBlock> {
    if block.kind != BlockKind::Paragraph {
        return None;
    }
    let fragments = &block.text.as_ref()?.fragments;
    let ImageLine { image, ids, end } = image_line(source, block.source, fragments)?;
    let mut ids = ids.into_iter();
    block.kind = BlockKind::Figure {
        image,
        id: ids.next().map(|(_, id)| id),
    };
    // 図の固定ID は1つだけなので、残りは黙って捨てずに知らせる。
    block.notes.extend(ids.map(|(brace, _)| SyntaxNote {
        kind: SyntaxNoteKind::MalformedAttributes,
        source: brace,
    }));

    let mut following = block.text.take()?.fragments.into_iter().skip(end);
    let line_break = following.next()?.source;
    let fragments: Vec<_> = following.collect();
    let start = continued_line_start(source, line_break.end, &fragments);
    let (notes, image_notes) = std::mem::take(&mut block.notes)
        .into_iter()
        .partition(|note| note.source.start >= start);
    block.notes = image_notes;
    block.notes.extend(trailing_spaces(source, line_break));
    Some(DraftBlock {
        kind: BlockKind::FigureCaption,
        source: SourceSpan {
            start,
            end: block.source.end,
        },
        children: Vec::new(),
        text: Some(DraftText {
            origin: start,
            fragments,
        }),
        notes,
    })
}

/// 段落の最初の行が、画像1つと波括弧の記法だけからなるかどうか。paragraph は段落の範囲、fragments はその断片。
pub(super) fn begins_with_image_line(
    source: &str,
    paragraph: SourceSpan,
    fragments: &[Fragment],
) -> bool {
    image_line(source, paragraph, fragments).is_some()
}

/// 段落の最初の行。画像1つと、波括弧の記法だけからなる。
struct ImageLine {
    image: Image,
    /// ID を持つ波括弧の範囲と、その固定ID。書かれた順。
    ids: Vec<(SourceSpan, FixedId)>,
    /// 行の断片の数。
    end: usize,
}

/// 代替テキストの中の改行は、行の終わりとしない。
fn image_line(source: &str, paragraph: SourceSpan, fragments: &[Fragment]) -> Option<ImageLine> {
    let mut found = None;
    let mut end = fragments.len();
    let mut line_end = paragraph.end;
    for (index, Fragment { source: span, kind }) in fragments.iter().enumerate() {
        match kind {
            FragmentKind::Break { .. } => {
                end = index;
                line_end = span.start;
                break;
            }
            FragmentKind::Atom(InlineKind::Image(image)) if found.is_none() => {
                found = Some((image, *span));
            }
            FragmentKind::Atom(InlineKind::Anchor { .. }) => {}
            FragmentKind::Verbatim
                if source[span.start..span.end]
                    .trim_matches([' ', '\t'])
                    .is_empty() => {}
            _ => return None,
        }
    }
    let (image, span) = found?;
    // `[語]{#id}` の角括弧は断片に残らないので、ソースで確かめる。語は次の行まで続くことがある。
    let mut ids = ids_in_braces(
        source,
        SourceSpan {
            start: paragraph.start,
            end: span.start,
        },
    )?;
    ids.extend(ids_in_braces(
        source,
        SourceSpan {
            start: span.end,
            end: line_end,
        },
    )?);
    Some(ImageLine {
        image: image.clone(),
        ids,
        end,
    })
}

/// 行の頭の `> ` と字下げを除いた、続く行の始まり。line_start は前の行の改行の直後の位置、fragments は続く行の断片。
///
/// 深く字下げした `>` は文字なので、最初の断片より後ろへは進まない。
pub(super) fn continued_line_start(
    source: &str,
    line_start: usize,
    fragments: &[Fragment],
) -> usize {
    let rest = &source[line_start..];
    let start = line_start + rest.len() - rest.trim_start_matches([' ', '\t', '>']).len();
    fragments
        .first()
        .map_or(start, |first| start.min(first.source.start))
}

/// 本文のファイル file に書いた画像のパスを解決する。ファイルがあるかどうかは確かめない。
pub(super) fn resolve_path(file: &str, path: &str) -> ResolvedImagePath {
    if path.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() >= 2 && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return ResolvedImagePath::Url;
    }
    match path.as_bytes() {
        [b'/' | b'\\', ..] => return ResolvedImagePath::Absolute,
        [drive, b':', ..] if drive.is_ascii_alphabetic() => return ResolvedImagePath::Absolute,
        _ => {}
    }
    let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
    let decoded = decode_percent(path);
    let mut names: Vec<&str> = Vec::new();
    for name in folder.split('/').chain(decoded.split('/')) {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|last| *last != "..") => {
                names.pop();
            }
            _ => names.push(name),
        }
    }
    ResolvedImagePath::Relative(names.join("/"))
}

/// `%XX` を復号する。UTF-8 にならないときは、書いたとおりの文字列を返す。
fn decode_percent(path: &str) -> Cow<'_, str> {
    if !path.contains('%') {
        return Cow::Borrowed(path);
    }
    let hex = |byte: u8| char::from(byte).to_digit(16);
    let mut decoded = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        if let [b'%', high, low, after @ ..] = rest
            && let (Some(high), Some(low)) = (hex(*high), hex(*low))
        {
            decoded.push((high * 16 + low) as u8);
            rest = after;
        } else {
            decoded.push(*first);
            rest = after;
        }
    }
    String::from_utf8(decoded).map_or(Cow::Borrowed(path), Cow::Owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{
        BodyProfile, FileInput, ReadOptions, blocks, extensions, inlines, read_file,
    };
    use crate::model::{
        BlockId, BlockKind, Image, ImagePath, InlineKind, LogicalText, ParsedFile, SourceSpan,
        SyntaxNoteKind, TextSpan,
    };

    fn assert_relative(file: &str, path: &str, expected: &str) {
        assert_eq!(
            resolve_path(file, path),
            ResolvedImagePath::Relative(expected.to_owned()),
            "{file:?} {path:?}"
        );
    }

    #[test]
    fn a_relative_path_starts_from_the_folder_of_the_file() {
        for (file, path, expected) in [
            ("a.md", "x.png", "x.png"),
            ("本文/010.md", "x.png", "本文/x.png"),
            ("本文/010.md", "img/x.png", "本文/img/x.png"),
            ("本文/010.md", "./img/./x.png", "本文/img/x.png"),
            ("本文/010.md", "img//x.png", "本文/img/x.png"),
            ("本文/010.md", "../img/x.png", "img/x.png"),
            ("本文/第1部/010.md", "../../x.png", "x.png"),
            ("本文/010.md", "a/b/../../../x.png", "x.png"),
            ("本文/010.md", "X.PNG", "本文/X.PNG"),
        ] {
            assert_relative(file, path, expected);
        }
    }

    #[test]
    fn a_path_out_of_the_root_starts_with_parent_folders() {
        assert_relative("a.md", "../x.png", "../x.png");
        assert_relative("本文/010.md", "../../../共有/x.png", "../../共有/x.png");
        assert_relative("本文/010.md", "../../a/../../x.png", "../../x.png");
    }

    #[test]
    fn percent_codes_are_decoded_once() {
        for (path, expected) in [
            ("a%20b.png", "a b.png"),
            ("%E5%9b%B3.png", "図.png"),
            ("図%2e%70ng", "図.png"),
            ("%2E%2E/x.png", "../x.png"),
            ("a%2Fb.png", "a/b.png"),
            ("a%2520b.png", "a%20b.png"),
            ("100%.png", "100%.png"),
            ("a%2", "a%2"),
            ("a%G0%+1%図", "a%G0%+1%図"),
            ("%%41", "%A"),
        ] {
            assert_relative("a.md", path, expected);
        }
    }

    #[test]
    fn a_path_that_does_not_decode_to_utf_8_stays_as_written() {
        for path in ["%90%7D.png", "a%20%FF.png"] {
            assert_relative("a.md", path, path);
        }
    }

    #[test]
    fn a_scheme_of_two_or_more_characters_makes_a_url() {
        for path in [
            "https://a.b/c.png",
            "HTTP://a.b/../c.png",
            "data:image/png;base64,AA",
            "x1:y",
        ] {
            assert_eq!(resolve_path("本文/a.md", path), ResolvedImagePath::Url);
        }
        for path in ["図版:1.png", "a-b:c.png", ":x.png", "1:x.png", "a%3Ab.png"] {
            assert!(
                matches!(resolve_path("a.md", path), ResolvedImagePath::Relative(_)),
                "{path:?}"
            );
        }
    }

    #[test]
    fn absolute_paths_are_the_same_on_every_os() {
        for path in [
            "/x.png",
            "//a/x.png",
            "\\\\a\\x.png",
            "\\x.png",
            "C:/x.png",
            "c:x.png",
        ] {
            assert_eq!(
                resolve_path("本文/a.md", path),
                ResolvedImagePath::Absolute,
                "{path:?}"
            );
        }
    }

    #[test]
    fn a_backslash_does_not_separate_folders() {
        assert_relative("本文/a.md", "img\\..\\x.png", "本文/img\\..\\x.png");
        assert_relative("本文/a.md", "..\\x.png", "本文/..\\x.png");
    }

    fn parse(source: &str) -> ParsedFile {
        let input = FileInput {
            path: "本文/a.md",
            bytes: source.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Technical,
        };
        read_file(input, &options)
    }

    fn slice(source: &str, span: SourceSpan) -> &str {
        &source[span.start..span.end]
    }

    /// ブロックごとの、種類・ソースの切り出し・論理テキスト。
    fn outline(source: &str) -> Vec<(&'static str, String, Option<String>)> {
        parse(source)
            .blocks()
            .iter()
            .map(|block| {
                (
                    block.kind.name(),
                    slice(source, block.source).to_owned(),
                    block.text.as_ref().map(|text| text.as_str().to_owned()),
                )
            })
            .collect()
    }

    fn assert_outline(source: &str, expected: &[(&'static str, &str, Option<&str>)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|&(name, written, text)| (name, written.to_owned(), text.map(str::to_owned)))
            .collect();
        assert_eq!(outline(source), expected, "{source:?}");
    }

    /// 図ごとの、代替テキストと、固定ID の値とソースの切り出し。
    fn figures(source: &str) -> Vec<(String, Option<(String, String)>)> {
        parse(source)
            .blocks()
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Figure { image, id } => {
                    let id = id
                        .as_ref()
                        .map(|id| (id.value.clone(), slice(source, id.source).to_owned()));
                    Some((image.alt.clone(), id))
                }
                _ => None,
            })
            .collect()
    }

    fn assert_ids(source: &str, expected: Option<&str>) {
        let expected = expected.map(|id| (id.to_owned(), id.to_owned()));
        assert_eq!(figures(source), [("図".to_owned(), expected)], "{source:?}");
    }

    fn notes(source: &str) -> Vec<(SyntaxNoteKind, &str)> {
        parse(source)
            .notes()
            .iter()
            .map(|note| (note.kind.clone(), slice(source, note.source)))
            .collect()
    }

    fn caption(file: &ParsedFile) -> &LogicalText {
        file.blocks()
            .iter()
            .find(|block| block.kind == BlockKind::FigureCaption)
            .and_then(|block| block.text.as_ref())
            .expect("the source has a caption")
    }

    #[test]
    fn a_paragraph_of_one_image_becomes_a_figure_without_text() {
        let source = "![代替 *強*](img/a.png \"題\")\n";
        let file = parse(source);
        let [figure] = file.blocks() else {
            panic!("{:?}", file.blocks());
        };
        assert_eq!(
            figure.kind,
            BlockKind::Figure {
                image: Image {
                    path: ImagePath {
                        raw: "img/a.png".to_owned(),
                        resolved: ResolvedImagePath::Relative("本文/img/a.png".to_owned()),
                    },
                    alt: "代替 強".to_owned(),
                    title: Some("題".to_owned()),
                },
                id: None,
            }
        );
        assert_eq!(figure.text, None);
        assert!(figure.children.is_empty());
        assert_eq!(slice(source, figure.source), source.trim_end());
        assert_eq!(notes(source), [(SyntaxNoteKind::Emphasis, "*強*")]);
    }

    #[test]
    fn the_following_lines_become_the_caption_of_the_figure() {
        let source = "前\n\n![図](a.png)\n一行目\nword\nword  \n\n後\n";
        assert_outline(
            source,
            &[
                ("paragraph", "前", Some("前")),
                ("figure", "![図](a.png)\n一行目\nword\nword  ", None),
                (
                    "figure-caption",
                    "一行目\nword\nword  ",
                    Some("一行目word word"),
                ),
                ("paragraph", "後", Some("後")),
            ],
        );
        let file = parse(source);
        assert_eq!(file.blocks()[1].children, [BlockId(2)]);
        assert_eq!(file.blocks()[2].parent, Some(BlockId(1)));
    }

    #[test]
    fn only_a_first_line_of_one_image_and_braces_makes_a_figure() {
        for source in [
            "![図](a.png)",
            "  ![図](a.png)  ",
            "![図](a.png){#a}",
            "![図](a.png){.b}",
            "![図](a.png) {#a} {.b}\t{.c}",
            "{#a}![図](a.png)",
            "![図][r]\n\n[r]: a.png",
            "![図]\n\n[図]: a.png",
            "![図](\na.png\n\"題\")",
        ] {
            let found = figures(source);
            assert_eq!(found.len(), 1, "{source:?}");
            assert_eq!(found[0].0, "図", "{source:?}");
        }
        for source in [
            "文![図](a.png)",
            "![図](a.png)。",
            "\u{3000}![図](a.png)",
            "![図](a.png)&#32;",
            "![図](a.png)\\",
            "![図](a.png)![図](b.png)",
            "![図](a.png) ![図](b.png)",
            "[![図](a.png)](b.md)",
            "[![図](a.png)](#b)",
            "*![図](a.png)*",
            "**![図](a.png)\n文**",
            "![図](a.png)<br>",
            "<b>![図](a.png)</b>",
            "![図](a.png)<!-- 注 -->",
            "![図](a.png)`x`",
            "![図](a.png)[^無い]",
            "![図](a.png){読み=x}",
            "[![図](a.png)]{読み=x}",
            "[![図](a.png)]{#a}",
            "[![図](a.png)]{.b}",
            "![図](a.png)[\n文]{#a}",
            "![図](a.png)[\n文]{.b}",
            "![図](a.png){#a\\}",
            "![図](a.png){#a #b}",
            "![図](a.png)\\{#a}",
            "文\\\n![図](a.png)",
            "文\n![図](a.png)\n文",
            "{#a}\n![図](a.png)",
            "\\![図](a.png)",
            "![図](a.png)\n===",
            "# ![図](a.png)",
            "|![図](a.png)|\n|-|\n|![図](a.png)|",
        ] {
            assert!(figures(source).is_empty(), "{source:?}");
        }
    }

    #[test]
    fn an_image_written_over_several_lines_counts_as_the_first_line() {
        assert_outline(
            "![代替\nの文](a.png){#a}\n説明\n",
            &[
                ("figure", "![代替\nの文](a.png){#a}\n説明", None),
                ("figure-caption", "説明", Some("説明")),
            ],
        );
        assert_eq!(
            figures("![代替\nの文](a.png){#a}\n説明\n"),
            [(
                "代替の文".to_owned(),
                Some(("a".to_owned(), "a".to_owned()))
            )]
        );
    }

    #[test]
    fn every_block_that_holds_paragraphs_can_hold_figures() {
        for (source, parent) in [
            ("> ![図](a.png)\n> 説明", "block-quote"),
            ("> [!NOTE]\n> ![図](a.png)\n> 説明", "alert"),
            ("- ![図](a.png)\n  説明", "list-item"),
            ("- 前\n\n  ![図](a.png)\n  説明", "list-item"),
            ("- [x] ![図](a.png)\n  説明", "list-item"),
            ("文[^1]\n\n[^1]: ![図](a.png)\n    説明", "footnote"),
        ] {
            let file = parse(source);
            let figure = file
                .blocks()
                .iter()
                .find(|block| block.kind.name() == "figure")
                .unwrap_or_else(|| panic!("{source:?}"));
            let holder = figure.parent.expect("the figure is inside another block");
            assert_eq!(file.block(holder).kind.name(), parent, "{source:?}");
            assert_eq!(caption(&file).as_str(), "説明", "{source:?}");
        }
    }

    #[test]
    fn the_id_range_covers_only_the_characters_of_the_id() {
        assert_ids("![図](a.png)", None);
        assert_ids("![図](a.png){.b}", None);
        for source in [
            "![図](a.png){#fig-1}",
            "![図](a.png) {#fig-1}",
            "![図](a.png){ #fig-1 }",
            "![図](a.png){.x#fig-1 #fig-1}",
            "![図](a.png){.b}{#fig-1 .c}\n説明",
            "{#fig-1}![図](a.png)",
        ] {
            assert_ids(source, Some("fig-1"));
        }
        let source = "![図](a.png){.x#b #b}";
        let file = parse(source);
        let BlockKind::Figure { id: Some(id), .. } = &file.blocks()[0].kind else {
            panic!("{source:?}");
        };
        assert_eq!(id.source.end, source.len() - 1);
    }

    #[test]
    fn a_figure_keeps_its_first_id_and_reports_the_others() {
        let source = "![図](a.png){#a}{#b .c}{#a}\n説明{#d}\n";
        assert_ids(source, Some("a"));
        assert_eq!(
            notes(source),
            [
                (SyntaxNoteKind::MalformedAttributes, "{#b .c}"),
                (SyntaxNoteKind::ClassSpec, ".c"),
                (SyntaxNoteKind::MalformedAttributes, "{#a}"),
            ]
        );
    }

    #[test]
    fn a_caption_holds_the_inline_elements_of_its_lines() {
        let source = "![図](a.png){#f}\n{#c}*前*[x](u)の[語]{読み=ご}と![絵](b.png)`c`[^1]https://a.b\n\n[^1]: 注\n";
        let file = parse(source);
        let text = caption(&file);
        assert_eq!(text.as_str(), "前xの語と\u{FFFC}https://a.b");
        let inlines: Vec<_> = text
            .inlines()
            .iter()
            .map(|inline| {
                let range = &text.as_str()[inline.range.start..inline.range.end];
                (inline.kind.name(), range, slice(source, inline.source))
            })
            .collect();
        assert_eq!(
            inlines,
            [
                ("anchor", "", "{#c}"),
                ("link", "x", "[x](u)"),
                ("attributes", "語", "[語]{読み=ご}"),
                ("code", "\u{FFFC}", "`c`"),
                ("image", "", "![絵](b.png)"),
                ("link", "https://a.b", "https://a.b"),
                ("footnote-ref", "", "[^1]"),
            ]
        );
        assert!(text.inlines().iter().any(|inline| matches!(
            inline.kind,
            InlineKind::FootnoteRef {
                target: Some(_),
                ..
            }
        )));
    }

    #[test]
    fn notes_go_with_the_lines_they_are_about() {
        let source = "![*a*<i>](a.png){.b}\n説明{.c}*d*[e][f]![<b>](g)\n";
        let mut draft = Draft::default();
        let events = blocks::read(source, 0, &mut draft);
        inlines::read("a.md", source, events, &mut draft);
        extensions::read(source, &mut draft);
        read(source, &mut draft);
        let written: Vec<Vec<_>> = draft
            .blocks
            .iter()
            .map(|block| {
                let mut notes: Vec<_> = block.notes.iter().map(|note| note.source).collect();
                notes.sort();
                notes.into_iter().map(|span| slice(source, span)).collect()
            })
            .collect();
        assert_eq!(
            written,
            [vec!["*a*", "<i>", ".b"], vec![".c", "[e][f]", "<b>"]]
        );
        assert_eq!(notes(source).len(), 7);
    }

    #[test]
    fn a_hard_break_after_the_image_only_ends_the_line() {
        for source in [
            "![図](a.png)\\\n説明\n",
            "![図](a.png)  \n説明\n",
            "![図](a.png){#a}  \r\n説明\r\n",
        ] {
            let file = parse(source);
            assert_eq!(caption(&file).as_str(), "説明", "{source:?}");
            assert!(caption(&file).inlines().is_empty(), "{source:?}");
        }
        assert_eq!(notes("![図](a.png)\\\n説明\n"), []);
        assert_eq!(
            notes("![図](a.png)  \n説明  \n続き\n"),
            [
                (SyntaxNoteKind::TrailingSpaceBreak, "  "),
                (SyntaxNoteKind::TrailingSpaceBreak, "  "),
            ]
        );
        assert_eq!(notes("![図](a.png)  \n"), []);
    }

    #[test]
    fn a_caption_line_without_characters_makes_an_empty_caption() {
        for (source, written, inlines) in [
            ("![図](a.png)\n![絵](b.png)\n", "![絵](b.png)", 1),
            ("![図](a.png)\n<br>\n", "<br>", 1),
            ("![図](a.png)\n  {#a}\n", "{#a}", 1),
            ("> ![図](a.png)\n>  {.a}\n", "{.a}", 0),
        ] {
            let file = parse(source);
            assert_eq!(caption(&file).as_str(), "", "{source:?}");
            assert_eq!(caption(&file).inlines().len(), inlines, "{source:?}");
            let start = source.rfind(written).unwrap();
            assert_eq!(
                caption(&file).to_source(TextSpan { start: 0, end: 0 }),
                [SourceSpan { start, end: start }],
                "{source:?}"
            );
            assert_eq!(outline(source).last().unwrap().1, written, "{source:?}");
        }
    }

    #[test]
    fn a_caption_starts_after_the_line_prefix() {
        for (source, written) in [
            ("![図](a.png)\n   説明\n", "説明"),
            ("> - ![図](a.png)\n>   説明\n", "説明"),
            ("> > ![図](a.png)\n>> 説明\n> 続き\n", "説明\n> 続き"),
            ("> ![図](a.png)\n説明\n", "説明"),
            ("> ![図](a.png)\n>\t*説*明\n", "*説*明"),
            ("![図](a.png)\n     > 説明\n", "> 説明"),
            ("> ![図](a.png)\n>      > 説明\n", "> 説明"),
            ("![図](a.png)\n \\*説明\n", "\\*説明"),
            ("![図](a.png)\n [説]{#a}明\n", "[説]{#a}明"),
            ("![図](a.png)\n {.b} 説明\n", "{.b} 説明"),
            ("![図](a.png)\n\u{3000}説明\n", "\u{3000}説明"),
        ] {
            assert_eq!(outline(source).last().unwrap().1, written, "{source:?}");
            let crlf = source.replace('\n', "\r\n");
            let written = written.replace('\n', "\r\n");
            assert_eq!(outline(&crlf).last().unwrap().1, written, "{crlf:?}");
        }
    }

    #[test]
    fn the_novel_profile_reads_the_same_figures() {
        let source = "![図](a.png){#a}\n説明\n\n地の文\n";
        let input = FileInput {
            path: "本文/a.md",
            bytes: source.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Novel,
        };
        let novel = read_file(input, &options);
        assert_eq!(novel.blocks()[..2], parse(source).blocks()[..2]);
        assert_eq!(caption(&novel).as_str(), "説明");
    }
}
