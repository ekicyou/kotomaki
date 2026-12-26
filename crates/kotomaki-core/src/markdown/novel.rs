//! 小説の設定：1行を1段落にし、場面転換を置く。

use std::collections::BTreeMap;

use super::figure::{begins_with_image_line, continued_line_start};
use super::inlines::trailing_spaces;
use super::{Draft, DraftBlock, DraftId, DraftText, Fragment, FragmentKind};
use crate::model::{BlockKind, SourceSpan, SyntaxNote, SyntaxNoteKind};

/// ブロックの番号ごとの、その直後に足すブロックの番号の列。
type Followers = BTreeMap<usize, Vec<DraftId>>;

/// 下線が `-` の Setext 形式の見出しを、段落と区切りに直す。見出しの行の波括弧と画像を段落のものとして読むために、拡張の記法より先に行う。
///
/// `-` が1つか2つの下線は、書いたとおりの文字の段落にする。
pub(super) fn demote_dash_headings(source: &str, draft: &mut Draft) {
    let mut followers = Followers::new();
    for index in 0..draft.blocks.len() {
        if let Some(underline) = demote(source, &mut draft.blocks[index]) {
            followers.insert(index, vec![draft.add(underline)]);
        }
    }
    add_followers(draft, &followers);
}

/// 見出しを段落に直し、下線のブロックを返す。下線が `-` の見出しでなければ変えない。
fn demote(source: &str, block: &mut DraftBlock) -> Option<DraftBlock> {
    let setext = block
        .notes
        .iter()
        .position(|note| note.kind == SyntaxNoteKind::SetextHeading)?;
    let written = &source[block.source.start..block.source.end];
    let line = written.trim_end_matches([' ', '\t', '\u{B}', '\u{C}']);
    let above = line.trim_end_matches('-');
    let dashes = line.len() - above.len();
    if dashes == 0 {
        return None;
    }
    let content = above
        .trim_end_matches([' ', '\t', '>'])
        .trim_end_matches(['\n', '\r']);
    let underline = SourceSpan {
        start: block.source.start + above.len(),
        end: block.source.end,
    };
    block.kind = BlockKind::Paragraph;
    block.source.end = block.source.start + content.len();
    block.notes.remove(setext);
    let (kind, text) = if dashes >= 3 {
        (BlockKind::ThematicBreak, None)
    } else {
        let text = DraftText {
            origin: underline.start,
            fragments: vec![Fragment {
                source: SourceSpan {
                    start: underline.start,
                    end: underline.start + dashes,
                },
                kind: FragmentKind::Verbatim,
            }],
        };
        (BlockKind::Paragraph, Some(text))
    };
    Some(DraftBlock {
        kind,
        source: underline,
        children: Vec::new(),
        text,
        notes: Vec::new(),
    })
}

/// 段落の2行目からに画像だけの行があれば、その行から別の段落にする。続く行をキャプションとして読むために、図の読み取りより先に行う。
pub(super) fn split_before_figures(source: &str, draft: &mut Draft) {
    let mut followers = Followers::new();
    for index in 0..draft.blocks.len() {
        if let Some(figure) = split_before_figure(source, &mut draft.blocks[index]) {
            followers.insert(index, vec![draft.add(figure)]);
        }
    }
    add_followers(draft, &followers);
}

/// 段落に、画像だけの行の前までを残し、その行からの段落を返す。
///
/// 画像の行の前の強制改行は、行を終わらせるだけのものとする。
fn split_before_figure(source: &str, block: &mut DraftBlock) -> Option<DraftBlock> {
    let (BlockKind::Paragraph, Some(text)) = (&block.kind, &mut block.text) else {
        return None;
    };
    if begins_with_image_line(source, block.source, &text.fragments) {
        return None;
    }
    let mut open = 0_usize;
    let mut found = None;
    for (index, fragment) in text.fragments.iter().enumerate() {
        match fragment.kind {
            FragmentKind::Open(_) => open += 1,
            FragmentKind::Close => open -= 1,
            FragmentKind::Break { .. } if open == 0 => {
                let following = &text.fragments[index + 1..];
                let line = SourceSpan {
                    start: continued_line_start(source, fragment.source.end, following),
                    end: block.source.end,
                };
                if begins_with_image_line(source, line, following) {
                    found = Some((index, line, fragment.source));
                    break;
                }
            }
            _ => {}
        }
    }
    let (index, figure, line_break) = found?;
    let fragments = text.fragments.split_off(index + 1);
    text.fragments.truncate(index);
    let written = &source[line_break.start..line_break.end];
    block.source.end = line_break.start + written.trim_end_matches(['\n', '\r']).len();
    let (notes, notes_before) = std::mem::take(&mut block.notes)
        .into_iter()
        .partition(|note| note.source.start >= figure.start);
    block.notes = notes_before;
    block.notes.extend(trailing_spaces(source, line_break));
    Some(DraftBlock {
        kind: BlockKind::Paragraph,
        source: figure,
        children: Vec::new(),
        text: Some(DraftText {
            origin: figure.start,
            fragments,
        }),
        notes,
    })
}

