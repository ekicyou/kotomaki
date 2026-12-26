//! 文書の検査：すべてのファイルを合わせて判定できる問題（ID の重複、参照切れ、語の宣言の食い違い）を報告にする。

use std::collections::{BTreeMap, BTreeSet};

use super::{ATTRIBUTE_CONFLICT, DUPLICATE_ID, Rule, Target, UNRESOLVED_REFERENCE};
use crate::model::{
    Attribute, BlockRef, CODE_PLACEHOLDER, Document, FileId, Inline, InlineKind, LogicalText,
    ReferenceState, SourceSpan, TextSpan,
};
use crate::report::{Related, Report, TextRange};

const MAX_RELATED: usize = 20;
const MAX_SHOWN_CHARS: usize = 20;

/// 見つけた問題をすべて、報告するファイルと組にして返す。並び順は決めない。targets は、文書のファイルと同じ順に並べる。
pub(super) fn check(document: &Document, targets: &[Target<'_>]) -> Vec<(FileId, Report)> {
    let mut reports = duplicate_ids(document, targets);
    reports.extend(unresolved_references(document, targets));
    reports.extend(attribute_conflicts(document, targets));
    reports
}

/// 文書の中の1か所。行と列を求めるのは重いので、1か所につき1回だけにする。
struct Place<'a> {
    file: FileId,
    target: &'a Target<'a>,
    range: TextRange,
}

impl<'a> Place<'a> {
    fn new(targets: &'a [Target<'a>], file: FileId, source: SourceSpan) -> Self {
        let target = &targets[file.0 as usize];
        let range = target.lines.range(source.start..source.end);
        Self {
            file,
            target,
            range,
        }
    }

    fn report(&self, rule: Rule, message: String) -> Report {
        self.target.report(rule, message).with_range(self.range)
    }

    fn related(&self, message: &str) -> Related {
        Related {
            path: self.target.path.clone(),
            message: message.to_owned(),
            range: Some(self.range),
        }
    }
}

fn duplicate_ids(document: &Document, targets: &[Target<'_>]) -> Vec<(FileId, Report)> {
    let mut reports = Vec::new();
    for (id, sites) in document.ids().iter().filter(|(_, sites)| sites.len() > 1) {
        let places: Vec<_> = sites
            .iter()
            .map(|site| Place::new(targets, site.at.file, site.source))
            .collect();
        let mut unused = document.ids().unused_ids(id);
        for (at, place) in places.iter().enumerate() {
            let message = format!("固定ID「{id}」が、文書の中で重なっています");
            let mut report = if at == 0 {
                place.report(DUPLICATE_ID, message)
            } else {
                let suggestion = unused.next().expect("候補は尽きない");
                let message = format!("{message}。代わりに「{suggestion}」を使えます");
                place
                    .report(DUPLICATE_ID, message)
                    .with_data("suggestion", suggestion.into())
            };
            let others = places.iter().enumerate().filter(|(other, _)| *other != at);
            for (_, other) in others.take(MAX_RELATED) {
                report = report.with_related(other.related("同じ固定ID を書いた箇所"));
            }
            reports.push((place.file, report));
        }
    }
    reports
}

fn unresolved_references(document: &Document, targets: &[Target<'_>]) -> Vec<(FileId, Report)> {
    let missing = document
        .references()
        .iter()
        .filter(|reference| reference.state == ReferenceState::Missing);
    missing
        .map(|reference| {
            let (_, inline) = inline_at(document, reference.at, reference.inline);
            let message = format!(
                "参照が指す固定ID「{}」が、文書の中にありません",
                reference.id
            );
            let place = Place::new(targets, reference.at.file, inline.source);
            (place.file, place.report(UNRESOLVED_REFERENCE, message))
        })
        .collect()
}

/// 食い違いを調べる語の宣言。
struct Declaration<'a> {
    file: FileId,
    source: SourceSpan,
    word: &'a str,
    key: WordKey,
    entries: &'a [Attribute],
}

/// 宣言ごとに、食い違う属性の名前と、その属性を持つ同じ語の宣言の番号の列を集めて、1件の報告にする。
fn attribute_conflicts(document: &Document, targets: &[Target<'_>]) -> Vec<(FileId, Report)> {
    let declarations = comparable_declarations(document);
    let mut groups: BTreeMap<(WordKey, &str), Vec<(usize, &str)>> = BTreeMap::new();
    for (at, declaration) in declarations.iter().enumerate() {
        for entry in declaration.entries {
            let group = groups.entry((declaration.key, &entry.name)).or_default();
            group.push((at, &entry.value));
        }
    }
    groups.retain(|_, group| group.iter().any(|(_, value)| *value != group[0].1));

    let places: BTreeMap<usize, Place<'_>> = groups
        .values()
        .flatten()
        .map(|&(at, _)| at)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|at| {
            let declaration = &declarations[at];
            let place = Place::new(targets, declaration.file, declaration.source);
            (at, place)
        })
        .collect();
    let mut reports = Vec::new();
    for (&at, place) in &places {
        let declaration = &declarations[at];
        let mut names = String::new();
        let mut others = BTreeSet::new();
        for entry in declaration.entries {
            let Some(group) = groups.get(&(declaration.key, entry.name.as_str())) else {
                continue;
            };
            names.push_str(&format!("「{}」", entry.name));
            let group = group.iter().map(|&(other, _)| other);
            others.extend(group.filter(|other| *other != at).take(MAX_RELATED));
        }
        let word = shown(declaration.word);
        let message = format!("語「{word}」の属性{names}の値が、宣言によって違います");
        let mut report = place.report(ATTRIBUTE_CONFLICT, message);
        for other in others.iter().take(MAX_RELATED) {
            report = report.with_related(places[other].related("同じ語の宣言"));
        }
        reports.push((place.file, report));
    }
    reports
}

/// 語の宣言を文書の順に返す。空の語と、コードを置き換えた記号を含む語は、違うものが同じ語に見えるので除く。
fn comparable_declarations(document: &Document) -> Vec<Declaration<'_>> {
    let mut found = Vec::new();
    for in_block in document.word_declarations().chunk_by(|a, b| a.at == b.at) {
        let mut keys = None;
        for declaration in in_block {
            let (text, inline) = inline_at(document, declaration.at, declaration.inline);
            let InlineKind::Attributes { entries, .. } = &inline.kind else {
                unreachable!("語の宣言は属性の要素を指す");
            };
            let keys = keys.get_or_insert_with(|| WordKeys::new(text.as_str()));
            if let Some(key) = keys.get(inline.range) {
                found.push(Declaration {
                    file: declaration.at.file,
                    source: inline.source,
                    word: &text.as_str()[inline.range.start..inline.range.end],
                    key,
                    entries,
                });
            }
        }
    }
    found
}

