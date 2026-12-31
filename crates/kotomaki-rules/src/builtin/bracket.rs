//! 括弧の組を求める処理と、本文のブロックを返す処理。

use kotomaki_core::model::{BlockRef, Document};

use super::NativeMatch;
use crate::model::AttributeName;
use crate::normalize::UnitText;

/// 開きと閉じの括弧の組。
const PAIRS: [(char, char); 15] = [
    ('「', '」'),
    ('『', '』'),
    ('（', '）'),
    ('【', '】'),
    ('〈', '〉'),
    ('《', '》'),
    ('〔', '〕'),
    ('［', '］'),
    ('｛', '｝'),
    ('“', '”'),
    ('‘', '’'),
    ('〝', '〟'),
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
];

/// 括弧の組の範囲。閉じた順に並ぶ。
pub(super) fn bracket(_: &Document, _: BlockRef, units: &UnitText<'_>) -> Vec<NativeMatch> {
    let mut found = Vec::new();
    let mut open: Vec<(usize, u32)> = Vec::new();
    // 開きのない閉じのたびに `open` の全体を調べると、長い段落で時間が長さの2乗になる。
    let mut open_counts = [0_usize; PAIRS.len()];
    for at in 0..units.len() {
        let Some(c) = units.plain(at) else { continue };
        let Some(pair) = PAIRS.iter().position(|&(o, e)| c == o || c == e) else {
            continue;
        };
        let (opening, closing) = PAIRS[pair];
        if c == opening {
            open.push((pair, at as u32));
            open_counts[pair] += 1;
        } else if open_counts[pair] > 0 {
            while let Some((popped, start)) = open.pop() {
                open_counts[popped] -= 1;
                if popped == pair {
                    let name = AttributeName::new("kind").expect("空でない名前");
                    found.push(NativeMatch {
                        range: units.span(start..at as u32 + 1),
                        info: vec![(name, String::from_iter([opening, closing]))],
                    });
                    break;
                }
            }
        }
    }
    found
}

/// ブロックの全体の範囲。文字のないブロックでは空の範囲になる。
pub(super) fn body_block(_: &Document, _: BlockRef, units: &UnitText<'_>) -> Vec<NativeMatch> {
    vec![NativeMatch {
        range: units.span(0..units.len() as u32),
        info: Vec::new(),
    }]
}

#[cfg(test)]
mod tests {
    use kotomaki_core::markdown::{BodyProfile, FileInput, ReadOptions, read_file};
    use kotomaki_core::model::{BlockKind, FileId};

    use super::*;

    fn document(markdown: &str) -> Document {
        let input = FileInput {
            path: "a.md",
            bytes: markdown.as_bytes(),
        };
        let profile = BodyProfile::Novel;
        Document::assemble(vec![read_file(input, &ReadOptions { profile })])
    }

    /// `text` の中の括弧の組の、範囲の文字列と `kind` の値。閉じた順に並ぶ。
    fn brackets(text: &str) -> Vec<(&str, String)> {
        let document = document("本文");
        let at = document.blocks().next().unwrap();
        bracket(&document, at, &UnitText::new(text))
            .into_iter()
            .map(|found| {
                let [(name, kind)] = found.info.try_into().unwrap();
                assert_eq!(name.as_str(), "kind");
                (&text[found.range.start..found.range.end], kind)
            })
            .collect()
    }

    /// `brackets` の範囲の文字列だけ。
    fn ranges(text: &str) -> Vec<&str> {
        brackets(text).into_iter().map(|(range, _)| range).collect()
    }

    #[test]
    fn each_of_the_15_pairs_is_found_with_its_kind() {
        let pairs = [
            "「」", "『』", "（）", "【】", "〈〉", "《》", "〔〕", "［］", "｛｝", "“”", "‘’",
            "〝〟", "()", "[]", "{}",
        ];
        for pair in pairs {
            let mut chars = pair.chars();
            let (open, close) = (chars.next().unwrap(), chars.next().unwrap());
            let range = format!("{open}中{close}");
            assert_eq!(
                brackets(&format!("前{range}後")),
                [(range.as_str(), pair.to_owned())]
            );
            assert_eq!(brackets(pair), [(pair, pair.to_owned())]);
        }
    }

