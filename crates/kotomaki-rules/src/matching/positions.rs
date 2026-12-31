//! 位置の集合と、文字クラスの連なりの計算。

use std::iter;
use std::ops::RangeInclusive;

use crate::model::Repeat;

/// 位置の集合。位置は1文字の番号で、本文の終わりを表す `len` までを入れられる。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct PositionSet {
    words: Vec<u64>,
    len: u32,
}

impl PositionSet {
    /// `len` 文字の本文の、空の集合を作る。
    pub fn new(len: u32) -> Self {
        Self {
            words: vec![0; len as usize / 64 + 1],
            len,
        }
    }

    /// `len` 文字の本文の、0 から `len` までのすべての位置の集合を作る。
    pub fn full(len: u32) -> Self {
        let mut set = Self::new(len);
        set.words.fill(u64::MAX);
        set.trim();
        set
    }

    /// 位置を足す。`len` より大きい位置を渡すと panic する。
    pub fn insert(&mut self, at: u32) {
        assert!(
            at <= self.len,
            "position {at} is after the end {}",
            self.len
        );
        self.words[at as usize / 64] |= 1 << (at % 64);
    }

    /// 位置が入っているかを返す。
    pub fn contains(&self, at: u32) -> bool {
        at <= self.len && self.words[at as usize / 64] >> (at % 64) & 1 == 1
    }

    /// 位置が1つもないかを返す。
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    /// 位置を昇順にたどる。
    pub fn iter(&self) -> impl Iterator<Item = u32> {
        self.words.iter().zip(0..).flat_map(|(&word, index)| {
            let mut rest = word;
            iter::from_fn(move || {
                let bit = (rest != 0).then(|| rest.trailing_zeros())?;
                rest &= rest - 1;
                Some(index * 64 + bit)
            })
        })
    }

    /// 同じ本文の集合の位置をすべて足す。
    pub fn union_with(&mut self, other: &Self) {
        debug_assert_eq!(self.len, other.len);
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word |= other;
        }
    }

    /// 同じ本文の集合にもある位置だけを残す。
    pub fn intersect_with(&mut self, other: &Self) {
        debug_assert_eq!(self.len, other.len);
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= other;
        }
    }

    /// すべての位置を `by` だけ前にずらす。0 より前になる位置は消える。
    fn moved_back(&self, by: u32) -> Self {
        let (skip, by) = (by as usize / 64, by % 64);
        let word = |at: usize| self.words.get(at + skip).copied().unwrap_or(0);
        let words = (0..self.words.len()).map(|at| word(at) >> by | word(at + 1) << 1 << (63 - by));
        Self {
            words: words.collect(),
            len: self.len,
        }
    }

    /// `len` より後ろのビットを消す。
    fn trim(&mut self) {
        let last = self.words.len() - 1;
        self.words[last] &= u64::MAX >> (63 - self.len % 64);
    }
}

/// 文字クラスの1文字を `repeat` の回数だけ並べて `ends` のどれかで終わるときの、始まりの集合を返す。
///
/// `class` は、文字クラスに当たる1文字の番号の集合とする。
pub(crate) fn run_starts(class: &PositionSet, ends: &PositionSet, repeat: Repeat) -> PositionSet {
    if repeat.min > class.len {
        return PositionSet::new(class.len);
    }
    let mut found = ends.clone();
    let mut min = repeat.min;
    let mut more = repeat
        .max
        .map_or(class.len, |max| (max - min).min(class.len));
    // 1文字ずつ進めると、位置の数の2乗になる。進む幅を2倍ずつ増やし、`run` には、幅の全体が文字クラスの始まりを入れる。
    let mut run = class.clone();
    let mut width = 1;
    while min > 0 || more > 0 {
        if min % 2 == 1 {
            found = found.moved_back(width);
            found.intersect_with(&run);
        }
        // 0 から `more` までの数は、奇数なら1つ、偶数なら2つの「0 か 1」と、残りの半分の2倍の和で、すべて作れる。
        for _ in 0..more.min(2 - more % 2) {
            let mut moved = found.moved_back(width);
            moved.intersect_with(&run);
            found.union_with(&moved);
        }
        min /= 2;
        more = more.saturating_sub(1) / 2;
        run.intersect_with(&run.moved_back(width));
        width = width.saturating_mul(2);
    }
    found
}

