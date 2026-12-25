//! 読み込み：本文のソースを共通モデルにする。依存は 報告 → モデル → 読み込み の向きで、検査は参照しない。

mod blocks;
mod decode;
mod extensions;
mod figure;
mod front_matter;
mod inlines;
mod japanese;
mod novel;

use crate::model::{
    Block, BlockId, BlockKind, InlineKind, LinkDefinition, Metadata, ParsedFile, SourceSpan,
    SyntaxNote, SyntaxNoteKind,
};

/// 本文の読み方。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BodyProfile {
    /// 技術文書。Markdown の標準の規則で読む。
    #[default]
    Technical,
    /// 小説。1行を1段落として読む。
    Novel,
}

/// 本文を読むときの設定。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ReadOptions {
    /// 本文の読み方。
    pub profile: BodyProfile,
}

/// 本文のファイルの入力。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileInput<'a> {
    /// プロジェクトの根からの `/` 区切りの相対パス。
    pub path: &'a str,
    /// ファイルの中身。
    pub bytes: &'a [u8],
}

/// 1つの本文のファイルを読む。どのような内容でも結果を返す。
pub fn read_file(input: FileInput<'_>, options: &ReadOptions) -> ParsedFile {
    let decoded = match decode::decode(input.bytes) {
        Ok(decoded) => decoded,
        Err(failure) => {
            return ParsedFile {
                utf8_failure: Some(failure),
                ..Draft::default().finish(input.path, "")
            };
        }
    };
    let source = decoded.text;
    let novel = options.profile == BodyProfile::Novel;

    let mut draft = Draft::default();
    let start = front_matter::read(source, decoded.body_start, &mut draft);
    let events = blocks::read(source, start, &mut draft);
    inlines::read(input.path, source, events, &mut draft);
    if novel {
        novel::demote_dash_headings(source, &mut draft);
    }
    extensions::read(source, &mut draft);
    figure::read(source, &mut draft);
    if novel {
        novel::arrange(source, &mut draft);
    }
    let mut file = draft.finish(input.path, source);
    extensions::bind_footnotes(&mut file.blocks);
    file
}

/// 読み込みの段のあいだで渡す、ブロックの木の下書き。
///
/// 木は番号でつなぐ。深い入れ子でも再帰せずにたどれ、段がブロックを足す・外す・並べ替えるときは番号の列だけを直せばよい。
/// 根からたどれないブロックは、読んだ結果に入らない。
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    /// すべてのブロック。並び順に意味はない。
    blocks: Vec<DraftBlock>,
    /// 最上位のブロックの番号。書かれた順。
    roots: Vec<DraftId>,
    metadata: Option<Metadata>,
    link_definitions: Vec<LinkDefinition>,
}

/// 下書きのブロックの番号。[`Draft::blocks`] の添字で、読んだ結果の [`BlockId`] とは一致しない。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DraftId(usize);

/// 下書きのブロック。
#[derive(Clone, Debug, PartialEq)]
struct DraftBlock {
    kind: BlockKind,
    /// 記法の記号を含めたソースの範囲。
    source: SourceSpan,
    /// 直に入っているブロックの番号。書かれた順。
    children: Vec<DraftId>,
    /// 文字を持つブロックだけが持つ。
    text: Option<DraftText>,
    /// このブロックの中で見つけた所見。
    notes: Vec<SyntaxNote>,
}

/// 論理テキストを確定する前の文字。
#[derive(Clone, Debug, PartialEq)]
struct DraftText {
    /// 中身を書く場所の頭のソースの位置。
    origin: usize,
    /// 書かれた順の断片の列。
    fragments: Vec<Fragment>,
}

/// 断片：文字を持つブロックの中身を分けた1つ。
///
/// どの断片にも入らないソースの文字（強調の記号、続きの行の頭の `> ` と字下げなど）は、論理テキストに入らない。
#[derive(Clone, Debug, PartialEq)]
struct Fragment {
    /// ソースの範囲。入れ物の始めと終わりは、どちらも入れ物の全体の範囲を持つ。
    source: SourceSpan,
    kind: FragmentKind,
}

