//! 始まりの候補と終わりの集合を求め、最も左で最も長い一致を決める。

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::iter;
use std::mem;

use crate::model::{Name, Repeat};
use crate::normalize::{Folds, Stream};
use crate::overlay::EntryId;

use super::literals::StreamKey;
use super::pattern::{Leaf, Node, ReferenceId};
use super::positions::{PositionSet, run_ends_from, run_starts};
use super::regex::Regex;

/// 1文字の番号で表した範囲の、始まりと終わり。
pub(super) type Span = (u32, u32);

/// 1つの定義の木を1つのブロックに当てはめるための材料。範囲の一覧は、始まり、終わりの昇順に並べる。
#[derive(Clone, Copy)]
pub(super) struct Search<'a> {
    /// 本文の1文字の数。
    pub len: u32,
    /// `Parts::regexes`。
    pub regexes: &'a [Regex],
    /// 本文の流れ。
    pub streams: &'a HashMap<StreamKey, Stream>,
    /// 定義の `fold`。
    pub folds: Folds,
    /// 本文の `Literals::scan` の結果。
    pub texts: &'a [Vec<Span>],
    /// 文字クラスごとの、当たる1文字の番号。
    pub classes: &'a HashMap<EntryId, PositionSet>,
    /// `ReferenceId` ごとの、一致させる領域の範囲。空の範囲は、文字のないブロックだけにある。
    pub references: &'a [Cow<'a, [Span]>],
}

/// 1つの一致の中の、範囲を持つラベル。
#[derive(Debug)]
pub(super) struct Label<'n> {
    pub label: &'n Name,
    pub span: Span,
    /// 部品の中の参照が一致した領域。前から順。
    pub used: Vec<Used>,
}

/// 参照が一致した領域。
#[derive(Clone, Copy, Debug)]
pub(super) enum Used {
    /// `Search::references` の中の、参照の `at` 番目の領域。
    Region { reference: ReferenceId, at: usize },
    /// 組み込みの文字クラスの、`at` 番目の1文字。
    Unit { class: EntryId, at: u32 },
}

/// 1つの参照だけで一致の全体を覆える領域。すべての枝から集める。
pub(super) struct SameRanges<'a> {
    /// 範囲の昇順に並ぶ。
    regions: Vec<SameRange>,
    /// 繰り返しの付いていない、組み込みの文字クラスの参照。
    classes: Vec<&'a PositionSet>,
}

/// 1つの参照だけで一致の全体を覆う領域。
#[derive(Debug)]
pub(super) struct SameRange {
    span: Span,
    pub reference: ReferenceId,
    /// `Search::references` の中の、参照の何番目の領域か。
    pub at: usize,
    repeated: bool,
}

impl SameRanges<'_> {
    /// 一致と範囲の等しい領域。同じ領域が、別の参照として2回以上入ることがある。組み込みの文字クラスは入れない。
    pub fn regions(&self, span: Span) -> &[SameRange] {
        let first = self.regions.partition_point(|region| region.span < span);
        let same = &self.regions[first..];
        &same[..same.partition_point(|region| region.span == span)]
    }

    /// 繰り返しの付いていない参照の領域に、一致と範囲の等しいものがあるか。組み込みの文字クラスの1文字も数える。
    pub fn has_unrepeated(&self, span: Span) -> bool {
        let (start, end) = span;
        self.regions(span).iter().any(|region| !region.repeated)
            || end == start + 1 && self.classes.iter().any(|units| units.contains(start))
    }
}