/// 段落を行で分け、最上位に場面転換を置く。
pub(super) fn arrange(source: &str, draft: &mut Draft) {
    split_paragraph_lines(source, draft);
    place_scene_breaks(source, draft);
}

/// 入れ子の中も含めて、段落を行ごとの段落に分ける。
fn split_paragraph_lines(source: &str, draft: &mut Draft) {
    let mut followers = Followers::new();
    for index in 0..draft.blocks.len() {
        let lines = split_after_first_line(source, &mut draft.blocks[index]);
        if !lines.is_empty() {
            let ids = lines.into_iter().map(|line| draft.add(line)).collect();
            followers.insert(index, ids);
        }
    }
    add_followers(draft, &followers);
}

/// 段落に最初の行だけを残し、2行目からの段落を返す。
///
/// 強制改行と、リンク・強調・属性を付けた語の中の改行では分けない。その後ろの、入れ物の外の改行では分ける。
fn split_after_first_line(source: &str, block: &mut DraftBlock) -> Vec<DraftBlock> {
    let (BlockKind::Paragraph, Some(text)) = (&block.kind, &mut block.text) else {
        return Vec::new();
    };
    let mut open = 0_usize;
    let mut breaks = Vec::new();
    let mut lines = vec![Vec::new()];
    for fragment in std::mem::take(&mut text.fragments) {
        match fragment.kind {
            FragmentKind::Open(_) => open += 1,
            FragmentKind::Close => open -= 1,
            FragmentKind::Break { hard: false } if open == 0 => {
                breaks.push(fragment.source);
                lines.push(Vec::new());
                continue;
            }
            _ => {}
        }
        if let Some(line) = lines.last_mut() {
            line.push(fragment);
        }
    }
    let mut lines = lines.into_iter();
    text.fragments = lines.next().unwrap_or_default();

    let ends = breaks
        .iter()
        .skip(1)
        .map(|line_break| line_break.start)
        .chain([block.source.end]);
    let mut following: Vec<_> = lines
        .zip(&breaks)
        .zip(ends)
        .map(|((fragments, line_break), end)| {
            let start = continued_line_start(source, line_break.end, &fragments);
            DraftBlock {
                kind: BlockKind::Paragraph,
                source: SourceSpan { start, end },
                children: Vec::new(),
                text: Some(DraftText {
                    origin: start,
                    fragments,
                }),
                notes: Vec::new(),
            }
        })
        .collect();
    if let Some(first) = breaks.first() {
        block.source.end = first.start;
        move_notes(&mut block.notes, &mut following);
    }
    following
}

/// 所見を、その始まりがある行の段落に移す。
fn move_notes(notes: &mut Vec<SyntaxNote>, following: &mut [DraftBlock]) {
    for note in std::mem::take(notes) {
        let after = following.partition_point(|line| line.source.start <= note.source.start);
        match after.checked_sub(1) {
            Some(line) => following[line].notes.push(note),
            None => notes.push(note),
        }
    }
}

/// 最上位の区切りを場面転換にし、段落のあいだの空行にも場面転換を置く。続くものは最初の1つだけを残す。
///
/// 下線が `-` の見出しを直すと、空行をはさまない段落が並ぶことがあるので、空行があるかどうかはソースで確かめる。
fn place_scene_breaks(source: &str, draft: &mut Draft) {
    let roots = std::mem::take(&mut draft.roots);
    let mut placed: Vec<DraftId> = Vec::with_capacity(roots.len());
    for root in roots {
        let is_rule = draft.blocks[root.0].kind == BlockKind::ThematicBreak;
        if is_rule {
            draft.blocks[root.0].kind = BlockKind::SceneBreak;
        }
        if let Some(previous) = placed.last() {
            let previous = &draft.blocks[previous.0];
            let block = &draft.blocks[root.0];
            if is_rule && previous.kind == BlockKind::SceneBreak {
                continue;
            }
            if previous.kind == BlockKind::Paragraph
                && block.kind == BlockKind::Paragraph
                && let Some(blank) = blank_lines(source, previous.source.end, block.source.start)
            {
                let scene_break = DraftBlock {
                    kind: BlockKind::SceneBreak,
                    source: blank,
                    children: Vec::new(),
                    text: None,
                    notes: Vec::new(),
                };
                placed.push(draft.add(scene_break));
            }
        }
        placed.push(root);
    }
    draft.roots = placed;
}

