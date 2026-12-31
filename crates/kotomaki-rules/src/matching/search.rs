//! 始まりの候補と終わりの集合を求め、最も左で最も長い一致を決める。
// 1つのブロックの評価をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::borrow::Cow;
use std::collections::HashMap;
use std::iter;

use crate::model::Repeat;
use crate::normalize::{Folds, Stream};
use crate::overlay::EntryId;

use super::literals::StreamKey;
use super::pattern::{Leaf, Node};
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
    Nested(Relation),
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

    fn take_first(&mut self) -> Option<u32> {
        let at = self.words.iter().position(|&word| word != 0)?;
        let bit = self.words[at].trailing_zeros();
        self.words[at] &= self.words[at] - 1;
        Some((self.first + at) as u32 * 64 + bit)
    }

    /// 同じ始まりか、後ろの始まりの終わりをすべて足す。
    fn add(&mut self, later: &Self) {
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
                let exact = self.times(min.saturating_sub(1));
                self.close();
                self.empty = min == 0;
                exact.then(&self)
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
            let mut rest = self.ends[start].clone();
            let mut ends = rest.clone();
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
    /// 最も左で最も長い一致を、前の一致の終わりから順に探してすべて返す。空の範囲は一致としない。
    pub fn matches(&self, node: &Node) -> Vec<Span> {
        let mut found = Vec::new();
        if !self.can_match(node) {
            return found;
        }
        let part = self.part(node);
        let mut from = 0;
        for start in self.starts(&part, &PositionSet::full(self.len)).iter() {
            if start >= from
                && let Some(&end) = self.ends(&part, &[start]).last()
                && end > start
            {
                found.push((start, end));
                from = end;
            }
        }
        found
    }

    /// 条件の値の部品が一致しうる、空でないすべての範囲を、始まりごとに、終わりを昇順に並べて返す。
    pub fn all_ranges(&self, node: &Node) -> impl Iterator<Item = (u32, Vec<u32>)> {
        let part = self.can_match(node).then(|| self.part(node));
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

    fn part(&self, node: &Node) -> Part<'a> {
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
                    let part = self.part(node);
                    rest = self.starts(&part, &rest);
                    (rest.clone(), part)
                });
                let mut parts: Vec<_> = parts.collect();
                parts.reverse();
                Part::Sequence(parts)
            }
            Node::Choice(nodes) => Part::Choice(nodes.iter().map(|node| self.part(node)).collect()),
            Node::Repeat { nested: true, .. } => Part::Nested(self.relation(node)),
            Node::Repeat { node, repeat, .. } => {
                let part = Box::new(self.part(node));
                let mut repeat = *repeat;
                if self.matches_empty(&part) {
                    repeat.min = 0;
                }
                Part::Repeat { part, repeat }
            }
            Node::Labelled { node, .. } => self.part(node),
        }
    }

    /// 部品の範囲を、内側の部品から順に、すべての始まりについてまとめて求める。
    fn relation(&self, node: &Node) -> Relation {
        match node {
            Node::Sequence(nodes) | Node::Choice(nodes) => {
                let join = |mut left: Relation, right: Relation| match node {
                    Node::Sequence(_) => left.then(&right),
                    _ => {
                        left.empty |= right.empty;
                        left.add(&right);
                        left
                    }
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
            // 終わりを1つずつ入れると、長さの2乗の回数になる。
            Node::Class { class, repeat } if repeat.max.is_none() => {
                let mut once = Relation::new(self.len);
                for at in self.classes[class].iter() {
                    once.ends[at as usize].insert(at + 1);
                }
                once.repeated(*repeat)
            }
            Node::Spans(_) | Node::Regex(_) | Node::Class { .. } => {
                let part = self.part(node);
                let mut found = Relation::new(self.len);
                for start in self.starts(&part, &PositionSet::full(self.len)).iter() {
                    for end in self.ends(&part, &[start]) {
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

    fn matches_empty(&self, part: &Part) -> bool {
        match part {
            Part::Spans(spans) => self.len == 0 && !spans.is_empty(),
            // 本文の終わりから始まる一致は、空の範囲だけである。
            Part::Regex { starts, .. } => starts.contains(self.len),
            Part::Class { repeat, .. } | Part::Repeat { repeat, .. } => repeat.min == 0,
            Part::Sequence(parts) => parts.iter().all(|(_, part)| self.matches_empty(part)),
            Part::Choice(parts) => parts.iter().any(|part| self.matches_empty(part)),
            Part::Nested(relation) => relation.empty,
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
            Part::Nested(relation) => {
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
            Part::Nested(relation) => {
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
    use super::super::plan::plan;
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
    }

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
                let matches = search.matches(&translated.pattern);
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

        /// 一致しうる範囲をすべて並べる。
        fn ranges(&self, body: &[char]) -> BTreeSet<Span> {
            let len = body.len() as u32;
            let empty = || (0..=len).map(|at| (at, at)).collect::<BTreeSet<_>>();
            let join = |left: BTreeSet<Span>, right: &BTreeSet<Span>| -> BTreeSet<Span> {
                left.iter()
                    .flat_map(|&(start, middle)| {
                        let next = right.iter().filter(move |right| right.0 == middle);
                        next.map(move |right| (start, right.1))
                    })
                    .collect()
            };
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
                    parts.fold(empty(), |left, right| join(left, &right))
                }
                Tree::Choice(trees) => trees.iter().flat_map(|tree| tree.ranges(body)).collect(),
                Tree::Repeat(tree, min, max) => {
                    let once = tree.ranges(body);
                    let mut layer = empty();
                    let mut found = BTreeSet::new();
                    for count in 0..=max.unwrap_or(min + len) {
                        if count >= *min {
                            found.extend(&layer);
                        }
                        layer = join(layer, &once);
                    }
                    found
                }
            }
        }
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