/// 照合の木に、このブロックでの範囲の一覧と文字の集合を結び付けたもの。
enum Part<'a> {
    /// すべての枝の範囲。始まり、終わりの昇順に並ぶ。
    Spans(Cow<'a, [Span]>),
    Regex {
        regex: &'a Regex,
        stream: &'a Stream,
        starts: PositionSet,
    },
    Class {
        units: &'a PositionSet,
        repeat: Repeat,
    },
    /// 部品ごとの、その部品から最後の部品までが一致しうる始まりと、部品。
    Sequence(Vec<(PositionSet, Part<'a>)>),
    Choice(Vec<Part<'a>>),
    /// 空の範囲に一致しうる部品では、最小の回数を 0 にしてある。
    Repeat {
        part: Box<Part<'a>>,
        repeat: Repeat,
    },
    /// 繰り返しの入れ子。
    Nested {
        relation: Relation,
        /// 繰り返す部品。一致を部品に分けるときだけ持つ。
        part: Option<Box<Part<'a>>>,
    },
}

/// 部品1つが一致しうる、すべての範囲。
#[derive(Clone, PartialEq)]
struct Relation {
    /// どの位置でも、空の範囲に一致しうるか。
    empty: bool,
    /// 始まりごとの、空でない範囲の終わり。
    ends: Vec<Ends>,
}

/// 1つの始まりから進める終わりの集合。始まりから最も後ろの終わりまでのビットだけを持つ。
// 本文の長さの `PositionSet` を始まりごとに作ると、短い一致しかない長い本文でも、メモリが長さの2乗になる。
#[derive(Clone, PartialEq)]
struct Ends {
    /// 始まりが入る語の番号。
    first: usize,
    words: Vec<u64>,
}

impl Ends {
    fn new(start: u32) -> Self {
        Self {
            first: start as usize / 64,
            words: Vec::new(),
        }
    }

    fn insert(&mut self, end: u32) {
        let at = end as usize / 64 - self.first;
        if at >= self.words.len() {
            self.words.resize(at + 1, 0);
        }
        self.words[at] |= 1 << (end % 64);
    }

    /// `first` から `last` までの終わりをすべて足す。
    fn insert_run(&mut self, first: u32, last: u32) {
        self.insert(last);
        for at in first / 64..=last / 64 {
            let from = first.max(at * 64) % 64;
            let to = last.min(at * 64 + 63) % 64;
            self.words[at as usize - self.first] |= u64::MAX << from & u64::MAX >> (63 - to);
        }
    }

    fn take_first(&mut self) -> Option<u32> {
        let at = self.words.iter().position(|&word| word != 0)?;
        let bit = self.words[at].trailing_zeros();
        self.words[at] &= self.words[at] - 1;
        Some((self.first + at) as u32 * 64 + bit)
    }

    /// 同じ始まりか、後ろの始まりの終わりをすべて足す。
    fn add(&mut self, later: &Self) {
        if later.words.is_empty() {
            return;
        }
        let skip = later.first - self.first;
        if self.words.len() < skip + later.words.len() {
            self.words.resize(skip + later.words.len(), 0);
        }
        for (word, later) in self.words[skip..].iter_mut().zip(&later.words) {
            *word |= later;
        }
    }

    fn remove(&mut self, later: &Self) {
        let words = self.words.iter_mut().skip(later.first - self.first);
        for (word, later) in words.zip(&later.words) {
            *word &= !later;
        }
    }

    fn contains_all(&self, later: &Self) -> bool {
        let skip = later.first - self.first;
        let mut words = self.words.iter().skip(skip).zip(&later.words);
        skip + later.words.len() <= self.words.len()
            && words.all(|(word, later)| later & !word == 0)
    }

    fn meets(&self, later: &Self) -> bool {
        let words = self.words.iter().skip(later.first - self.first);
        words
            .zip(&later.words)
            .any(|(word, later)| word & later != 0)
    }
}

impl Relation {
    /// どこにも一致しないもの。
    fn new(len: u32) -> Self {
        Self {
            empty: false,
            ends: (0..=len).map(Ends::new).collect(),
        }
    }

    fn len(&self) -> u32 {
        self.ends.len() as u32 - 1
    }

    /// 空でない範囲をすべて足す。
    fn add(&mut self, other: &Self) {
        for (ends, more) in self.ends.iter_mut().zip(&other.ends) {
            ends.add(more);
        }
    }

    /// この部品と `next` を並べた部品に一致する範囲。
    fn then(&self, next: &Self) -> Self {
        let mut joined = Self::new(self.len());
        joined.empty = self.empty && next.empty;
        if next.ends.iter().any(|ends| !ends.words.is_empty()) {
            for start in (0..self.ends.len()).rev() {
                let middles = &self.ends[start];
                if middles.words.is_empty() {
                    continue;
                }
                let mut ends = Ends::new(start as u32);
                let mut rest = middles.clone();
                while let Some(middle) = rest.take_first() {
                    let middle = middle as usize;
                    ends.add(&next.ends[middle]);
                    // `middle` から進める所がどれも `middles` にあれば、その先は後ろから求めたときにまとめてある。
                    let covered = &self.ends[middle];
                    if middles.contains_all(covered) {
                        ends.add(&joined.ends[middle]);
                        rest.remove(covered);
                    }
                }
                joined.ends[start] = ends;
            }
        }
        if self.empty {
            joined.add(next);
        }
        if next.empty {
            joined.add(self);
        }
        joined
    }

    /// この部品か `other` に一致する範囲。
    fn or(mut self, other: &Self) -> Self {
        self.empty |= other.empty;
        self.add(other);
        self
    }

    /// 部品を `repeat` の回数だけ並べた部品に一致する範囲。
    fn repeated(mut self, repeat: Repeat) -> Self {
        let min = if self.empty { 0 } else { repeat.min };
        if min > self.len() {
            return Self::new(self.len());
        }
        self.empty = false;
        match repeat.max.map(|max| max - min) {
            Some(more) if more < self.len() => {
                let exact = self.times(min);
                self.empty = true;
                exact.then(&self.times(more))
            }
            // 1回に1文字以上進むので、本文の長さだけ並べられれば、上限がないのと同じになる。
            _ => {
                let before = (min > 1).then(|| self.times(min - 1));
                self.close();
                self.empty = min == 0;
                match before {
                    Some(before) => before.then(&self),
                    None => self,
                }
            }
        }
    }

    /// ちょうど `count` 回並べた部品に一致する範囲。並べる数を2倍ずつ増やして求める。
    fn times(&self, mut count: u32) -> Self {
        let mut found = Self::new(self.len());
        found.empty = true;
        let mut doubled = Cow::Borrowed(self);
        while count > 0 {
            if count % 2 == 1 {
                found = found.then(&doubled);
            }
            count /= 2;
            if count > 0 {
                let twice = doubled.then(&doubled);
                if twice == *doubled {
                    // これより多く並べても変わらない。
                    return found.then(&twice);
                }
                doubled = Cow::Owned(twice);
            }
        }
        found
    }

    /// 終わりを、1回以上並べたときの終わりに置き換える。
    fn close(&mut self) {
        for start in (0..self.ends.len()).rev() {
            let mut ends = mem::replace(&mut self.ends[start], Ends::new(start as u32));
            let mut rest = ends.clone();
            while let Some(middle) = rest.take_first() {
                // 足した位置から先は、もう `more` に入っている。
                let more = &self.ends[middle as usize];
                ends.add(more);
                rest.remove(more);
            }
            self.ends[start] = ends;
        }
    }
}

impl<'a> Search<'a> {
    /// 最も左で最も長い一致を、前の一致の終わりから順に探してすべて返す。
    ///
    /// 空の範囲は、文字のない本文で、範囲の等しい領域があるときだけ一致とする。
    pub fn matches(&self, node: &Node) -> Vec<Span> {
        let mut found = Vec::new();
        if !self.can_match(node) {
            return found;
        }
        let part = self.part(node, false);
        let mut from = 0;
        for start in self.starts(&part, &PositionSet::full(self.len)).iter() {
            if start >= from
                && let Some(end) = self.longest(&part, start)
                && (end > start || self.len == 0 && !self.same_ranges(node).regions.is_empty())
            {
                found.push((start, end));
                from = end;
            }
        }
        found
    }

    /// `node` の一致ごとに、部品への分け方を1つに決め、範囲を持つラベルを、書いた順に返す。
    pub fn labels<'n>(&self, node: &'n Node, matches: &[Span]) -> Vec<Vec<Label<'n>>> {
        if matches.is_empty() || !has_result(node, false) {
            return matches.iter().map(|_| Vec::new()).collect();
        }
        let part = self.part(node, true);
        let labels = matches.iter().map(|&span| {
            let mut divided = Divided::default();
            self.divide(node, &part, span, false, &mut divided);
            divided.labels
        });
        labels.collect()
    }

    /// `node` の一致の全体を、1つの参照だけで覆える領域。
    pub fn same_ranges(&self, node: &Node) -> SameRanges<'a> {
        let mut found = SameRanges {
            regions: Vec::new(),
            classes: Vec::new(),
        };
        self.add_same_ranges(node, false, &mut found);
        let key = |region: &SameRange| (region.span, region.reference.0, region.at);
        found.regions.sort_unstable_by_key(key);
        found
    }

    fn add_same_ranges(&self, node: &Node, repeated: bool, found: &mut SameRanges<'a>) {
        match node {
            Node::Spans(leaves) => {
                for &leaf in leaves {
                    let Leaf::Reference(reference) = leaf else {
                        continue;
                    };
                    let spans = self.spans(leaf).iter().enumerate();
                    found.regions.extend(spans.map(|(at, &span)| SameRange {
                        span,
                        reference,
                        at,
                        repeated,
                    }));
                }
            }
            Node::Regex(_) => {}
            Node::Class { class, repeat } => {
                if !repeated && *repeat == ONCE {
                    found.classes.push(&self.classes[class]);
                }
            }
            Node::Sequence(nodes) => {
                let mut filled = nodes.iter().filter(|node| !self.matches_empty(node));
                match (filled.next(), filled.next()) {
                    (None, _) => {
                        for node in nodes {
                            self.add_same_ranges(node, repeated, found);
                        }
                    }
                    (Some(node), None) => self.add_same_ranges(node, repeated, found),
                    (Some(_), Some(_)) => {}
                }
            }
            Node::Choice(nodes) => {
                for node in nodes {
                    self.add_same_ranges(node, repeated, found);
                }
            }
            Node::Repeat { node, repeat, .. } => {
                if repeat.max != Some(0) && (repeat.min <= 1 || self.matches_empty(node)) {
                    self.add_same_ranges(node, true, found);
                }
            }
            Node::Labelled { node, .. } => self.add_same_ranges(node, repeated, found),
        }
    }

    /// 範囲が `span` の部品を分け、ラベルと、ラベルの中の参照の領域を `found` に足す。
    fn divide<'n>(
        &self,
        node: &'n Node,
        part: &Part,
        span: Span,
        in_label: bool,
        found: &mut Divided<'n>,
    ) {
        let (start, end) = span;
        if start == end || !has_result(node, in_label) {
            return;
        }
        match (node, part) {
            (Node::Labelled { label, node }, part) => {
                let first = found.used.len();
                self.divide(node, part, span, true, found);
                let used = found.used[first..].to_vec();
                found.labels.push(Label { label, span, used });
            }
            (Node::Spans(leaves), _) => {
                let mut places = leaves.iter().filter_map(|&leaf| {
                    let spans = self.spans(leaf);
                    let at = spans.partition_point(|other| *other < span);
                    (spans.get(at) == Some(&span)).then_some((leaf, at))
                });
                if let Some((Leaf::Reference(reference), at)) = places.next() {
                    found.used.push(Used::Region { reference, at });
                }
            }
            (&Node::Class { class, .. }, _) => {
                let units = (start..end).map(|at| Used::Unit { class, at });
                found.used.extend(units);
            }
            (Node::Sequence(nodes), Part::Sequence(parts)) => {
                let count = nodes.len() as u32;
                let cuts = self.cuts(|at| &parts[at].1, count, Some(count), span);
                for ((node, (_, part)), cut) in nodes.iter().zip(parts).zip(cuts.windows(2)) {
                    self.divide(node, part, (cut[0], cut[1]), in_label, found);
                }
            }
            (Node::Choice(nodes), Part::Choice(parts)) => {
                let mut branches = nodes.iter().zip(parts);
                let branch = branches
                    .find(|(_, part)| self.ends(part, &[start]).binary_search(&end).is_ok());
                let (node, part) = branch.expect("一致した範囲の枝がある");
                self.divide(node, part, span, in_label, found);
            }
            (
                Node::Repeat { node, repeat, .. },
                Part::Repeat { part, .. }
                | Part::Nested {
                    part: Some(part), ..
                },
            ) => {
                let min = if self.matches_empty(node) {
                    0
                } else {
                    repeat.min
                };
                // 1回に1文字以上進むので、範囲の長さ以上の上限は、ないのと同じになる。
                let max = repeat.max.filter(|&max| max < end - start);
                for cut in self.cuts(|_| part, min, max, span).windows(2) {
                    self.divide(node, part, (cut[0], cut[1]), in_label, found);
                }
            }
            _ => unreachable!("部品は木と同じ形をしている"),
        }
    }

    /// `min` 個以上、`max` 個以下の部品の並びで `span` を分けた、境の位置。前の部品から順に最も長くする。
    fn cuts<'p>(
        &self,
        part: impl Fn(usize) -> &'p Part<'p>,
        min: u32,
        max: Option<u32>,
        (start, end): Span,
    ) -> Vec<u32> {
        let mut cuts = vec![start];
        // 境ごとの、まだ試していない次の境。昇順に並ぶ。
        let mut rests: Vec<Vec<u32>> = Vec::new();
        // 同じ数の部品で同じ位置に来れば、先も同じになる。もう一度来るのは、前に終わりへ届かなかったときだけである。
        let mut tried = HashSet::new();
        loop {
            let at = cuts[cuts.len() - 1];
            let count = rests.len() as u32;
            if at == end && count >= min {
                return cuts;
            }
            let state = if max.is_some() { count } else { count.min(min) };
            let mut next = Vec::new();
            if max.is_none_or(|max| count < max) && tried.insert((state, at)) {
                next = self.ends(part(count as usize), &[at]);
                next.truncate(next.partition_point(|&next| next <= end));
            }
            rests.push(next);
            loop {
                let rest = rests.last_mut().expect("一致した範囲には、分け方がある");
                if let Some(next) = rest.pop() {
                    cuts.push(next);
                    break;
                }
                rests.pop();
                cuts.pop();
            }
        }
    }

    /// 条件の値の部品が一致しうる、空でないすべての範囲を、始まりごとに、終わりを昇順に並べて返す。
    pub fn all_ranges(&self, node: &Node) -> impl Iterator<Item = (u32, Vec<u32>)> {
        let part = self.can_match(node).then(|| self.part(node, false));
        part.into_iter().flat_map(move |part| {
            let starts = self.starts(&part, &PositionSet::full(self.len));
            let starts: Vec<u32> = starts.iter().collect();
            starts.into_iter().filter_map(move |start| {
                let mut ends = self.ends(&part, &[start]);
                ends.retain(|&end| end > start);
                (!ends.is_empty()).then_some((start, ends))
            })
        })
    }

    /// 欠かせない部品が、どれも本文にあるか。正規表現は走査しないと分からないので、あるとみなす。
    fn can_match(&self, node: &Node) -> bool {
        match node {
            Node::Spans(leaves) => leaves.iter().any(|&leaf| !self.spans(leaf).is_empty()),
            Node::Regex(_) => true,
            Node::Class { class, repeat } => repeat.min == 0 || !self.classes[class].is_empty(),
            Node::Sequence(nodes) => nodes.iter().all(|node| self.can_match(node)),
            Node::Choice(nodes) => nodes.iter().any(|node| self.can_match(node)),
            Node::Repeat { node, repeat, .. } => repeat.min == 0 || self.can_match(node),
            Node::Labelled { node, .. } => self.can_match(node),
        }
    }

    fn spans(&self, leaf: Leaf) -> &'a [Span] {
        match leaf {
            Leaf::Text(id) => &self.texts[id.0 as usize],
            Leaf::Reference(id) => &self.references[id.0 as usize],
        }
    }

    /// `keep` が真なら、入れ子の繰り返しにも、繰り返す部品を残す。
    fn part(&self, node: &Node, keep: bool) -> Part<'a> {
        match node {
            Node::Spans(leaves) => Part::Spans(match leaves[..] {
                [leaf] => Cow::Borrowed(self.spans(leaf)),
                _ => {
                    let spans = leaves.iter().flat_map(|&leaf| self.spans(leaf));
                    let mut spans: Vec<Span> = spans.copied().collect();
                    spans.sort_unstable();
                    Cow::Owned(spans)
                }
            }),
            Node::Regex(id) => {
                let regex = &self.regexes[id.0 as usize];
                let stream = &self.streams[&(self.folds, false)];
                Part::Regex {
                    regex,
                    stream,
                    starts: regex.starts(stream),
                }
            }
            Node::Class { class, repeat } => Part::Class {
                units: &self.classes[class],
                repeat: *repeat,
            },
            Node::Sequence(nodes) => {
                let mut rest = PositionSet::full(self.len);
                let parts = nodes.iter().rev().map(|node| {
                    let part = self.part(node, keep);
                    rest = self.starts(&part, &rest);
                    (rest.clone(), part)
                });
                let mut parts: Vec<_> = parts.collect();
                parts.reverse();
                Part::Sequence(parts)
            }
            Node::Choice(nodes) => {
                Part::Choice(nodes.iter().map(|node| self.part(node, keep)).collect())
            }
            Node::Repeat {
                node: inner,
                repeat,
                nested: true,
            } => {
                let part = keep.then(|| Box::new(self.part(inner, keep)));
                let relation = match &part {
                    Some(part) => self.part_relation(part).repeated(*repeat),
                    None => self.relation(node),
                };
                Part::Nested { relation, part }
            }
            Node::Repeat { node, repeat, .. } => {
                let part = Box::new(self.part(node, keep));
                let mut repeat = *repeat;
                if self.matches_empty(node) {
                    repeat.min = 0;
                }
                Part::Repeat { part, repeat }
            }
            Node::Labelled { node, .. } => self.part(node, keep),
        }
    }

    /// 部品の範囲を、内側の部品から順に、すべての始まりについてまとめて求める。
    fn relation(&self, node: &Node) -> Relation {
        match node {
            Node::Sequence(nodes) | Node::Choice(nodes) => {
                let join = |left: Relation, right: Relation| match node {
                    Node::Sequence(_) => left.then(&right),
                    _ => left.or(&right),
                };
                // 大きい部品から求めると、途中の結果を同時に持つ数が、木の深さでなく、大きさの対数で済む。
                let largest = (0..nodes.len()).max_by_key(|&at| size(&nodes[at]));
                let (before, rest) = nodes.split_at(largest.expect("子は2つ以上ある"));
                let mut found = self.relation(&rest[0]);
                for node in before.iter().rev() {
                    found = join(self.relation(node), found);
                }
                for node in &rest[1..] {
                    found = join(found, self.relation(node));
                }
                found
            }
            Node::Repeat { node, repeat, .. } => self.relation(node).repeated(*repeat),
            Node::Labelled { node, .. } => self.relation(node),
            Node::Spans(_) | Node::Regex(_) | Node::Class { .. } => {
                self.part_relation(&self.part(node, false))
            }
        }
    }

    fn part_relation(&self, part: &Part) -> Relation {
        match part {
            Part::Sequence(parts) => {
                let relations = parts.iter().rev().map(|(_, part)| self.part_relation(part));
                let joined = relations.reduce(|rest, first| first.then(&rest));
                joined.expect("子は2つ以上ある")
            }
            Part::Choice(parts) => {
                let relations = parts.iter().map(|part| self.part_relation(part));
                let joined = relations.reduce(|found, more| found.or(&more));
                joined.expect("子は2つ以上ある")
            }
            Part::Repeat { part, repeat } => self.part_relation(part).repeated(*repeat),
            Part::Nested { relation, .. } => relation.clone(),
            Part::Class { units, repeat } => {
                let mut found = Relation::new(self.len);
                found.empty = repeat.min == 0;
                for start in units.iter() {
                    let (first, last) = run_ends_from(units, start, *repeat).into_inner();
                    let first = first.max(start + 1);
                    if first <= last {
                        found.ends[start as usize].insert_run(first, last);
                    }
                }
                found
            }
            Part::Spans(_) | Part::Regex { .. } => {
                let mut found = Relation::new(self.len);
                for start in self.starts(part, &PositionSet::full(self.len)).iter() {
                    for end in self.ends(part, &[start]) {
                        if start == end {
                            found.empty = true;
                        } else {
                            found.ends[start as usize].insert(end);
                        }
                    }
                }
                found
            }
        }
    }

    fn matches_empty(&self, node: &Node) -> bool {
        match node {
            Node::Spans(leaves) => {
                self.len == 0 && leaves.iter().any(|&leaf| !self.spans(leaf).is_empty())
            }
            // 本文の終わりから始まる一致は、空の範囲だけである。
            Node::Regex(id) => {
                let regex = &self.regexes[id.0 as usize];
                let ends = regex.ends(&self.streams[&(self.folds, false)], self.len);
                !ends.is_empty()
            }
            Node::Class { repeat, .. } => repeat.min == 0,
            Node::Sequence(nodes) => nodes.iter().all(|node| self.matches_empty(node)),
            Node::Choice(nodes) => nodes.iter().any(|node| self.matches_empty(node)),
            Node::Repeat { node, repeat, .. } => repeat.min == 0 || self.matches_empty(node),
            Node::Labelled { node, .. } => self.matches_empty(node),
        }
    }

    /// `ends` のどれかで終わる一致の、始まりの集合。正規表現では、一致しない始まりも入ることがある。
    fn starts(&self, part: &Part, ends: &PositionSet) -> PositionSet {
        match part {
            Part::Spans(spans) => {
                let mut found = PositionSet::new(self.len);
                for &(start, end) in spans.iter() {
                    if ends.contains(end) {
                        found.insert(start);
                    }
                }
                found
            }
            Part::Regex { starts, .. } => {
                let mut found = starts.clone();
                if !ends.contains(self.len) {
                    // 最も後ろの終わりを過ぎた始まりを除き、むだな前向きの走査を減らす。
                    let any = Repeat { min: 0, max: None };
                    found.intersect_with(&run_starts(&PositionSet::full(self.len), ends, any));
                }
                found
            }
            Part::Class { units, repeat } => run_starts(units, ends, *repeat),
            Part::Sequence(parts) if *ends == PositionSet::full(self.len) => parts[0].0.clone(),
            Part::Sequence(parts) => {
                let parts = parts.iter().rev();
                parts.fold(ends.clone(), |ends, (_, part)| self.starts(part, &ends))
            }
            Part::Choice(parts) => {
                let mut found = PositionSet::new(self.len);
                for part in parts {
                    found.union_with(&self.starts(part, ends));
                }
                found
            }
            Part::Repeat { part, repeat } => self.repeat_starts(part, *repeat, ends),
            Part::Nested { relation, .. } => {
                let mut found = if relation.empty {
                    ends.clone()
                } else {
                    PositionSet::new(self.len)
                };
                let mut goals = Ends::new(0);
                ends.iter().for_each(|end| goals.insert(end));
                for (start, ends) in (0..).zip(&relation.ends) {
                    if goals.meets(ends) {
                        found.insert(start);
                    }
                }
                found
            }
        }
    }

    fn repeat_starts(&self, part: &Part, repeat: Repeat, ends: &PositionSet) -> PositionSet {
        // 最小の回数が残るのは、1回に1文字以上進む部品だけである。
        if repeat.min > self.len {
            return PositionSet::new(self.len);
        }
        let mut layer = ends.clone();
        for _ in 0..repeat.min {
            layer = self.starts(part, &layer);
            if layer.is_empty() {
                return layer;
            }
        }
        let more = repeat.max.map_or(u32::MAX, |max| max - repeat.min);
        if let Part::Spans(spans) = part {
            // 1回ごとに一覧の全体をたどると長さの2乗になるので、位置ごとの最も少ない回数を後ろから求める。
            let mut counts = vec![u32::MAX; self.len as usize + 1];
            layer.iter().for_each(|at| counts[at as usize] = 0);
            for &(start, end) in spans.iter().rev() {
                let count = counts[end as usize].saturating_add(1);
                if count <= more && count < counts[start as usize] {
                    counts[start as usize] = count;
                    layer.insert(start);
                }
            }
            return layer;
        }
        let mut reached = layer.clone();
        for _ in 0..more {
            layer = self.starts(part, &layer);
            let before = reached.clone();
            reached.union_with(&layer);
            if reached == before {
                break;
            }
        }
        reached
    }

    /// `start` から始まる最も長い一致の終わり。
    fn longest(&self, part: &Part, start: u32) -> Option<u32> {
        match part {
            Part::Spans(spans) => {
                let after = spans.partition_point(|span| span.0 <= start);
                let last = spans[..after].last().filter(|span| span.0 == start);
                last.map(|span| span.1)
            }
            Part::Regex {
                regex,
                stream,
                starts,
            } => starts
                .contains(start)
                .then(|| regex.longest(stream, start))
                .flatten(),
            Part::Class { units, repeat } => {
                let run = run_ends_from(units, start, *repeat);
                (!run.is_empty()).then_some(*run.end())
            }
            _ => self.ends(part, &[start]).last().copied(),
        }
    }

    /// `starts` のどれかから始まる一致の、すべての終わり。どちらも昇順で、同じ位置は1つだけにする。
    fn ends(&self, part: &Part, starts: &[u32]) -> Vec<u32> {
        let mut ends = Vec::new();
        match part {
            Part::Spans(spans) => {
                for &start in starts {
                    let first = spans.partition_point(|span| span.0 < start);
                    let from_start = spans[first..].iter().take_while(|span| span.0 == start);
                    ends.extend(from_start.map(|span| span.1));
                }
            }
            Part::Regex {
                regex,
                stream,
                starts: possible,
            } => {
                for &start in starts.iter().filter(|&&start| possible.contains(start)) {
                    ends.extend(regex.ends(stream, start));
                }
            }
            Part::Class { units, repeat } => {
                for &start in starts {
                    // 始まりは昇順なので、前の範囲と重なる所はもう入っている。
                    let run = run_ends_from(units, start, *repeat);
                    let new = ends.last().map_or(0, |last| last + 1);
                    ends.extend(new.max(*run.start())..=*run.end());
                }
                return ends;
            }
            Part::Sequence(parts) => {
                ends.extend(starts);
                for (possible, part) in parts {
                    ends.retain(|&at| possible.contains(at));
                    ends = self.ends(part, &ends);
                }
                return ends;
            }
            Part::Choice(parts) => {
                for part in parts {
                    ends.extend(self.ends(part, starts));
                }
            }
            Part::Repeat { part, repeat } => return self.repeat_ends(part, *repeat, starts),
            Part::Nested { relation, .. } => {
                let mut found = Ends::new(starts.first().copied().unwrap_or_default());
                for &start in starts {
                    if relation.empty {
                        found.insert(start);
                    }
                    found.add(&relation.ends[start as usize]);
                }
                return iter::from_fn(|| found.take_first()).collect();
            }
        }
        ends.sort_unstable();
        ends.dedup();
        ends
    }

    fn repeat_ends(&self, part: &Part, repeat: Repeat, starts: &[u32]) -> Vec<u32> {
        if repeat.min > self.len {
            return Vec::new();
        }
        let mut layer = starts.to_vec();
        for _ in 0..repeat.min {
            layer = self.ends(part, &layer);
            if layer.is_empty() {
                return layer;
            }
        }
        let mut reached = layer.clone();
        for _ in repeat.min..repeat.max.unwrap_or(u32::MAX) {
            layer = self.ends(part, &layer);
            layer.retain(|&end| match reached.binary_search(&end) {
                Ok(_) => false,
                Err(at) => {
                    reached.insert(at, end);
                    true
                }
            });
            if layer.is_empty() {
                break;
            }
        }
        reached
    }
}