/// 行の途中の from から、to のある行の前までで、最初に続いている空行の範囲。幅がなくならないように、空行の改行も含める。
///
/// あいだには、ブロックにならないリンクの定義の行もある。
fn blank_lines(source: &str, from: usize, to: usize) -> Option<SourceSpan> {
    let next_line = |at: usize| {
        let rest = &source[at..to];
        let end = rest.find(['\n', '\r'])?;
        let length = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        Some(at + end + length)
    };
    let mut start = next_line(from)?;
    let mut end = start;
    while let Some(next) = next_line(end) {
        let is_blank = source[end..next]
            .trim_matches([' ', '\t', '\n', '\r'])
            .is_empty();
        if !is_blank && start < end {
            break;
        }
        end = next;
        if !is_blank {
            start = next;
        }
    }
    (start < end).then_some(SourceSpan { start, end })
}

/// 最上位と、すべてのブロックの子の列で、followers のブロックを元のブロックの直後に入れる。
fn add_followers(draft: &mut Draft, followers: &Followers) {
    if followers.is_empty() {
        return;
    }
    let lists = draft.blocks.iter_mut().map(|block| &mut block.children);
    for list in lists.chain([&mut draft.roots]) {
        if list.iter().any(|id| followers.contains_key(&id.0)) {
            *list = list
                .iter()
                .flat_map(|id| {
                    let added = followers.get(&id.0).into_iter().flatten();
                    std::iter::once(id).chain(added).copied()
                })
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use crate::model::{InlineKind, LogicalText, ParsedFile};

    fn parse(source: &str) -> ParsedFile {
        let input = FileInput {
            path: "本文/a.md",
            bytes: source.as_bytes(),
        };
        let options = ReadOptions {
            profile: BodyProfile::Novel,
        };
        read_file(input, &options)
    }

    fn slice(source: &str, span: SourceSpan) -> &str {
        &source[span.start..span.end]
    }

    /// ブロックごとの、入れ子の深さ・種類・ソースの切り出し・論理テキスト。
    fn outline(source: &str) -> Vec<(usize, &'static str, String, Option<String>)> {
        let file = parse(source);
        let mut depths = Vec::new();
        for block in file.blocks() {
            depths.push(
                block
                    .parent
                    .map_or(0, |parent| depths[parent.0 as usize] + 1),
            );
        }
        depths
            .into_iter()
            .zip(file.blocks())
            .map(|(depth, block)| {
                (
                    depth,
                    block.kind.name(),
                    slice(source, block.source).to_owned(),
                    block.text.as_ref().map(|text| text.as_str().to_owned()),
                )
            })
            .collect()
    }

    fn assert_outline(source: &str, expected: &[(usize, &'static str, &str, Option<&str>)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|&(depth, name, written, text)| {
                (depth, name, written.to_owned(), text.map(str::to_owned))
            })
            .collect();
        assert_eq!(outline(source), expected, "{source:?}");
    }

    /// 最上位の並び。段落は論理テキスト、場面転換は `*`、ほかは種類の名前。
    fn flow(source: &str) -> Vec<String> {
        let file = parse(source);
        file.roots()
            .iter()
            .map(|root| &file.blocks()[root.0 as usize])
            .map(|block| match (&block.kind, &block.text) {
                (BlockKind::Paragraph, Some(text)) => text.as_str().to_owned(),
                (BlockKind::SceneBreak, None) => "*".to_owned(),
                (kind, _) => kind.name().to_owned(),
            })
            .collect()
    }

    fn assert_flow(source: &str, expected: &[&str]) {
        assert_eq!(flow(source), expected, "{source:?}");
        let crlf = source.replace('\n', "\r\n");
        assert_eq!(flow(&crlf), expected, "{crlf:?}");
    }

    /// 場面転換の、ソースの切り出し。
    fn scene_breaks(source: &str) -> Vec<&str> {
        parse(source)
            .blocks()
            .iter()
            .filter(|block| block.kind == BlockKind::SceneBreak)
            .map(|block| slice(source, block.source))
            .collect()
    }

    fn notes(source: &str) -> Vec<(SyntaxNoteKind, &str)> {
        parse(source)
            .notes()
            .iter()
            .map(|note| (note.kind.clone(), slice(source, note.source)))
            .collect()
    }

    fn texts(file: &ParsedFile) -> Vec<&LogicalText> {
        file.blocks()
            .iter()
            .filter_map(|block| block.text.as_ref())
            .collect()
    }

    /// 段落ごとの、インライン要素の名前とソースの切り出し。
    fn inlines(source: &str) -> Vec<Vec<(&'static str, &str)>> {
        texts(&parse(source))
            .into_iter()
            .map(|text| {
                text.inlines()
                    .iter()
                    .map(|inline| (inline.kind.name(), slice(source, inline.source)))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn every_line_is_a_paragraph_with_its_own_range() {
        assert_outline(
            "一行目。 \n二行目。\n  word\nword \n",
            &[
                (0, "paragraph", "一行目。 ", Some("一行目。")),
                (0, "paragraph", "二行目。", Some("二行目。")),
                (0, "paragraph", "word", Some("word")),
                (0, "paragraph", "word ", Some("word")),
            ],
        );
        assert_outline(
            "一行目。\r\n二行目。\r\n",
            &[
                (0, "paragraph", "一行目。", Some("一行目。")),
                (0, "paragraph", "二行目。", Some("二行目。")),
            ],
        );
    }

    #[test]
    fn wide_spaces_at_the_head_of_a_line_stay() {
        assert_outline(
            "\u{3000}一行目。\n\u{3000}二行目。\n\u{3000}\n「台詞」\n",
            &[
                (0, "paragraph", "\u{3000}一行目。", Some("\u{3000}一行目。")),
                (0, "paragraph", "\u{3000}二行目。", Some("\u{3000}二行目。")),
                (0, "paragraph", "\u{3000}", Some("\u{3000}")),
                (0, "paragraph", "「台詞」", Some("「台詞」")),
            ],
        );
    }

    #[test]
    fn a_hard_break_does_not_end_the_paragraph() {
        assert_flow("一\\\n二\n三  \n四\n", &["一\n二", "三\n四"]);
    }

    #[test]
    fn a_line_break_inside_a_container_joins_the_lines_and_later_ones_still_split() {
        assert_flow("前\n[a\nb](u)後\n次\n", &["前", "a b後", "次"]);
        assert_flow("*甲\n乙*丙\n丁\n", &["甲乙丙", "丁"]);
        assert_flow("~~甲\n**乙\n丙**~~\n丁\n", &["甲乙丙", "丁"]);
        assert_flow("[甲\n乙]{読み=x}丙\n丁\n", &["甲乙丙", "丁"]);
        assert_flow("`甲\n乙`丙\n丁\n", &["\u{FFFC}丙", "丁"]);
        assert_flow("![甲\n乙](u)丙\n丁\n", &["丙", "丁"]);
        assert_flow("*甲*\n*乙*\n", &["甲", "乙"]);
        assert_flow("[*甲]{a=x}\n乙*\n丙\n", &["甲乙", "丙"]);
        assert_flow("*甲[乙*\n丙]{a=x}\n丁\n", &["甲乙丙", "丁"]);
    }

    #[test]
    fn elements_and_notes_go_with_their_lines() {
        let source = "{#a}甲[^x]\n`乙`{.c}\n[丙\n丁]{#d}\n*戊* [己][無し] [庚]{読み= }\n{.e}\n辛";
        assert_eq!(
            inlines(source),
            [
                vec![("anchor", "{#a}"), ("footnote-ref", "[^x]")],
                vec![("code", "`乙`")],
                vec![("anchor", "{#d}")],
                vec![],
                vec![],
                vec![],
                vec![],
            ]
        );
        assert_eq!(
            notes(source),
            [
                (SyntaxNoteKind::ClassSpec, ".c"),
                (SyntaxNoteKind::Emphasis, "*戊*"),
                (
                    SyntaxNoteKind::UndefinedLinkReference {
                        label: "無し".to_owned()
                    },
                    "[己][無し]"
                ),
                (SyntaxNoteKind::MalformedAttributes, "{読み= }"),
                (SyntaxNoteKind::ClassSpec, ".e"),
            ]
        );
        assert_outline(
            "一{#a}\n[丙\n丁]{#d}\n{.e}\n",
            &[
                (0, "paragraph", "一{#a}", Some("一")),
                (0, "paragraph", "[丙", Some("丙")),
                (0, "paragraph", "丁]{#d}", Some("丁")),
                (0, "paragraph", "{.e}", Some("")),
            ],
        );
    }

    #[test]
    fn a_note_belongs_to_the_block_of_the_line_where_it_starts() {
        let source = "一{.a}\n二\n[三][x\ny]\n四{.b}\n![五\n<i>](z)";
        let mut draft = Draft::default();
        let events = crate::markdown::blocks::read(source, 0, &mut draft);
        crate::markdown::inlines::read("a.md", source, events, &mut draft);
        crate::markdown::extensions::read(source, &mut draft);
        arrange(source, &mut draft);
        let found: Vec<Vec<_>> = draft
            .roots
            .iter()
            .map(|id| {
                draft.blocks[id.0]
                    .notes
                    .iter()
                    .map(|note| slice(source, note.source))
                    .collect()
            })
            .collect();
        assert_eq!(
            found,
            [
                vec![".a"],
                vec![],
                vec!["[三][x\ny]"],
                vec![],
                vec![".b"],
                vec!["<i>"],
            ]
        );
    }

    #[test]
    fn a_line_without_logical_text_points_to_its_own_head() {
        let source = "一\n  {#a}\n二\n";
        let file = parse(source);
        let text = texts(&file)[1];
        assert_eq!(text.as_str(), "");
        let at = source.find('{').expect("the source has a brace");
        assert_eq!(
            text.to_source(crate::model::TextSpan { start: 0, end: 0 }),
            [SourceSpan { start: at, end: at }]
        );
    }

    #[test]
    fn nested_paragraphs_split_without_container_symbols_and_without_scene_breaks() {
        assert_outline(
            "> 甲\n>  乙\n丙\n>\n> 丁\n",
            &[
                (0, "block-quote", "> 甲\n>  乙\n丙\n>\n> 丁", None),
                (1, "paragraph", "甲", Some("甲")),
                (1, "paragraph", "乙", Some("乙")),
                (1, "paragraph", "丙", Some("丙")),
                (1, "paragraph", "丁", Some("丁")),
            ],
        );
        assert_outline(
            "- 甲\n  乙\n\n  丙\n  ***\n- 丁\n      > 戊\n",
            &[
                (
                    0,
                    "list",
                    "- 甲\n  乙\n\n  丙\n  ***\n- 丁\n      > 戊",
                    None,
                ),
                (1, "list-item", "- 甲\n  乙\n\n  丙\n  ***", None),
                (2, "paragraph", "甲", Some("甲")),
                (2, "paragraph", "乙", Some("乙")),
                (2, "paragraph", "丙", Some("丙")),
                (2, "thematic-break", "***", None),
                (1, "list-item", "- 丁\n      > 戊", None),
                (2, "paragraph", "丁", Some("丁")),
                (2, "paragraph", "> 戊", Some("> 戊")),
            ],
        );
        assert_outline(
            "[^a]: 甲\n    乙\n\n    丙\n",
            &[
                (0, "footnote", "[^a]: 甲\n    乙\n\n    丙", None),
                (1, "paragraph", "甲", Some("甲")),
                (1, "paragraph", "乙", Some("乙")),
                (1, "paragraph", "丙", Some("丙")),
            ],
        );
    }

    #[test]
    fn headings_cells_and_captions_do_not_split() {
        assert_eq!(
            flow("甲\n乙\n===\n\n| a |\n|---|\n| b |\n"),
            ["heading", "table"]
        );
        assert_outline(
            "![図](a.png)\n甲\n乙\n",
            &[
                (0, "figure", "![図](a.png)\n甲\n乙", None),
                (1, "figure-caption", "甲\n乙", Some("甲乙")),
            ],
        );
    }

    #[test]
    fn a_later_line_of_one_image_begins_a_figure() {
        assert_outline(
            "一\n二 \n![図](a.png){#f .b}\n説明\n続き\n\n後\n",
            &[
                (0, "paragraph", "一", Some("一")),
                (0, "paragraph", "二 ", Some("二")),
                (0, "figure", "![図](a.png){#f .b}\n説明\n続き", None),
                (1, "figure-caption", "説明\n続き", Some("説明続き")),
                (0, "paragraph", "後", Some("後")),
            ],
        );
        assert_outline(
            "一\n  {#f} ![図](a.png)  ",
            &[
                (0, "paragraph", "一", Some("一")),
                (0, "figure", "{#f} ![図](a.png)  ", None),
            ],
        );
        let ids = |source: &str| -> Vec<_> {
            parse(source)
                .blocks()
                .iter()
                .filter_map(|block| match &block.kind {
                    BlockKind::Figure { image, id } => {
                        Some((image.alt.clone(), id.as_ref().map(|id| id.value.clone())))
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            ids("一\n![図](a.png){#f}\n![絵](b.png){#g}\n"),
            [("図".to_owned(), Some("f".to_owned()))]
        );
        assert_eq!(
            ids("一\n![代替\nの文](a.png)\n"),
            [("代替の文".to_owned(), None)]
        );
        for source in [
            "一\n文![図](a.png)\n",
            "一\n\u{3000}![図](a.png)\n",
            "一\n![図](a.png)[^a]\n",
            "一\n[![図](a.png)]{#a}\n",
            "一\n*![図](a.png)*\n",
            "*一\n![図](a.png)\n二*\n",
            "[一\n![図](a.png)\n二]{読み=x}\n",
            "一\n![図](a.png)\n===\n",
        ] {
            assert_eq!(ids(source), [], "{source:?}");
        }
    }

    #[test]
    fn a_later_figure_makes_no_scene_break_and_keeps_the_order() {
        assert_flow(
            "一\n二\n![図](a.png)\n説明\n\n三\n四\n",
            &["一", "二", "figure", "三", "四"],
        );
        assert_flow("一\n![図](a.png)\n---\n二\n", &["一", "figure", "*", "二"]);
        assert_flow("一\n![図](a.png)\n--\n", &["一", "figure", "--"]);
        assert_flow("一\n\n二\n![図](a.png)\n", &["一", "*", "二", "figure"]);
        assert_flow("一  \n二\n![図](a.png)\n", &["一\n二", "figure"]);
    }

    #[test]
    fn a_line_of_one_image_after_a_hard_break_begins_a_figure() {
        assert_outline(
            "一\\\n![図](a.png)\n",
            &[
                (0, "paragraph", "一\\", Some("一")),
                (0, "figure", "![図](a.png)", None),
            ],
        );
        let source = "一  \n![図](a.png)  \n説明\n";
        assert_outline(
            source,
            &[
                (0, "paragraph", "一  ", Some("一")),
                (0, "figure", "![図](a.png)  \n説明", None),
                (1, "figure-caption", "説明", Some("説明")),
            ],
        );
        assert_eq!(
            notes(source),
            [
                (SyntaxNoteKind::TrailingSpaceBreak, "  "),
                (SyntaxNoteKind::TrailingSpaceBreak, "  "),
            ]
        );
        assert!(inlines(source).iter().all(Vec::is_empty));
    }

    #[test]
    fn a_later_figure_stays_in_its_container() {
        assert_outline(
            "> 一\n>  ![図](a.png)\n> 説明\n",
            &[
                (0, "block-quote", "> 一\n>  ![図](a.png)\n> 説明", None),
                (1, "paragraph", "一", Some("一")),
                (1, "figure", "![図](a.png)\n> 説明", None),
                (2, "figure-caption", "説明", Some("説明")),
            ],
        );
        assert_outline(
            "- 一\n  ![図](a.png)\n- 二\n",
            &[
                (0, "list", "- 一\n  ![図](a.png)\n- 二", None),
                (1, "list-item", "- 一\n  ![図](a.png)", None),
                (2, "paragraph", "一", Some("一")),
                (2, "figure", "![図](a.png)", None),
                (1, "list-item", "- 二", None),
                (2, "paragraph", "二", Some("二")),
            ],
        );
        assert_outline(
            "[^a]: 一\n    ![図](a.png)\n",
            &[
                (0, "footnote", "[^a]: 一\n    ![図](a.png)", None),
                (1, "paragraph", "一", Some("一")),
                (1, "figure", "![図](a.png)", None),
            ],
        );
    }

    #[test]
    fn notes_go_with_the_lines_around_a_later_figure() {
        let source = "一{.a}\n二{.b}\n![*図*](a.png){.c}{#d}{#e}\n三{.f}\n";
        let mut draft = Draft::default();
        let events = crate::markdown::blocks::read(source, 0, &mut draft);
        crate::markdown::inlines::read("a.md", source, events, &mut draft);
        crate::markdown::extensions::read(source, &mut draft);
        split_before_figures(source, &mut draft);
        crate::markdown::figure::read(source, &mut draft);
        arrange(source, &mut draft);
        let written = |id: &DraftId| {
            let mut notes: Vec<_> = draft.blocks[id.0].notes.iter().map(|n| n.source).collect();
            notes.sort();
            notes.into_iter().map(|span| slice(source, span)).collect()
        };
        let found: Vec<Vec<_>> = draft.roots.iter().map(written).collect();
        assert_eq!(found, [vec![".a"], vec![".b"], vec!["*図*", ".c", "{#e}"]]);
        let caption = &draft.blocks[draft.roots[2].0].children[0];
        assert_eq!(written(caption), [".f"]);
    }

    #[test]
    fn splits_a_long_paragraph_before_a_figure() {
        for line in ["一\n", "[一\n", "{#a}\n"] {
            let source = format!("{}![図](a.png)\n", line.repeat(100_000));
            let file = parse(&source);
            assert_eq!(file.blocks().len(), 100_001, "{line:?}");
        }
    }

    #[test]
    fn blank_lines_between_paragraphs_make_one_scene_break() {
        assert_flow("一\n\n二\n", &["一", "*", "二"]);
        assert_flow("一\n\n\n \t\n\n二\n三\n", &["一", "*", "二", "三"]);
        assert_flow("一\n\n二\n\n三\n", &["一", "*", "二", "*", "三"]);
        assert_flow("\u{FEFF}\n\n一\n二\n\n \n\n", &["一", "二"]);
        assert_flow("一\n\u{3000}\n二\n", &["一", "\u{3000}", "二"]);
    }

    #[test]
    fn a_scene_break_of_blank_lines_covers_those_lines() {
        assert_eq!(
            scene_breaks("一 \n\n二\n\n\t\n \n  三\n"),
            ["\n", "\n\t\n \n"]
        );
        assert_eq!(scene_breaks("一\r\n\r\n二\r\r三"), ["\r\n", "\r"]);
        assert_eq!(scene_breaks("一\n\n\n[a]: u\n\n二"), ["\n\n"]);
        assert_eq!(scene_breaks("一\n\n[a]: u\n二"), ["\n"]);
    }

    #[test]
    fn blank_lines_next_to_other_blocks_make_no_scene_break() {
        assert_flow("---\na: 1\n---\n\n一\n", &["metadata", "一"]);
        assert_flow("一\n\n# 題\n\n二\n", &["一", "heading", "二"]);
        assert_flow("一\n\n題\n===\n\n二\n", &["一", "heading", "二"]);
        assert_flow("一\n\n![図](a.png)\n\n二\n", &["一", "figure", "二"]);
        assert_flow("一\n\n> 引用\n\n二\n", &["一", "block-quote", "二"]);
        assert_flow("一\n\n- 項目\n\n二\n", &["一", "list", "二"]);
        assert_flow("一\n\n```\nx\n```\n\n二\n", &["一", "code-block", "二"]);
        assert_flow("一\n\n|a|\n|-|\n\n二\n", &["一", "table", "二"]);
        assert_flow("一\n\n<!-- x -->\n\n二\n", &["一", "html-block", "二"]);
        assert_flow("一\n\n[^a]: 注\n\n二\n", &["一", "footnote", "二"]);
    }

    #[test]
    fn a_link_definition_between_paragraphs_does_not_hide_the_blank_lines() {
        assert_flow("一\n\n[a]: u\n\n二\n", &["一", "*", "二"]);
        assert_flow("一\n\n[a]: u\n二\n", &["一", "*", "二"]);
        assert_flow("[a]: u\n\n一\n\n[b]: u\n", &["一"]);
    }

    #[test]
    fn a_rule_makes_a_scene_break_anywhere_at_the_top() {
        for rule in ["---", "***", "___", "- - -", " * * *  "] {
            assert_flow(&format!("一\n\n{rule}\n二\n"), &["一", "*", "二"]);
            assert_flow(&format!("一\n\n\n{rule}\n\n\n二\n"), &["一", "*", "二"]);
        }
        assert_flow("***\n一\n\n***\n", &["*", "一", "*"]);
        assert_flow("# 題\n\n***\n\n# 題\n", &["heading", "*", "heading"]);
        assert_flow("***\n\n![図](a.png)\n\n***\n", &["*", "figure", "*"]);
        assert_flow("＊\n\n◇ ◇\n", &["＊", "*", "◇ ◇"]);
    }

    #[test]
    fn scene_breaks_in_a_row_become_the_first_one() {
        assert_flow("一\n\n---\n\n***\n___\n\n二\n", &["一", "*", "二"]);
        assert_eq!(scene_breaks("一\n\n--- \n\n***\n二"), ["--- "]);
        assert_eq!(scene_breaks("一\n-----\n\n***\n[a]: u\n***\n二"), ["-----"]);
        assert_flow("---\n# 題\n***\n", &["*", "heading", "*"]);
    }

    #[test]
    fn a_dash_underline_is_a_scene_break_after_the_lines_above_it() {
        for (source, breaks) in [
            ("甲\n乙\n---\n丙\n", ["---"]),
            ("甲 \n乙  \n  ---- \t\n丙\n", ["---- \t"]),
            ("甲\r\n乙\r\n---\r\n\r\n丙\r\n", ["---"]),
            ("甲\n乙\n---\n\n\n---\n丙\n", ["---"]),
            ("甲\n乙\n- - -\n丙\n", ["- - -"]),
        ] {
            assert_eq!(flow(source), ["甲", "乙", "*", "丙"], "{source:?}");
            assert_eq!(scene_breaks(source), breaks, "{source:?}");
            assert!(notes(source).is_empty(), "{source:?}");
        }
        assert_outline(
            "甲 \n乙  \n---",
            &[
                (0, "paragraph", "甲 ", Some("甲")),
                (0, "paragraph", "乙  ", Some("乙")),
                (0, "scene-break", "---", None),
            ],
        );
    }

    #[test]
    fn a_short_dash_underline_is_a_paragraph() {
        assert_outline(
            "題\n-- \n本文\n",
            &[
                (0, "paragraph", "題", Some("題")),
                (0, "paragraph", "-- ", Some("--")),
                (0, "paragraph", "本文", Some("本文")),
            ],
        );
        assert_flow("題\n-\n本文\n---\n", &["題", "-", "本文", "*"]);
        assert_flow(
            "一\n\n題\n--\n\n本文\n",
            &["一", "*", "題", "--", "*", "本文"],
        );
        assert_eq!(notes("題\n--\n"), []);
        let source = "題\n  --\n";
        let file = parse(source);
        let underline = texts(&file)[1];
        assert_eq!(
            underline.to_source(crate::model::TextSpan { start: 1, end: 2 }),
            [SourceSpan { start: 7, end: 8 }]
        );
    }

    #[test]
    fn an_equal_underline_stays_a_heading() {
        let source = "題 {#a}\n===\n\n#題\n==\n";
        assert_eq!(flow(source), ["heading", "heading"]);
        assert_eq!(
            notes(source),
            [
                (SyntaxNoteKind::SetextHeading, "題 {#a}\n==="),
                (SyntaxNoteKind::SetextHeading, "#題\n=="),
            ]
        );
        assert_eq!(flow("# 題 -\n## ---\n"), ["heading", "heading"]);
    }

    #[test]
    fn a_nested_dash_underline_is_a_thematic_break() {
        assert_outline(
            "> 甲\n> 乙\n> ---\n> ***\n> 丙\n> --\n",
            &[
                (
                    0,
                    "block-quote",
                    "> 甲\n> 乙\n> ---\n> ***\n> 丙\n> --",
                    None,
                ),
                (1, "paragraph", "甲", Some("甲")),
                (1, "paragraph", "乙", Some("乙")),
                (1, "thematic-break", "---", None),
                (1, "thematic-break", "***", None),
                (1, "paragraph", "丙", Some("丙")),
                (1, "paragraph", "--", Some("--")),
            ],
        );
        assert_outline(
            "- 甲\n  ---\n",
            &[
                (0, "list", "- 甲\n  ---", None),
                (1, "list-item", "- 甲\n  ---", None),
                (2, "paragraph", "甲", Some("甲")),
                (2, "thematic-break", "---", None),
            ],
        );
        assert!(notes("> 甲\n> ---\n").is_empty());
        assert_flow("> 甲\n---\n乙\n", &["block-quote", "*", "乙"]);
    }

    #[test]
    fn the_text_above_a_dash_underline_is_read_as_a_paragraph() {
        let source = "題 {#a}\n---\n";
        assert_eq!(inlines(source), [[("anchor", "{#a}")]]);
        assert_eq!(flow(source), ["題 ", "*"]);

        let source = "![図](a.png){#f}\n説明\n---\n本文\n";
        assert_outline(
            source,
            &[
                (0, "figure", "![図](a.png){#f}\n説明", None),
                (1, "figure-caption", "説明", Some("説明")),
                (0, "scene-break", "---", None),
                (0, "paragraph", "本文", Some("本文")),
            ],
        );
        assert_outline(
            "![図](a.png)\n--\n",
            &[
                (0, "figure", "![図](a.png)", None),
                (0, "paragraph", "--", Some("--")),
            ],
        );
        assert_eq!(notes("*題*{.c}\n--\n").len(), 2);
    }

    #[test]
    fn footnote_references_point_to_the_right_block_after_splitting() {
        let source = "一\n二[^a]\n\n[^a]: 注\n    続き\n";
        let file = parse(source);
        let target = texts(&file)
            .iter()
            .flat_map(|text| text.inlines())
            .find_map(|inline| match &inline.kind {
                InlineKind::FootnoteRef { target, .. } => *target,
                _ => None,
            })
            .expect("the reference has a footnote");
        let footnote = &file.blocks()[target.0 as usize];
        assert_eq!(footnote.kind.name(), "footnote");
        assert_eq!(footnote.children.len(), 2);
    }
}