fn inline_at(document: &Document, at: BlockRef, inline: usize) -> (&LogicalText, &Inline) {
    let text = document.block(at).text.as_ref();
    let text = text.expect("インライン要素のあるブロックは論理テキストを持つ");
    (text, &text.inlines()[inline])
}

/// 報告の文に出す語。長い語は途中で切り、改行は空白にして、文を1行に収める。
fn shown(word: &str) -> String {
    let mut chars = word.chars();
    let start = chars.by_ref().take(MAX_SHOWN_CHARS);
    let mut shown: String = start
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        shown.push('…');
    }
    shown
}

/// 語を見分ける鍵：バイト数と、底の違う2つのハッシュ値。
///
/// 入れ子の宣言では、語の長さの合計がファイルの長さの2乗になりうるので、語そのものは比べない。
/// 違う語の鍵が重なる見込みは約 2^-80 で、無視する。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct WordKey {
    length: usize,
    hashes: [u64; 2],
}

const MODULUS: u64 = (1 << 61) - 1;
const BASES: [u64; 2] = [0x0A3C_59D1_7E42_B86F, 0x15E9_0B67_C3D8_2A41];

/// 1つの論理テキストの、どの範囲の鍵も、範囲の長さによらず速く求める表。
struct WordKeys {
    /// 先頭から各位置までのハッシュ値。
    prefixes: Vec<[u64; 2]>,
    /// コードを置き換えた記号の位置。
    codes: Vec<usize>,
}

impl WordKeys {
    fn new(text: &str) -> Self {
        let mut prefixes = Vec::with_capacity(text.len() + 1);
        let mut hashes = [0; 2];
        prefixes.push(hashes);
        for byte in text.bytes() {
            for (hash, base) in hashes.iter_mut().zip(BASES) {
                *hash = (multiply(*hash, base) + u64::from(byte)) % MODULUS;
            }
            prefixes.push(hashes);
        }
        let codes = text.match_indices(CODE_PLACEHOLDER);
        Self {
            prefixes,
            codes: codes.map(|(at, _)| at).collect(),
        }
    }

    /// 空の範囲と、コードを置き換えた記号を含む範囲では `None`。
    fn get(&self, range: TextSpan) -> Option<WordKey> {
        let code = self.codes.partition_point(|at| *at < range.start);
        let has_code = self.codes.get(code).is_some_and(|at| *at < range.end);
        if range.start == range.end || has_code {
            return None;
        }
        let length = range.end - range.start;
        let (before, whole) = (self.prefixes[range.start], self.prefixes[range.end]);
        Some(WordKey {
            length,
            hashes: std::array::from_fn(|at| {
                let shifted = multiply(before[at], power(BASES[at], length));
                (whole[at] + MODULUS - shifted) % MODULUS
            }),
        })
    }
}

fn multiply(a: u64, b: u64) -> u64 {
    (u128::from(a) * u128::from(b) % u128::from(MODULUS)) as u64
}

fn power(mut base: u64, mut exponent: usize) -> u64 {
    let mut result = 1;
    while exponent > 0 {
        if exponent % 2 == 1 {
            result = multiply(result, base);
        }
        base = multiply(base, base);
        exponent /= 2;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_keys_are_equal_only_for_equal_words() {
        let text = "\0\0甲乙甲乙ab\u{FFFC}甲乙a\0abba";
        let keys = WordKeys::new(text);
        let bounds: Vec<_> = (0..=text.len())
            .filter(|at| text.is_char_boundary(*at))
            .collect();
        let mut words = Vec::new();
        for &start in &bounds {
            for &end in bounds.iter().filter(|end| **end >= start) {
                let word = &text[start..end];
                let key = keys.get(TextSpan { start, end });
                let comparable = !word.is_empty() && !word.contains(CODE_PLACEHOLDER);
                assert_eq!(key.is_some(), comparable, "{word:?}");
                words.extend(key.map(|key| (word, key)));
            }
        }
        for (word, key) in &words {
            for (other, other_key) in &words {
                assert_eq!(word == other, key == other_key, "{word:?} {other:?}");
            }
        }
    }
}