/// 1つの一致を部品に分けた結果。
#[derive(Default)]
struct Divided<'n> {
    labels: Vec<Label<'n>>,
    /// ラベルの中の参照の領域。
    used: Vec<Used>,
}

/// 部品の中に、ラベルか、ラベルの中の参照があるか。
fn has_result(node: &Node, in_label: bool) -> bool {
    match node {
        Node::Labelled { .. } => true,
        Node::Spans(leaves) => {
            in_label && leaves.iter().any(|leaf| matches!(leaf, Leaf::Reference(_)))
        }
        Node::Regex(_) => false,
        Node::Class { .. } => in_label,
        Node::Sequence(nodes) | Node::Choice(nodes) => {
            nodes.iter().any(|node| has_result(node, in_label))
        }
        Node::Repeat { node, .. } => has_result(node, in_label),
    }
}

const ONCE: Repeat = Repeat {
    min: 1,
    max: Some(1),
};

/// 部品の数。
fn size(node: &Node) -> usize {
    match node {
        Node::Sequence(nodes) | Node::Choice(nodes) => nodes.iter().map(size).sum(),
        Node::Repeat { node, .. } | Node::Labelled { node, .. } => size(node) + 1,
        Node::Spans(_) | Node::Regex(_) | Node::Class { .. } => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fmt;

    use super::super::pattern::{Collector, Parts, Translated, is_class};
    use super::super::plan::{is_placeholder, plan};
    use super::super::testing::{entry_id, load};
    use super::*;
    use crate::normalize::UnitText;
    use crate::overlay::DefinitionList;

    /// 注釈の文から作った、すべての定義の木。
    struct Rules {
        list: std::sync::Arc<DefinitionList>,
        order: Vec<EntryId>,
        translated: HashMap<EntryId, Translated>,
        parts: Parts,
    }

    /// 1つの本文での、定義ごとの一致と条件の値の範囲。
    struct Found {
        matches: HashMap<EntryId, Vec<Span>>,
        values: HashMap<EntryId, Vec<Vec<Span>>>,
        labels: HashMap<EntryId, Vec<Labels>>,
        same: HashMap<EntryId, Vec<Same>>,
    }

    /// 名前と範囲。
    type Named = (String, Span);

    /// 1つの一致の、ラベルごとの範囲と、部品の中の参照の領域。
    type Labels = Vec<(Named, Vec<Named>)>;

    /// 1つの一致の、範囲の等しい領域を持つ定義の名前と、その中に繰り返しの付いていない参照があるか。
    type Same = (BTreeSet<String>, bool);

    impl Rules {
        fn new(rules: &str) -> Self {
            let (list, _) = load(&[rules], "");
            let order = plan(&list).order;
            let mut collector = Collector::default();
            let translated = order
                .iter()
                .map(|&id| (id, collector.translate(&list, id).unwrap()))
                .collect();
            Self {
                list,
                order,
                translated,
                parts: collector.finish(),
            }
        }

        /// 条件では絞らずに、定義を順に評価する。
        fn find(&self, body: &str) -> Found {
            let units = UnitText::new(body);
            let keys = self.parts.keys.iter();
            let streams = keys
                .map(|&key| {
                    let stream = Stream::new(&units, key.0, key.1, &self.parts.marked);
                    (key, stream)
                })
                .collect();
            let texts = self.parts.literals.scan(&units, &streams);
            let classes = self
                .order
                .iter()
                .filter(|id| is_class(&self.list.entries[id.0 as usize]))
                .map(|id| {
                    let class = &self.translated[id];
                    let set = self.parts.class_units(class, &units, &streams, &texts);
                    (*id, set)
                })
                .collect();
            let mut found = Found {
                matches: HashMap::new(),
                values: HashMap::new(),
                labels: HashMap::new(),
                same: HashMap::new(),
            };
            let name = |id: EntryId| {
                let entry = &self.list.entries[id.0 as usize];
                entry.definition.definition.name.as_str().to_owned()
            };
            for id in &self.order {
                let translated = &self.translated[id];
                let references: Vec<_> = translated
                    .references
                    .iter()
                    .map(|reference| {
                        let target = reference.target.map(|target| &found.matches[&target][..]);
                        Cow::Borrowed(target.unwrap_or_default())
                    })
                    .collect();
                let search = Search {
                    len: units.len() as u32,
                    regexes: &self.parts.regexes,
                    streams: &streams,
                    folds: translated.folds,
                    texts: &texts,
                    classes: &classes,
                    references: &references,
                };
                let matches = if is_placeholder(&self.list.entries[id.0 as usize]) {
                    // 本文の全体を1つの領域にする `body.block` だけを使う。
                    vec![(0, search.len)]
                } else {
                    search.matches(&translated.pattern)
                };
                let target =
                    |id: ReferenceId| name(translated.references[id.0 as usize].target.unwrap());
                let labels = search.labels(&translated.pattern, &matches);
                let labels = labels.into_iter().map(|labels| {
                    let labels = labels.into_iter().map(|label| {
                        let used = label.used.iter().map(|&used| match used {
                            Used::Region { reference, at } => {
                                (target(reference), references[reference.0 as usize][at])
                            }
                            Used::Unit { class, at } => (name(class), (at, at + 1)),
                        });
                        (
                            (label.label.as_str().to_owned(), label.span),
                            used.collect(),
                        )
                    });
                    labels.collect()
                });
                found.labels.insert(*id, labels.collect());
                let same_ranges = search.same_ranges(&translated.pattern);
                let same = matches.iter().map(|&span| {
                    let regions = same_ranges.regions(span).iter().map(|region| {
                        assert_eq!(references[region.reference.0 as usize][region.at], span);
                        target(region.reference)
                    });
                    (regions.collect(), same_ranges.has_unrepeated(span))
                });
                found.same.insert(*id, same.collect());
                let values = translated.values.iter().flatten().map(|value| {
                    let ranges = search.all_ranges(value);
                    ranges
                        .flat_map(|(start, ends)| ends.into_iter().map(move |end| (start, end)))
                        .collect()
                });
                let values = values.collect();
                found.matches.insert(*id, matches);
                found.values.insert(*id, values);
            }
            found
        }
    }

    /// `rules` の `x` が一致した範囲の文字列。
    fn hits<'a>(rules: &str, body: &'a str) -> Vec<&'a str> {
        let rules = Rules::new(rules);
        let found = rules.find(body);
        texts(body, &found.matches[&entry_id(&rules.list, "x")])
    }

    /// `rules` の `x` の、最初の条件の値の範囲の文字列。
    fn value_hits<'a>(rules: &str, body: &'a str) -> Vec<&'a str> {
        let rules = Rules::new(rules);
        let found = rules.find(body);
        texts(body, &found.values[&entry_id(&rules.list, "x")][0])
    }

    fn texts<'a>(body: &'a str, spans: &[Span]) -> Vec<&'a str> {
        let units = UnitText::new(body);
        let spans = spans.iter().map(|&(start, end)| units.span(start..end));
        spans.map(|span| &body[span.start..span.end]).collect()
    }

    #[track_caller]
    fn assert_hits(pattern: &str, body: &str, expected: &[&str]) {
        let rules = format!(
            "人物 : \"岡本\" | \"保本\" | \"岡\" :\n\
             称号 : \"勇者\" | \"勇者岡\" :\n\
             x : {pattern} :\n"
        );
        assert_eq!(hits(&rules, body), expected, "{pattern} {body:?}");
    }

    #[test]
    fn a_run_of_ends_equals_the_ends_inserted_one_by_one() {
        for start in [0, 5, 63, 64, 130] {
            for first in [1, 2, 58, 59, 60, 63, 64, 65, 128] {
                for more in [0, 1, 3, 4, 5, 63, 64, 65, 127, 128, 200] {
                    let (first, last) = (start + first, start + first + more);
                    let mut run = Ends::new(start);
                    run.insert_run(first, last);
                    let mut one_by_one = Ends::new(start);
                    (first..=last).for_each(|end| one_by_one.insert(end));
                    assert!(run == one_by_one, "start={start} {first}..={last}");
                }
            }
        }
    }

    #[test]
    fn a_part_gives_back_chars_so_that_the_whole_matches() {
        assert_hits(r#"/a+/ "ab""#, "aab", &["aab"]);
        assert_hits(r#"any{1,} "様""#, "岡本様と様々", &["岡本様と様"]);
        assert_hits(r#"kanji{1,3} "本太""#, "岡本太郎", &["岡本太"]);
        assert_hits(r#""あ"{1,} "あい""#, "ああああい", &["ああああい"]);
        assert_hits(r#"("a" | "ab") ("bcd" | "c")"#, "abcd", &["abcd"]);
    }

    #[test]
    fn the_leftmost_match_wins_over_a_longer_one_and_the_next_starts_at_its_end() {
        assert_hits(r#""ab" | "bcde""#, "abcde bcde", &["ab", "bcde"]);
        assert_hits(r#""ああ""#, "ああああああ", &["ああ", "ああ", "ああ"]);
        assert_hits(r#"kanji{2,2}"#, "岡本太郎殿", &["岡本", "太郎"]);
        assert_hits("/[a-z]{1,2}/", "abcde", &["ab", "cd", "e"]);
    }

    #[test]
    fn the_order_of_branches_does_not_change_the_match() {
        let branches = [r#""岡""#, r#""岡本太郎""#, "/岡本+/", r#""岡本" "太""#];
        for shift in 0..branches.len() {
            let mut order = branches;
            order.rotate_left(shift);
            assert_hits(
                &order.join(" | "),
                "岡本太郎と岡本太",
                &["岡本太郎", "岡本太"],
            );
            order.reverse();
            assert_hits(
                &order.join(" | "),
                "岡本太郎と岡本太",
                &["岡本太郎", "岡本太"],
            );
        }
        for choice in [r#"("a" | "ab" | /abc/)"#, r#"(/abc/ | "ab" | "a")"#] {
            assert_hits(
                &format!("{choice} \"cd\""),
                "abccd abcd",
                &["abccd", "abcd"],
            );
        }
    }

    #[test]
    fn a_reference_matches_only_the_regions_of_its_definition() {
        // `称号` の領域は「勇者岡」だけなので、「勇者」の後ろにつなぐことはできない。
        assert_hits("称号 人物", "勇者岡本", &[]);
        assert_hits("称号 \"本\"", "勇者岡本", &["勇者岡本"]);
        // `人物` の領域は「岡本」だけで、その中の「岡」はない。
        assert_hits("人物 \"本\"", "岡本", &[]);
        assert_hits("人物 | \"岡本様\"", "岡本様と保本", &["岡本様", "保本"]);
    }

    #[test]
    fn any_between_two_parts_limits_the_distance() {
        for (body, expected) in [
            ("岡本様", vec!["岡本様"]),
            ("岡本さん様", vec!["岡本さん様"]),
            ("岡本さんの様", vec![]),
            ("岡本e\u{301}\n様", vec!["岡本e\u{301}\n様"]),
            ("岡本さんの様保本の様", vec!["保本の様"]),
        ] {
            assert_hits(r#"人物 any{0,2} "様""#, body, &expected);
        }
        assert_hits(
            r#"人物 any{2,2} "様""#,
            "岡本の様保本さん様",
            &["保本さん様"],
        );
        assert_hits(r#"人物 any{1,}"#, "と岡本太\n郎", &["岡本太\n郎"]);
    }

    #[test]
    fn repetition_counts_are_exact_for_parts_of_different_lengths() {
        let part = r#"("a" | "aaa")"#;
        for (repeat, body, expected) in [
            ("{2,2}", "aaaaa", vec!["aaaa"]),
            ("{2,2}", "aaaaaaa", vec!["aaaaaa"]),
            ("{2,2} \"b\"", "aaab", vec!["aab"]),
            ("{3,}", "aa aaa", vec!["aaa"]),
            ("{4,}", "aaa", vec![]),
            ("{1,2} \"b\"", "aaaaaaaab", vec!["aaaaaab"]),
            ("{1,2} \"b\"", "aaaaab", vec!["aaaab"]),
            ("{1,} \"b\"", "aabab", vec!["aab", "ab"]),
        ] {
            assert_hits(&format!("{part}{repeat}"), body, &expected);
        }
        assert_hits(r#"("a" "b"{0,1}){2,3}"#, "abaababa", &["abaab", "aba"]);
    }

    #[test]
    fn parts_that_can_match_the_empty_range_do_not_block_repetition() {
        // 半角の濁点は前の文字と1文字になるので、`/ｶﾞ?/` は空の範囲にも一致する。
        for part in [r#"("a"{0,1} "b"{0,1})"#, "(kanji{0,2})", "(/ｶﾞ?/)"] {
            assert_hits(&format!("{part}{{5,}}"), "", &[]);
            assert_hits(&format!("{part}{{5,}}"), "x", &[]);
            assert_hits(&format!("{part}{{5,}} \"x\""), "x", &["x"]);
        }
        assert_hits(r#"("a"{0,1} "b"{0,1}){3,3}"#, "abbaab", &["abba", "ab"]);
        assert_hits("(/ｶﾞ?/){2,3}", "ガガガガxガ", &["ガガガ", "ガ", "ガ"]);
        assert_hits(r#"("a" | "b"{0,1}){2,}"#, "abxba", &["ab", "ba"]);
    }

    #[test]
    fn empty_matches_are_skipped() {
        assert_hits(r#""a"{0,}"#, "baab", &["aa"]);
        assert_hits("any{0,}", "", &[]);
        assert_hits("/ｶﾞ?/", "かガか", &["ガ"]);
        assert_hits(r#"kanji{0,1} "a"{0,1}"#, "xa漢ax", &["a", "漢a"]);
    }

    #[test]
    fn huge_counts_end() {
        let max = u32::MAX;
        for part in [r#""a""#, r#"("a" "b"{0,1})"#, "any", "(/a+/)", "(any{1,})"] {
            assert_hits(&format!("{part}{{{max},}}"), "aaa", &[]);
            assert_hits(&format!("{part}{{1,{max}}}"), "aaa", &["aaa"]);
        }
        assert_hits(&format!("(\"a\"{{0,1}}){{{max},{max}}}"), "aaa", &["aaa"]);
    }

    #[test]
    fn a_missing_part_leaves_no_match() {
        for pattern in [
            r#""a" "y""#,
            "人物 any{0,}",
            r#"("a" | "b") digit"#,
            r#"("y" "a"){1,}"#,
            r#""a" (人物 | "y" | kanji)"#,
            "/y/",
            "人物[分類=\"敵\"]",
        ] {
            assert_hits(pattern, "abab", &[]);
        }
        assert_hits(r#""a" "y"{0,1}"#, "ab", &["a"]);
        assert_hits(r#""a" ("y" "b"){0,2} digit{0,1}"#, "ab", &["a"]);
    }

    #[test]
    fn labels_do_not_change_the_match() {
        assert_hits(
            r#"(人物$p "様"{0,1}$s) | "様"$t"#,
            "岡本様様",
            &["岡本様", "様"],
        );
    }

    const PEOPLE: &str = "人物 : \"岡本\" | \"保本\" :\n敵 : \"保本\" | \"魔王\" :\n\
        短 : \"a\" :\n長 : \"aa\" :\n";

    /// `x` の一致ごとに、`ラベル=範囲(参照先=範囲 …)` を書いた順に並べる。
    #[track_caller]
    fn assert_labels(pattern: &str, body: &str, expected: &[&str]) {
        let rules = Rules::new(&format!("{PEOPLE}x : {pattern} :\n"));
        let found = rules.find(body);
        let show = |(name, span): &Named| format!("{name}={}", texts(body, &[*span])[0]);
        let labels = found.labels[&entry_id(&rules.list, "x")].iter();
        let labels = labels.map(|labels| {
            let labels = labels.iter().map(|(label, used)| {
                let used: Vec<_> = used.iter().map(show).collect();
                format!("{}({})", show(label), used.join(" "))
            });
            labels.collect::<Vec<_>>().join(" ")
        });
        assert_eq!(labels.collect::<Vec<_>>(), expected, "{pattern} {body:?}");
    }

    #[test]
    fn a_label_on_a_repetition_covers_all_of_it_and_returns_every_region() {
        assert_labels(
            "人物{1,3}$p",
            "岡本保本岡本保本",
            &[
                "p=岡本保本岡本(人物=岡本 人物=保本 人物=岡本)",
                "p=保本(人物=保本)",
            ],
        );
        assert_labels(
            r#"(人物 "、"{0,1}){1,}$p "様""#,
            "岡本、保本岡本様",
            &["p=岡本、保本岡本(人物=岡本 人物=保本 人物=岡本)"],
        );
        assert_labels("kanji{1,}$p", "岡本と", &["p=岡本(kanji=岡 kanji=本)"]);
        assert_labels("(any{1,2}){1,1}$p", "岡本", &["p=岡本(any=岡 any=本)"]);
    }

    #[test]
    fn earlier_parts_take_as_much_as_the_rest_allows() {
        assert_labels(
            "any{0,2}$a any{0,2}$b",
            "いろは",
            &["a=いろ(any=い any=ろ) b=は(any=は)"],
        );
        assert_labels(r#"/a+/$a "ab"$b"#, "aaab", &["a=aa() b=ab()"]);
        // `a` を長く取ると、後ろの部品が終わりに届かない。
        assert_labels(
            r#"("a" | "ab")$a ("bcd" | "c")$b"#,
            "abcd",
            &["a=a() b=bcd()"],
        );
        assert_labels(
            r#"("a" | "ab" | "abc")$a ("c" | "cd" | "bcd")$b"#,
            "abcd",
            &["a=ab() b=cd()"],
        );
        // 1回ずつの長さも、前から順に長くする。
        assert_labels("(短 | 長){3,3}$p", "aaaa", &["p=aaaa(長=aa 短=a 短=a)"]);
        assert_labels("(短 | 長){1,3}$p", "aaaa", &["p=aaaa(長=aa 長=aa)"]);
        assert_labels(
            r#"(短 | 長){2,} $p "ab""#,
            "aaaaab",
            &["p=aaaa(長=aa 長=aa)"],
        );
    }

    #[test]
    fn the_first_written_branch_of_the_same_range_is_used_for_labels() {
        for (pattern, expected) in [
            (r#"(人物 | "岡本")$p"#, "p=岡本(人物=岡本)"),
            (r#"("岡本" | 人物)$p"#, "p=岡本()"),
            ("(any{2,2} | 人物)$p", "p=岡本(any=岡 any=本)"),
            ("(人物 | any{2,2})$p", "p=岡本(人物=岡本)"),
            // 範囲が先に決まるので、先に書いた短い枝は使わない。
            (r#"("岡"$q | 人物$p)"#, "p=岡本(人物=岡本)"),
            (r#"人物$p | "岡本"$q"#, "p=岡本(人物=岡本)"),
            (r#""岡本"$q | 人物$p"#, "q=岡本()"),
        ] {
            assert_labels(pattern, "岡本", &[expected]);
        }
    }

    #[test]
    fn a_label_without_a_range_is_not_returned() {
        assert_labels(
            r#"(人物$p "様"{0,1}$s) | "殿"$t"#,
            "岡本様、岡本、殿",
            &["p=岡本(人物=岡本) s=様()", "p=岡本(人物=岡本)", "t=殿()"],
        );
        assert_labels(r#"(人物{0,1} "a"{0,1})$p "様""#, "様", &[""]);
        assert_labels("人物", "岡本", &[""]);
        assert_labels("body.block$p", "", &[""]);
    }

    #[test]
    fn an_outer_label_includes_the_regions_of_inner_labels() {
        assert_labels(
            r#"人物 (人物$p "と" (敵 | "魔")$q)$r"#,
            "岡本岡本と保本",
            &["p=岡本(人物=岡本) q=保本(敵=保本) r=岡本と保本(人物=岡本 敵=保本)"],
        );
    }

    /// `x` の一致ごとに、範囲の等しい領域の定義の名前と、`has_unrepeated` の結果を比べる。
    #[track_caller]
    fn assert_same(pattern: &str, body: &str, expected: &[(&[&str], bool)]) {
        let rules = Rules::new(&format!("{PEOPLE}x : {pattern} :\n"));
        let found = rules.find(body);
        let expected = expected.iter().map(|&(names, unrepeated)| {
            let names = names.iter().map(|name| name.to_string());
            (names.collect(), unrepeated)
        });
        let expected: Vec<Same> = expected.collect();
        let x = entry_id(&rules.list, "x");
        assert_eq!(found.same[&x], expected, "{pattern} {body:?}");
    }

    #[test]
    fn regions_of_the_same_range_come_from_every_branch_in_any_order() {
        let branches = [r#""保本""#, "敵", r#"人物 "様"{0,1}"#, "kanji{2,2}"];
        for shift in 0..branches.len() {
            let mut order = branches;
            order.rotate_left(shift);
            for _ in 0..2 {
                assert_same(
                    &order.join(" | "),
                    "保本、岡本様、魔王",
                    &[(&["人物", "敵"], true), (&[], false), (&["敵"], true)],
                );
                order.reverse();
            }
        }
    }

    #[test]
    fn a_reference_covers_the_match_when_the_other_parts_can_be_empty() {
        let covered: &[(&[&str], bool)] = &[(&["人物"], true)];
        assert_same(r#""、"{0,1} (人物 /ｶﾞ?/)$p any{0,3}"#, "岡本", covered);
        assert_same(r#"人物 any{0,2} 人物"#, "岡本、保本", &[(&[], false)]);
        assert_same(r#"人物 "様""#, "岡本様", &[(&[], false)]);
        assert_same("人物 (敵 | 人物{0,1})", "岡本", covered);
    }

    #[test]
    fn a_reference_in_a_repetition_is_told_apart() {
        for (pattern, body, names, unrepeated) in [
            ("人物{1,}", "岡本", &["人物"][..], false),
            ("人物{1,1}", "岡本", &["人物"], false),
            (r#"(人物 | "、"){0,4}"#, "岡本", &["人物"], false),
            ("(人物 敵{0,1}){1,2}", "岡本", &["人物"], false),
            (r#"(人物 | "、"{0,1}){3,3}"#, "岡本", &["人物"], false),
            ("(短 | 長){2,3}", "aa", &[], false),
            (r#"敵{0,0} | "魔王""#, "魔王", &[], false),
            ("人物{1,} | 敵", "保本", &["人物", "敵"], true),
            ("人物{1,} | 敵", "岡本", &["人物"], false),
            ("digit | 人物", "1", &[], true),
            ("(digit$n \"番\"{0,1})", "1", &[], true),
            ("digit \"番\"{0,1}", "1番", &[], false),
            ("digit{1,}", "1", &[], false),
            ("digit{1,1}", "1", &[], false),
            ("(digit | 人物){1,}", "1", &[], false),
            ("digit | \"a\"", "a", &[], false),
        ] {
            assert_same(pattern, body, &[(names, unrepeated)]);
        }
    }

    #[test]
    fn an_empty_match_needs_a_region_of_the_same_range() {
        for (pattern, expected) in [
            ("body.block", true),
            ("body.block{1,}", true),
            (r#"any{0,} | body.block"#, true),
            (r#""a"{0,1} body.block$p any{0,}"#, true),
            ("人物 | any{0,}", false),
            (r#"body.block "a""#, false),
            ("/ｶﾞ?/", false),
        ] {
            let rules = Rules::new(&format!("{PEOPLE}x : {pattern} :\ny : x \"a\"{{0,1}} :\n"));
            let found = rules.find("");
            for name in ["x", "y"] {
                let matches = &found.matches[&entry_id(&rules.list, name)];
                assert_eq!(matches.len(), usize::from(expected), "{name} {pattern}");
                assert!(matches.iter().all(|&span| span == (0, 0)));
            }
        }
        assert_hits("body.block | any{0,}", "岡本", &["岡本"]);
        assert_same("body.block | any{0,}", "", &[(&["body.block"], true)]);
    }

    #[test]
    fn a_condition_value_gives_every_range_except_empty_ones() {
        for (value, body, expected) in [
            (r#"("様"{0,1})"#, "岡本様と様", vec!["様", "様"]),
            (r#"("あ"{1,})"#, "ああい", vec!["あ", "ああ", "あ"]),
            (
                r#"("岡本" | "岡" | "本様")"#,
                "岡本様",
                vec!["岡", "岡本", "本様"],
            ),
            ("/a+b?/", "aab", vec!["a", "aa", "aab", "a", "ab"]),
            ("人物", "岡本", vec!["岡本"]),
            (r#"("a" "y")"#, "a", vec![]),
            ("/ｶﾞ?/", "", vec![]),
        ] {
            let rules = format!("人物 : \"岡本\" | \"岡\" :\nx : \"の\" has={value} :\n");
            assert_eq!(value_hits(&rules, body), expected, "{value} {body:?}");
        }
    }

    /// `layer` の `@` に `core` を入れ、できたものをまた `@` に入れることを `levels` 回くり返す。
    fn tower(core: &str, layer: &str, levels: usize) -> String {
        let (before, after) = layer.split_once('@').unwrap();
        format!("{}{core}{}", before.repeat(levels), after.repeat(levels))
    }

    #[test]
    fn the_deepest_nesting_ends_in_a_long_paragraph() {
        let body = ["ab".repeat(600), "b".repeat(300), "aab".repeat(166)].join("c");
        assert_eq!(body.len(), 2000);
        let layer = r#"(@ "b"{0,1}){1,}"#;
        let rules = Rules::new(&format!(
            "x : {} in=({}) :",
            tower(r#""a""#, layer, 250),
            tower(r#""a""#, layer, 249)
        ));
        let found = rules.find(&body);
        let x = entry_id(&rules.list, "x");
        let runs = [(0, 1200), (1502, 2000)];
        assert_eq!(found.matches[&x], runs);
        let ranges = runs.iter().flat_map(|&(from, to)| {
            let starts = (from..to).filter(|&at| body.as_bytes()[at as usize] == b'a');
            starts.flat_map(move |start| (start + 1..=to).map(move |end| (start, end)))
        });
        assert!(ranges.eq(found.values[&x][0].iter().copied()));
    }

    #[test]
    fn labels_on_the_deepest_nesting_end_in_a_long_paragraph() {
        let body = "ab".repeat(400);
        for layer in [r#"(@ "b"{0,1}){1,}"#, "(@){1,2}", r#"(@ | "b"){0,}"#] {
            let core = "(短 | \"b\"){1,}";
            let pattern = tower(core, layer, 248);
            let rules = Rules::new(&format!("{PEOPLE}x : ({pattern})$p :"));
            let found = rules.find(&body);
            let labels = &found.labels[&entry_id(&rules.list, "x")];
            let [labels] = &labels[..] else {
                panic!("{layer}")
            };
            assert_eq!(labels[0].0, ("p".to_owned(), (0, 800)));
            assert_eq!(labels[0].1.len(), 400, "{layer}");
        }
    }

    #[test]
    fn nesting_of_any_shape_ends() {
        let long = "a".repeat(600);
        let mixed = "aab".repeat(200);
        for (core, layer, levels, body, expected) in [
            (r#""a""#, "(@){1,2}", 250, &long, vec![600]),
            (r#""a""#, "(@){0,1000}", 250, &long, vec![600]),
            (r#""a""#, "(@){20,20}", 2, &long, vec![400]),
            (r#""a""#, "(@){2,3}", 250, &long, vec![]),
            (r#""a""#, r#"(@ | "a"){2,3}"#, 250, &long, vec![600]),
            (
                r#""a""#,
                r#"((@){0,1} "b"{0,1}){2,}"#,
                125,
                &mixed,
                vec![600],
            ),
            (r#""a""#, r#"("b"{0,1} @){1,}"#, 250, &mixed, vec![599]),
            (
                r#""a"{1,}"#,
                r#"(any{0,3} ((@){0,1} | "b"{1,2}){1,9}){1,}"#,
                83,
                &mixed,
                vec![600],
            ),
            ("/a+/", "(@){1,}", 1, &long, vec![600]),
            ("/a+/", "(@){300,300}", 1, &long, vec![600]),
            ("/a+/", "((@){250,250}){3,3}", 1, &long, vec![]),
            ("digit{1,} | any", "(@){1,}", 250, &long, vec![600]),
        ] {
            let pattern = tower(core, layer, levels);
            let hits = hits(&format!("x : {pattern} :"), body);
            let lengths: Vec<_> = hits.iter().map(|hit| hit.len()).collect();
            assert_eq!(lengths, expected, "{layer}");
        }
    }

    #[test]
    fn a_part_after_nested_repetitions_limits_where_they_start_and_end() {
        for before in [0, 60, 70, 200] {
            let body = "x".repeat(before) + "aab abacaba";
            assert_hits(r#"("a" "b"{0,1}){1,} "c""#, &body, &["abac"]);
            assert_hits(r#""b" ("a" "b"{0,1}){0,} "c""#, &body, &["bac"]);
        }
    }

    #[test]
    fn repeated_regexes_end_when_no_start_matches() {
        let body = "a".repeat(1999) + "cb";
        assert_hits(r#"(/a+/){1,} "b""#, &body, &[]);
        assert_hits(r#"(/a+/ "a"{0,1}){2,} "b""#, &body, &[]);
    }

    /// 種を固定した xorshift の乱数。
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % limit
        }

        fn pick<T: Copy>(&mut self, from: &[T]) -> T {
            from[self.below(from.len() as u64) as usize]
        }
    }

    /// 答えを総当たりで求めるための、パターンの木。
    enum Tree {
        /// 書く文と、同じ範囲に一致する木。
        Written(&'static str, Box<Tree>),
        Text(&'static str),
        Kanji,
        Any,
        Sequence(Vec<Tree>),
        Choice(Vec<Tree>),
        Repeat(Box<Tree>, u32, Option<u32>),
    }

    impl fmt::Display for Tree {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let join = |trees: &[Tree], by: &str| {
                let trees: Vec<_> = trees.iter().map(Tree::to_string).collect();
                format!("({})", trees.join(by))
            };
            match self {
                Tree::Written(source, _) => f.write_str(source),
                Tree::Text(text) => write!(f, "\"{text}\""),
                Tree::Kanji => f.write_str("kanji"),
                Tree::Any => f.write_str("any"),
                Tree::Sequence(trees) => f.write_str(&join(trees, " ")),
                Tree::Choice(trees) => f.write_str(&join(trees, " | ")),
                Tree::Repeat(tree, min, max) => {
                    let max = max.map_or(String::new(), |max| max.to_string());
                    write!(f, "({tree}){{{min},{max}}}")
                }
            }
        }
    }

    const REFERENCES: &str = "r : \"あい\" | \"漢あ\" | \"い\" :\ns : \"あ\" \"い\"{0,2} :\n";

    fn repeat(tree: Tree, min: u32, max: Option<u32>) -> Box<Tree> {
        Box::new(Tree::Repeat(Box::new(tree), min, max))
    }

    fn reference(name: &str) -> Tree {
        match name {
            "r" => Tree::Choice(["あい", "漢あ", "い"].map(Tree::Text).into()),
            _ => Tree::Sequence(vec![
                Tree::Text("あ"),
                *repeat(Tree::Text("い"), 0, Some(2)),
            ]),
        }
    }

    impl Tree {
        fn random(random: &mut Random, depth: u32) -> Self {
            let some = |random: &mut Random| {
                let count = 2 + random.below(2);
                (0..count)
                    .map(|_| Self::random(random, depth - 1))
                    .collect()
            };
            match random.below(if depth == 0 { 5 } else { 10 }) {
                0 | 1 => Tree::Text(random.pick(&["あ", "い", "漢", "ガ", "あい", "いあ"])),
                2 => match random.below(3) {
                    0 => Tree::Written("/あ+/", repeat(Tree::Text("あ"), 1, None)),
                    1 => Tree::Written("/ｶﾞ?/", repeat(Tree::Text("ガ"), 0, Some(1))),
                    _ => Tree::Written(
                        "/漢?[あい]/",
                        Box::new(Tree::Sequence(vec![
                            *repeat(Tree::Text("漢"), 0, Some(1)),
                            Tree::Choice(vec![Tree::Text("あ"), Tree::Text("い")]),
                        ])),
                    ),
                },
                3 => random.pick(&[|| Tree::Kanji, || Tree::Any])(),
                4 => Tree::Written(random.pick(&["r", "s"]), Box::new(Tree::Any)),
                5 | 6 => Tree::Sequence(some(random)),
                7 => Tree::Choice(some(random)),
                _ => {
                    let min = random.below(4) as u32;
                    let more = random.pick(&[Some(0), Some(1), Some(2), None]);
                    let max = more.map(|more| (min + more).max(1));
                    *repeat(Self::random(random, depth - 1), min, max)
                }
            }
        }

        /// `levels` 段の繰り返しの入れ子。段ごとに、ほかの部品を並びか選択で足すことがある。
        fn nested(random: &mut Random, levels: u32) -> Self {
            let mut tree = Self::random(random, 1);
            for _ in 0..levels {
                let mut parts = vec![tree];
                for _ in 0..random.below(3) {
                    let at = random.below(parts.len() as u64 + 1) as usize;
                    parts.insert(at, Self::random(random, 1));
                }
                tree = match random.below(3) {
                    _ if parts.len() == 1 => parts.remove(0),
                    0 => Tree::Choice(parts),
                    _ => Tree::Sequence(parts),
                };
                let min = random.pick(&[0, 1, 1, 2, 5]);
                let more = random.pick(&[Some(1), Some(2), Some(6), None, None]);
                tree = *repeat(tree, min, more.map(|more| min + more));
            }
            tree
        }

        /// 範囲が `span` の一致を分けたときの、参照の領域。
        fn used(&self, body: &[char], span: Span) -> Vec<Named> {
            let (mut at, end) = span;
            if at == end {
                return Vec::new();
            }
            // `once` の範囲のうち、残りが `rests` のどれかで終わりに届く、最も長いもの。
            let next = |at: u32, once: &BTreeSet<Span>, rests: &[BTreeSet<Span>]| {
                let from_here = once.iter().rev().filter(|range| range.0 == at);
                let mut ends = from_here.map(|range| range.1);
                ends.find(|&middle| rests.iter().any(|rest| rest.contains(&(middle, end))))
            };
            let mut found = Vec::new();
            match self {
                Tree::Written(name @ ("r" | "s"), _) => found.push((name.to_string(), span)),
                Tree::Written(..) | Tree::Text(_) => {}
                Tree::Kanji => found.push(("kanji".into(), span)),
                Tree::Any => found.push(("any".into(), span)),
                Tree::Sequence(trees) => {
                    let parts: Vec<_> = trees.iter().map(|tree| tree.ranges(body)).collect();
                    for (count, tree) in trees.iter().enumerate() {
                        let rest = parts[count + 1..].iter();
                        let rest = rest.fold(empty(body), |left, right| join(&left, right));
                        let middle = next(at, &parts[count], &[rest]).unwrap();
                        found.extend(tree.used(body, (at, middle)));
                        at = middle;
                    }
                }
                Tree::Choice(trees) => {
                    let mut trees = trees.iter();
                    let tree = trees.find(|tree| tree.ranges(body).contains(&span));
                    found = tree.unwrap().used(body, span);
                }
                Tree::Repeat(tree, min, max) => {
                    let once = tree.ranges(body);
                    let max = max.unwrap_or(min + end);
                    let mut times = vec![empty(body)];
                    for count in 0..max as usize {
                        times.push(join(&times[count], &once));
                    }
                    for count in 1.. {
                        if at == end {
                            break;
                        }
                        let rests = min.saturating_sub(count)..=max - count;
                        let rests = &times[*rests.start() as usize..=*rests.end() as usize];
                        let middle = next(at, &once, rests).unwrap();
                        found.extend(tree.used(body, (at, middle)));
                        at = middle;
                    }
                }
            }
            found
        }

        /// 1つだけで `span` を覆える参照の名前と、繰り返しが付いているか。
        fn same(&self, body: &[char], span: Span) -> BTreeSet<(String, bool)> {
            let is_empty = |tree: &Tree| tree.ranges(body).contains(&(0, 0));
            match self {
                Tree::Sequence(trees) => (0..trees.len())
                    .filter(|&at| {
                        (0..trees.len()).all(|other| other == at || is_empty(&trees[other]))
                    })
                    .flat_map(|at| trees[at].same(body, span))
                    .collect(),
                Tree::Choice(trees) => trees
                    .iter()
                    .flat_map(|tree| tree.same(body, span))
                    .collect(),
                Tree::Repeat(tree, min, _) if *min > 1 && !is_empty(tree) => BTreeSet::new(),
                Tree::Repeat(tree, ..) => {
                    let found = tree.same(body, span).into_iter();
                    found.map(|(name, _)| (name, true)).collect()
                }
                Tree::Written("r" | "s", _) | Tree::Kanji | Tree::Any => {
                    let mut found = self.used(body, span);
                    found.retain(|_| self.ranges(body).contains(&span));
                    found.into_iter().map(|(name, _)| (name, false)).collect()
                }
                Tree::Written(..) | Tree::Text(_) => BTreeSet::new(),
            }
        }

        /// 一致しうる範囲をすべて並べる。
        fn ranges(&self, body: &[char]) -> BTreeSet<Span> {
            let len = body.len() as u32;
            match self {
                Tree::Written(name @ ("r" | "s"), _) => {
                    longest(&reference(name).ranges(body)).into_iter().collect()
                }
                Tree::Written(_, tree) => tree.ranges(body),
                Tree::Text(text) => {
                    let text: Vec<char> = text.chars().collect();
                    let windows = body.windows(text.len()).zip(0..);
                    windows
                        .filter(|(window, _)| *window == text)
                        .map(|(_, at)| (at, at + text.len() as u32))
                        .collect()
                }
                Tree::Kanji => Tree::Text("漢").ranges(body),
                Tree::Any => (0..len).map(|at| (at, at + 1)).collect(),
                Tree::Sequence(trees) => {
                    let parts = trees.iter().map(|tree| tree.ranges(body));
                    parts.fold(empty(body), |left, right| join(&left, &right))
                }
                Tree::Choice(trees) => trees.iter().flat_map(|tree| tree.ranges(body)).collect(),
                Tree::Repeat(tree, min, max) => {
                    let once = tree.ranges(body);
                    let mut layer = empty(body);
                    let mut found = BTreeSet::new();
                    for count in 0..=max.unwrap_or(min + len) {
                        if count >= *min {
                            found.extend(&layer);
                        }
                        layer = join(&layer, &once);
                    }
                    found
                }
            }
        }
    }

    /// どの位置でも空の範囲。
    fn empty(body: &[char]) -> BTreeSet<Span> {
        (0..=body.len() as u32).map(|at| (at, at)).collect()
    }

    /// `left` と `right` を並べた範囲。
    fn join(left: &BTreeSet<Span>, right: &BTreeSet<Span>) -> BTreeSet<Span> {
        left.iter()
            .flat_map(|&(start, middle)| {
                let next = right.iter().filter(move |right| right.0 == middle);
                next.map(move |right| (start, right.1))
            })
            .collect()
    }

    /// すべての範囲から、最も左で最も長い一致を順に選ぶ。
    fn longest(ranges: &BTreeSet<Span>) -> Vec<Span> {
        let mut found: Vec<Span> = Vec::new();
        for &(start, end) in ranges.iter().filter(|(start, end)| start < end) {
            match found.last_mut() {
                Some(last) if last.0 == start => last.1 = end,
                Some(last) if start < last.1 => {}
                _ => found.push((start, end)),
            }
        }
        found
    }

    #[test]
    fn random_patterns_agree_with_trying_every_range() {
        let mut random = Random(5);
        let mut trees: Vec<_> = (0..600).map(|_| Tree::random(&mut random, 3)).collect();
        trees.extend((0..300).map(|at| Tree::nested(&mut random, 2 + at % 3)));
        let mut rules = REFERENCES.to_owned();
        for (at, tree) in trees.iter().enumerate() {
            rules += &format!("x{at} : {tree} in=({tree}) :\n");
        }
        let rules = Rules::new(&rules);
        let mut bodies: Vec<String> = ["", "あ", "ああああああああ"].map(String::from).into();
        bodies.extend((0..20).map(|_| {
            let len = 3 + random.below(6);
            (0..len)
                .map(|_| random.pick(&['あ', 'あ', 'い', '漢', 'ガ']))
                .collect()
        }));
        let mut nonempty = 0;
        for body in bodies {
            let found = rules.find(&body);
            let chars: Vec<char> = body.chars().collect();
            for (at, tree) in trees.iter().enumerate() {
                let id = entry_id(&rules.list, &format!("x{at}"));
                let mut expected = tree.ranges(&chars);
                assert_eq!(found.matches[&id], longest(&expected), "{tree} {body:?}");
                expected.retain(|(start, end)| start < end);
                nonempty += usize::from(!expected.is_empty());
                let expected: Vec<_> = expected.into_iter().collect();
                // 参照1つだけの値も、ここでは参照先の範囲に当たる。
                assert_eq!(found.values[&id][0], expected, "{tree} {body:?}");
            }
        }
        assert!(nonempty > 5000, "{nonempty}");
    }

    #[test]
    fn random_labels_and_equal_ranges_agree_with_dividing_by_the_rule() {
        let mut random = Random(7);
        let mut trees: Vec<_> = (0..300).map(|_| Tree::random(&mut random, 3)).collect();
        trees.extend((0..150).map(|at| Tree::nested(&mut random, 2 + at % 3)));
        let mut rules = REFERENCES.to_owned();
        for (at, tree) in trees.iter().enumerate() {
            rules += &format!("x{at} : ({tree})$p :\n");
        }
        let rules = Rules::new(&rules);
        let (mut several, mut same) = (0, 0);
        for _ in 0..16 {
            let chars: Vec<char> = (0..3 + random.below(6))
                .map(|_| random.pick(&['あ', 'あ', 'い', '漢', 'ガ']))
                .collect();
            let body: String = chars.iter().collect();
            let found = rules.find(&body);
            for (at, tree) in trees.iter().enumerate() {
                let id = entry_id(&rules.list, &format!("x{at}"));
                let labels = found.labels[&id].iter().zip(&found.same[&id]);
                for (&span, (labels, (names, unrepeated))) in found.matches[&id].iter().zip(labels)
                {
                    let used = tree.used(&chars, span);
                    several += usize::from(used.len() > 1);
                    let label = (("p".to_owned(), span), used);
                    assert_eq!(*labels, [label], "{tree} {body:?}");
                    let mut expected = tree.same(&chars, span);
                    let any = expected.iter().any(|(_, repeated)| !repeated);
                    assert_eq!(*unrepeated, any, "{tree} {body:?} {span:?}");
                    expected.retain(|(name, _)| name == "r" || name == "s");
                    let expected: BTreeSet<_> = expected.into_iter().map(|same| same.0).collect();
                    assert_eq!(*names, expected, "{tree} {body:?} {span:?}");
                    same += usize::from(!expected.is_empty());
                }
            }
        }
        assert!(several > 500 && same > 200, "{several} {same}");
    }

    /// すべての繰り返しを、入れ子でないものとして求めさせる。
    fn clear_nested(node: &mut Node) {
        match node {
            Node::Sequence(nodes) | Node::Choice(nodes) => nodes.iter_mut().for_each(clear_nested),
            Node::Repeat { node, nested, .. } => {
                *nested = false;
                clear_nested(node);
            }
            Node::Labelled { node, .. } => clear_nested(node),
            Node::Spans(_) | Node::Regex(_) | Node::Class { .. } => {}
        }
    }

    #[test]
    fn nested_repetitions_agree_with_repeating_part_by_part_in_a_long_body() {
        let mut random = Random(6);
        let mut rules = REFERENCES.to_owned();
        for at in 0..60 {
            let tree = Tree::nested(&mut random, 2 + at % 2);
            rules += &format!("x{at} : {tree} in=({tree}) :\n");
        }
        let nested = Rules::new(&rules);
        let mut plain = Rules::new(&rules);
        for translated in plain.translated.values_mut() {
            clear_nested(&mut translated.pattern);
            let values = translated.values.iter_mut().flatten();
            values.for_each(clear_nested);
        }
        let body: String = (0..150)
            .map(|_| random.pick(&['あ', 'あ', 'あ', 'い', '漢', 'ガ']))
            .collect();
        let (nested, plain) = (nested.find(&body), plain.find(&body));
        assert_eq!(nested.matches, plain.matches);
        assert_eq!(nested.values, plain.values);
        let long = |&(start, end): &Span| end - start > 128;
        assert!(nested.values.values().flatten().flatten().any(long));
    }
}