/// 断片の種類。
#[derive(Clone, Debug, PartialEq)]
#[expect(dead_code, reason = "インラインの読み取りがまだ作らない")]
enum FragmentKind {
    /// ソースと同じ文字。拡張の記法の記号として読むのは、この断片の文字だけとする。
    Verbatim,
    /// エスケープと文字参照。範囲は `\` や `&` を含み、値は置き換えた後の文字。
    Replaced(String),
    /// 行の区切り。範囲は改行と、強制改行にする行末の空白か `\`。
    Break { hard: bool },
    /// 中に文字を持たない要素。コード・画像・HTML のタグ・脚注の参照・アンカー。
    Atom(InlineKind),
    /// 入れ物の始め。
    Open(Container),
    /// 入れ物の終わり。範囲が同じ `Open` と組になる。片方を捨てるときは、もう片方も捨てる。
    /// 組どうしは、入れ子にならずに交わることがある。
    Close,
}

/// 文字を囲む入れ物。
#[derive(Clone, Debug, PartialEq)]
#[expect(dead_code, reason = "インラインの読み取りがまだ作らない")]
enum Container {
    /// リンク・参照・属性を付けた語。インライン要素にする。
    Inline(InlineKind),
    /// 強調・太字・打ち消し線。所見にする。
    Mark(SyntaxNoteKind),
}

