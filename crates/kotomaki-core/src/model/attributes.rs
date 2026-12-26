//! 語の宣言の一覧：文書の中の同じ語すべてに効かせる属性を、本文から集める。

use super::document::blocks;
use super::{AttributeScope, BlockRef, InlineKind, ParsedFile};

/// 語の宣言。
///
/// 語は [`Document::declared_word`](super::Document::declared_word) で引く。属性とソースの範囲は、`at` のブロックの論理テキストの `inlines` から、`inline` の番号で引く。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordDeclaration {
    /// 宣言のあるブロック。
    pub at: BlockRef,
    /// そのブロックの論理テキストの `inlines` の中での番号。
    pub inline: usize,
}

/// 語の宣言を文書の順に集める。
pub(super) fn collect_word_declarations(files: &[ParsedFile]) -> Vec<WordDeclaration> {
    let mut declarations = Vec::new();
    for (at, block) in blocks(files) {
        let Some(text) = &block.text else {
            continue;
        };
        for (inline, element) in text.inlines().iter().enumerate() {
            if let InlineKind::Attributes {
                scope: AttributeScope::Word,
                ..
            } = element.kind
            {
                declarations.push(WordDeclaration { at, inline });
            }
        }
    }
    declarations
}