/// 1つの始まりから文字クラスの1文字を `repeat` の回数だけ並べたときの終わりを、連続した範囲で返す。
///
/// 終わりがなければ空の範囲を返す。
pub(crate) fn run_ends_from(
    class: &PositionSet,
    start: u32,
    repeat: Repeat,
) -> RangeInclusive<u32> {
    let limit = repeat
        .max
        .map_or(class.len, |max| start.saturating_add(max).min(class.len));
    let mut end = start;
    while end < limit {
        let members = (class.words[end as usize / 64] >> (end % 64)).trailing_ones();
        end += members;
        if members == 0 || !end.is_multiple_of(64) {
            break;
        }
    }
    start.saturating_add(repeat.min)..=end.min(limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTHS: [u32; 9] = [0, 1, 2, 63, 64, 65, 127, 128, 129];

    /// 種を固定した xorshift の乱数。
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// 位置ごとに `percent` % の割合で入れた、0 から `len` までの表。
        fn table(&mut self, len: u32, percent: u64) -> Vec<bool> {
            (0..=len).map(|_| self.next() % 100 < percent).collect()
        }
    }

    fn set(table: &[bool]) -> PositionSet {
        let mut set = PositionSet::new(table.len() as u32 - 1);
        for (at, _) in table.iter().enumerate().filter(|(_, is_in)| **is_in) {
            set.insert(at as u32);
        }
        set
    }

    /// 0 から `len` までを1つずつ調べて集合を作る。
    fn brute(len: u32, is_in: impl Fn(u32) -> bool) -> PositionSet {
        set(&(0..=len).map(is_in).collect::<Vec<_>>())
    }

    #[test]
    fn insert_contains_and_iter_agree_with_a_table() {
        let mut random = Random(1);
        for len in LENGTHS {
            for percent in [0, 5, 50, 100] {
                let table = random.table(len, percent);
                let set = set(&table);
                let expected: Vec<u32> = (0..=len).filter(|&at| table[at as usize]).collect();
                assert_eq!(set.iter().collect::<Vec<_>>(), expected, "len={len}");
                assert_eq!(set.is_empty(), expected.is_empty(), "len={len}");
                for at in 0..=len {
                    assert_eq!(set.contains(at), table[at as usize], "len={len} at={at}");
                }
            }
            assert_eq!(PositionSet::full(len), brute(len, |_| true), "len={len}");
            assert!(PositionSet::new(len).is_empty());
            assert!(!brute(len, |at| at == len).is_empty());
        }
    }

    #[test]
    #[should_panic(expected = "position 4 is after the end 3")]
    fn position_after_the_end_is_refused() {
        PositionSet::new(3).insert(4);
    }

    #[test]
    fn union_and_intersection_agree_with_a_table() {
        let mut random = Random(2);
        for len in LENGTHS {
            for percent in [10, 50, 90] {
                let (a, b) = (random.table(len, percent), random.table(len, 50));
                let mut union = set(&a);
                union.union_with(&set(&b));
                assert_eq!(union, brute(len, |at| a[at as usize] || b[at as usize]));
                let mut common = set(&a);
                common.intersect_with(&set(&b));
                assert_eq!(common, brute(len, |at| a[at as usize] && b[at as usize]));
            }
        }
    }

    #[test]
    fn runs_agree_with_trying_every_range() {
        let mut random = Random(4);
        for len in LENGTHS {
            for class_percent in [0, 50, 95, 100] {
                for position_percent in [3, 50, 100] {
                    let class = random.table(len, class_percent);
                    let positions = random.table(len, position_percent);
                    // 位置ごとの、そこから続く文字クラスの長さ。
                    let mut run = vec![0; len as usize + 1];
                    for at in (0..len as usize).rev() {
                        run[at] = if class[at] { run[at + 1] + 1 } else { 0 };
                    }
                    for (min, max) in [
                        (0, Some(0)),
                        (0, Some(1)),
                        (0, None),
                        (1, Some(1)),
                        (1, None),
                        (2, Some(5)),
                        (5, Some(12)),
                        (3, Some(u32::MAX)),
                        (63, Some(65)),
                        (64, Some(64)),
                        (100, None),
                        (u32::MAX, None),
                        (u32::MAX, Some(u32::MAX)),
                    ] {
                        let is_match = |start: u32, end: u32| {
                            start <= end
                                && end - start >= min
                                && max.is_none_or(|max| end - start <= max)
                                && end - start <= run[start as usize]
                        };
                        let repeat = Repeat { min, max };
                        let case = format!("len={len} class={class:?} {repeat:?}");
                        let (class, ends) = (set(&class), set(&positions));
                        let starts = brute(len, |start| ends.iter().any(|at| is_match(start, at)));
                        assert_eq!(run_starts(&class, &ends, repeat), starts, "{case}");
                        for start in 0..=len {
                            let found: Vec<u32> = run_ends_from(&class, start, repeat).collect();
                            let ends: Vec<u32> =
                                (0..=len).filter(|&end| is_match(start, end)).collect();
                            assert_eq!(found, ends, "{case} start={start}");
                        }
                    }
                }
            }
        }
    }
}
