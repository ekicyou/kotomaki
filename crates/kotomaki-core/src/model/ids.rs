//! 固定ID の表と参照：文書の中の ID を書いた箇所と、参照が指す ID の状態、重なった ID の代わりの候補。

use std::collections::BTreeMap;

use super::document::blocks;
use super::{BlockKind, BlockRef, InlineKind, ParsedFile, SourceSpan};

/// 固定ID の表。ID は書いたとおりの文字列で比べ、大文字と小文字を区別し、正規化しない。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdTable {
    sites: BTreeMap<String, Vec<IdSite>>,
}

impl IdTable {
    pub(super) fn new(sites: Vec<(String, IdSite)>) -> Self {
        let mut table = Self::default();
        for (id, site) in sites {
            table.sites.entry(id).or_default().push(site);
        }
        table
    }

    /// その ID を書いた箇所を文書の順に返す。無ければ空。
    pub fn get(&self, id: &str) -> &[IdSite] {
        self.sites.get(id).map_or(&[], Vec::as_slice)
    }

    /// ID と、それを書いた箇所の組を、ID の符号位置の順に返す。
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[IdSite])> + '_ {
        self.sites
            .iter()
            .map(|(id, sites)| (id.as_str(), sites.as_slice()))
    }

    /// 元の ID の末尾に `-2` から順に番号を付け、文書で使われていないものを順に返す。終わりはない。
    ///
    /// 重なった箇所のそれぞれに候補を出すときは、1つの列から順に取り出す。別の ID から作った候補とは重ならない。
    pub fn unused_ids<'a>(&'a self, id: &'a str) -> impl Iterator<Item = String> + 'a {
        numbered(id).filter(|candidate| !self.sites.contains_key(candidate))
    }
}

/// 固定ID を書いた箇所。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdSite {
    /// ID のあるブロック。
    pub at: BlockRef,
    /// ID を持つもの。
    pub owner: IdOwner,
    /// ソースの範囲。見出しと図では ID の文字の範囲、アンカーでは波括弧の全体の範囲。
    pub source: SourceSpan,
}

/// 固定ID を持つもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdOwner {
    /// 見出し。
    Heading,
    /// 明示したアンカー。
    Anchor,
    /// 図。
    Figure,
}

/// 文書の中の ID を指す参照と、その ID の状態。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    /// 参照のあるブロック。
    pub at: BlockRef,
    /// そのブロックの論理テキストの `inlines` の中での番号。
    pub inline: usize,
    /// 指す ID。
    pub id: String,
    /// 指す ID の状態。
    pub state: ReferenceState,
}

/// 参照が指す ID の状態。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReferenceState {
    /// ID を書いた箇所が1つある。
    Resolved,
    /// ID が文書に無い。
    Missing,
    /// ID を書いた箇所が2つ以上ある。
    Ambiguous,
}

/// 固定ID を文書の順に集める。同じブロックの中では、ソースに書いた順に並べる。
pub(super) fn collect_sites(files: &[ParsedFile]) -> Vec<(String, IdSite)> {
    let mut sites: Vec<(String, IdSite)> = Vec::new();
    for (at, block) in blocks(files) {
        let first = sites.len();
        let mut push = |id: &str, owner, source| {
            sites.push((id.to_owned(), IdSite { at, owner, source }));
        };
        match &block.kind {
            BlockKind::Heading { id: Some(id), .. } => {
                push(&id.value, IdOwner::Heading, id.source);
            }
            BlockKind::Figure { id: Some(id), .. } => push(&id.value, IdOwner::Figure, id.source),
            _ => {}
        }
        for inline in block.text.iter().flat_map(|text| text.inlines()) {
            if let InlineKind::Anchor { id } = &inline.kind {
                push(id, IdOwner::Anchor, inline.source);
            }
        }
        sites[first..].sort_by_key(|(_, site)| site.source);
    }
    sites
}

/// 参照を文書の順に集め、指す ID の状態を求める。
pub(super) fn collect_references(files: &[ParsedFile], ids: &IdTable) -> Vec<Reference> {
    let mut references = Vec::new();
    for (at, block) in blocks(files) {
        let inlines = block.text.iter().flat_map(|text| text.inlines());
        for (inline, element) in inlines.enumerate() {
            if let InlineKind::Reference { id, .. } = &element.kind {
                references.push(Reference {
                    at,
                    inline,
                    id: id.clone(),
                    state: match ids.get(id) {
                        [] => ReferenceState::Missing,
                        [_] => ReferenceState::Resolved,
                        _ => ReferenceState::Ambiguous,
                    },
                });
            }
        }
    }
    references
}

/// 元の ID の末尾に `-2` から順に番号を付け、used に無い最初のものを返す。
///
/// 毎回 `-2` から調べ直す。1つの ID に多くの候補が要るときは [`IdTable::unused_ids`] を使う。
pub fn suggest_unused_id(id: &str, used: &dyn Fn(&str) -> bool) -> String {
    let mut candidates = numbered(id).skip_while(|candidate| used(candidate));
    candidates.next().expect("番号は尽きない")
}

fn numbered(id: &str) -> impl Iterator<Item = String> + '_ {
    (2_u64..).map(move |number| format!("{id}-{number}"))
}