    #[test]
    fn nested_and_repeated_pairs_are_all_found() {
        assert_eq!(
            brackets("「あ『い』（う）」「え」"),
            [
                ("『い』", "『』".to_owned()),
                ("（う）", "（）".to_owned()),
                ("「あ『い』（う）」", "「」".to_owned()),
                ("「え」", "「」".to_owned()),
            ]
        );
        assert_eq!(ranges("「「あ」い」"), ["「あ」", "「「あ」い」"]);
    }

    #[test]
    fn crossing_pairs_keep_only_the_one_closed_first() {
        assert_eq!(ranges("「『」』"), ["「『」"]);
        assert_eq!(ranges("（「『」』）"), ["「『」", "（「『」』）"]);
        assert_eq!(ranges("「『」『』』"), ["「『」", "『』"]);
    }

    #[test]
    fn brackets_without_a_partner_are_skipped() {
        assert_eq!(ranges("」あ「い』う」え「"), ["「い』う」"]);
        assert_eq!(ranges("「あ「い」"), ["「い」"]);
        assert_eq!(ranges("「（」"), ["「（」"]);
        assert_eq!(ranges("括弧なし"), [""; 0]);
        assert_eq!(ranges(""), [""; 0]);
    }

    #[test]
    fn fullwidth_halfwidth_and_corner_forms_are_different_brackets() {
        assert_eq!(ranges("（あ)"), [""; 0]);
        assert_eq!(ranges("[あ］"), [""; 0]);
        assert_eq!(ranges("(あ）い)"), ["(あ）い)"]);
        assert_eq!(ranges("｢あ｣「い｣"), [""; 0]);
    }

    #[test]
    fn brackets_with_a_combining_mark_are_other_characters() {
        assert_eq!(ranges("「\u{301}あ」"), [""; 0]);
        assert_eq!(ranges("「あ」\u{FE00}い」"), ["「あ」\u{FE00}い」"]);
        assert_eq!(ranges("「か\u{3099}」"), ["「か\u{3099}」"]);
    }

    #[test]
    fn long_paragraphs_skewed_to_one_half_of_a_pair_are_paired() {
        const COUNT: usize = 100_000;
        let opens = "「".repeat(COUNT);
        let unmatched = format!("{opens}{}", "』".repeat(COUNT));
        assert_eq!(ranges(&unmatched), [""; 0]);
        assert_eq!(ranges(&format!("{unmatched}」")).len(), 1);
        let discarded = format!("（{opens}）{}", "」".repeat(COUNT));
        assert_eq!(ranges(&discarded), [format!("（{opens}）")]);
        let nested = format!("{opens}{}", "」".repeat(COUNT));
        assert_eq!(ranges(&nested).len(), COUNT);
    }

    #[test]
    fn body_block_covers_each_block_and_is_empty_without_text() {
        let document = document("# 題\n\n　「明日」か\u{3099}\n\n---\n\n> 引用\n");
        let mut kinds = Vec::new();
        for at in document.blocks() {
            assert_eq!(at.file, FileId(0));
            let block = document.block(at);
            let text = block.text.as_ref().map_or("", |text| text.as_str());
            let found = body_block(&document, at, &UnitText::new(text));
            let [found] = found.try_into().ok().expect("1つのブロックに1つ");
            assert_eq!((found.range.start, found.range.end), (0, text.len()));
            assert_eq!(found.info, []);
            kinds.push((&block.kind, text));
        }
        assert!(kinds.contains(&(&BlockKind::Paragraph, "　「明日」か\u{3099}")));
        assert!(kinds.contains(&(&BlockKind::BlockQuote, "")));
        assert!(kinds.contains(&(&BlockKind::SceneBreak, "")), "{kinds:?}");
    }
}