impl Draft {
    /// ブロックを足して番号を返す。木に入れるには、番号を `roots` か親の `children` に入れる。
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "ブロックの読み取りがまだ呼ばない")
    )]
    fn add(&mut self, block: DraftBlock) -> DraftId {
        self.blocks.push(block);
        DraftId(self.blocks.len() - 1)
    }

    /// 論理テキストを確定し、木を前順にたどった順の1本の列にする。
    fn finish(self, path: &str, source: &str) -> ParsedFile {
        let mut drafts: Vec<_> = self.blocks.into_iter().map(Some).collect();
        let mut blocks: Vec<Block> = Vec::with_capacity(drafts.len());
        let mut roots = Vec::new();
        let mut notes = Vec::new();
        let mut rest: Vec<_> = self.roots.into_iter().rev().map(|id| (id, None)).collect();
        while let Some((DraftId(index), parent)) = rest.pop() {
            let draft = drafts[index]
                .take()
                .expect("a block has only one place in the tree");
            let id = BlockId(blocks.len() as u32);
            match parent {
                Some(BlockId(parent)) => blocks[parent as usize].children.push(id),
                None => roots.push(id),
            }
            notes.extend(draft.notes);
            blocks.push(Block {
                kind: draft.kind,
                source: draft.source,
                parent,
                children: Vec::with_capacity(draft.children.len()),
                text: draft
                    .text
                    .map(|text| inlines::build(source, text, &mut notes)),
            });
            rest.extend(
                draft
                    .children
                    .into_iter()
                    .rev()
                    .map(|child| (child, Some(id))),
            );
        }
        notes.sort_by_key(|note| note.source);
        ParsedFile {
            path: path.to_owned(),
            source_text: source.to_owned(),
            blocks,
            roots,
            metadata: self.metadata,
            link_definitions: self.link_definitions,
            notes,
            utf8_failure: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Utf8Failure;

    const PROFILES: [BodyProfile; 2] = [BodyProfile::Technical, BodyProfile::Novel];

    fn read(bytes: &[u8], profile: BodyProfile) -> ParsedFile {
        let input = FileInput {
            path: "本文/010.md",
            bytes,
        };
        read_file(input, &ReadOptions { profile })
    }

    fn block(kind: BlockKind, start: usize, end: usize) -> DraftBlock {
        DraftBlock {
            kind,
            source: SourceSpan { start, end },
            children: Vec::new(),
            text: None,
            notes: Vec::new(),
        }
    }

    fn note(kind: SyntaxNoteKind, start: usize, end: usize) -> SyntaxNote {
        SyntaxNote {
            kind,
            source: SourceSpan { start, end },
        }
    }

    #[test]
    fn reads_as_a_technical_document_by_default() {
        assert_eq!(ReadOptions::default().profile, BodyProfile::Technical);
    }

    #[test]
    fn returns_no_blocks_and_no_notes_for_empty_and_blank_files() {
        for profile in PROFILES {
            for text in [
                "",
                "\n",
                "\n\n\n",
                "\r\n\r\n",
                " \n\t\n",
                "\u{FEFF}",
                "\u{FEFF}\n\n",
            ] {
                let file = read(text.as_bytes(), profile);
                assert_eq!(file.path(), "本文/010.md");
                assert_eq!(file.source_text(), text);
                assert!(file.blocks().is_empty(), "{text:?}");
                assert!(file.roots().is_empty(), "{text:?}");
                assert!(file.notes().is_empty(), "{text:?}");
                assert!(file.link_definitions().is_empty(), "{text:?}");
                assert_eq!(file.metadata(), None);
                assert_eq!(file.utf8_failure(), None);
            }
        }
    }

    #[test]
    fn keeps_the_bom_in_the_source_text() {
        for profile in PROFILES {
            let file = read("\u{FEFF}本文。\n".as_bytes(), profile);
            assert_eq!(file.source_text(), "\u{FEFF}本文。\n");
            assert_eq!(file.utf8_failure(), None);
        }
    }

    #[test]
    fn returns_only_the_failure_position_for_a_file_cut_inside_a_character() {
        let whole = "# 題\n\n本文。";
        let bytes = &whole.as_bytes()[..whole.len() - 1];
        for profile in PROFILES {
            let file = read(bytes, profile);
            assert_eq!(file.path(), "本文/010.md");
            assert_eq!(
                file.utf8_failure(),
                Some(Utf8Failure {
                    valid_up_to: whole.len() - 3
                })
            );
            assert_eq!(file.source_text(), "");
            assert!(file.blocks().is_empty());
            assert!(file.roots().is_empty());
            assert!(file.notes().is_empty());
        }
    }

    #[test]
    fn numbers_blocks_in_written_order_whatever_order_they_were_added_in() {
        let mut draft = Draft::default();
        let last = draft.add(block(BlockKind::ThematicBreak, 20, 23));
        let inner = draft.add(DraftBlock {
            text: Some(DraftText {
                origin: 4,
                fragments: Vec::new(),
            }),
            ..block(BlockKind::Paragraph, 4, 8)
        });
        let detached = draft.add(block(BlockKind::Paragraph, 4, 8));
        let second = draft.add(block(BlockKind::Paragraph, 10, 14));
        let quote = draft.add(DraftBlock {
            children: vec![inner, second],
            ..block(BlockKind::BlockQuote, 2, 14)
        });
        draft.roots = vec![quote, last];
        assert_eq!(draft.blocks[detached.0].kind, BlockKind::Paragraph);

        let file = draft.finish("a.md", "source");
        assert_eq!((file.path(), file.source_text()), ("a.md", "source"));
        assert_eq!(file.roots(), [BlockId(0), BlockId(3)]);
        let shape: Vec<_> = file
            .blocks()
            .iter()
            .map(|block| {
                let children: Vec<_> = block.children.iter().map(|id| id.0).collect();
                let parent = block.parent.map(|id| id.0);
                (block.kind.name(), block.source.start, parent, children)
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("block-quote", 2, None, vec![1, 2]),
                ("paragraph", 4, Some(0), vec![]),
                ("paragraph", 10, Some(0), vec![]),
                ("thematic-break", 20, None, vec![]),
            ]
        );
        let texts: Vec<_> = file.blocks().iter().map(|b| b.text.is_some()).collect();
        assert_eq!(texts, [false, true, false, false]);
    }

    #[test]
    fn lists_notes_in_source_order_and_leaves_out_those_of_detached_blocks() {
        let mut draft = Draft::default();
        let child = draft.add(DraftBlock {
            notes: vec![note(SyntaxNoteKind::Strong, 5, 9)],
            ..block(BlockKind::Paragraph, 2, 9)
        });
        let parent = draft.add(DraftBlock {
            children: vec![child],
            notes: vec![
                note(SyntaxNoteKind::ClassSpec, 12, 14),
                note(SyntaxNoteKind::Emphasis, 2, 4),
            ],
            ..block(BlockKind::BlockQuote, 0, 14)
        });
        draft.add(DraftBlock {
            notes: vec![note(SyntaxNoteKind::SetextHeading, 1, 3)],
            ..block(BlockKind::Paragraph, 1, 3)
        });
        draft.roots = vec![parent];
        let file = draft.finish("a.md", "");
        let starts: Vec<_> = file.notes().iter().map(|note| note.source.start).collect();
        assert_eq!(starts, [2, 5, 12]);
    }

    #[test]
    fn finishes_a_very_deep_tree() {
        const DEPTH: usize = 300_000;
        let mut draft = Draft::default();
        for depth in 0..DEPTH {
            let children = if depth == 0 {
                Vec::new()
            } else {
                vec![DraftId(depth - 1)]
            };
            draft.add(DraftBlock {
                children,
                ..block(BlockKind::BlockQuote, 0, 1)
            });
        }
        draft.roots = vec![DraftId(DEPTH - 1)];
        let file = draft.finish("a.md", ">");
        assert_eq!(file.blocks().len(), DEPTH);
        assert_eq!(
            file.blocks()[DEPTH - 1].parent,
            Some(BlockId(DEPTH as u32 - 2))
        );
    }
}
