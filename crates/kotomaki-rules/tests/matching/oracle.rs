//! 無作為の本文と定義で、すべての候補を調べた答えと比べる。

use std::fmt::Write as _;

use kotomaki_core::markdown::BodyProfile;
use kotomaki_core::model::TextSpan;
use kotomaki_rules::matching::match_document;
use kotomaki_rules::overlay::EntryId;

use crate::load;

const SEED: u64 = 0x6b6f_746f_6d61_6b69;
const ROUNDS: usize = 12;
const DEFINITIONS: usize = 120;
const BODIES: usize = 20;
/// 本文の1文字の数の上限。`Relation` のビットの数より小さくする。
const MAX_UNITS: usize = 14;

/// 元の書き方と、正規化した1文字。
type Letter = (&'static str, &'static str);

/// `fold=case` と `fold=kana` で同じになる文字をまとめた並び。
///
/// 範囲と種類の答えは、ここにある文字だけから求める。同じとみなす1文字の書き方は、すべて並べる。
const LETTERS: [&[Letter]; 9] = [
    &[("か", "か"), ("カ", "カ"), ("ｶ", "カ")],
    &[
        ("が", "が"),
        ("か\u{3099}", "が"),
        ("ガ", "ガ"),
        ("カ\u{3099}", "ガ"),
        ("ｶﾞ", "ガ"),
    ],
    &[("ー", "ー"), ("ｰ", "ー")],
    LATIN,
    &[("1", "1"), ("１", "1")],
    &[("葛", "葛")],
    &[("葛\u{E0100}", "葛\u{E0100}")],
    &[("a\u{0301}", "a\u{0301}")],
    &[("。", "。")],
];

/// 英数字の前後の条件がいつも効くように、どの回の文字にも入れる。
const LATIN: &[Letter] = &[("a", "a"), ("A", "A"), ("ａ", "a"), ("Ａ", "A")];

/// 本文だけに現れ、定義には書かない1文字。
const ONLY_IN_BODIES: Letter = ("葛\u{E0101}", "葛\u{E0101}");

const RANGES: [(char, char); 6] = [
    ('A', 'Z'),
    ('ａ', 'ｚ'),
    ('0', '9'),
    ('ァ', 'ヶ'),
    ('ｦ', 'ﾝ'),
    ('一', '龠'),
];

/// 文字の種類と、`LETTERS` の中でそれに当たる文字。
const KINDS: [(&str, &str); 7] = [
    (r"\d", "1１"),
    (r"\w", "かカｶがガーｰaAａＡ1１葛"),
    (r"\p{Han}", "葛"),
    (r"\p{Hiragana}", "かが"),
    (r"\p{Katakana}", "カｶガ"),
    (r"\p{Lu}", "AＡ"),
    (r"\p{P}", "。"),
];

/// 組み込みの文字クラスと、`LETTERS` の正規化した文字のうち、それに当たるもの。`any` は別に扱う。
const CLASSES: [(&str, &str); 8] = [
    ("kanji", "葛"),
    ("hiragana", "かが"),
    ("katakana", "カガー"),
    ("alpha", "aA"),
    ("digit", "1"),
    ("alnum", "aA1"),
    ("punct", "。"),
    ("any", ""),
];

struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 32) % limit as u64) as usize
    }

    fn one_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// マッチの欄と正規表現に共通の、部品の組み合わせ。
enum Tree<L> {
    Leaf(L),
    Sequence(Vec<Tree<L>>),
    Choice(Vec<Tree<L>>),
    Repeat(Box<Tree<L>>, usize, Option<usize>),
}

enum Part {
    Text(Vec<Letter>),
    Regex(Tree<RegexPart>),
    Class(&'static str, &'static str),
    /// 番号の小さい定義への参照。
    Definition(usize),
}

enum RegexPart {
    Letter(Letter),
    Dot,
    Set { negated: bool, items: Vec<SetItem> },
}

enum SetItem {
    Letter(Letter),
    Range(char, char),
    Kind {
        negated: bool,
        name: &'static str,
        letters: &'static str,
    },
}

#[derive(Clone, Copy)]
struct Folds {
    case: bool,
    kana: bool,
}

struct Definition {
    pattern: Tree<Part>,
    folds: Folds,
    boundary_none: bool,
    /// 参照する定義。
    uses: Vec<usize>,
}

/// 始まりごとの、一致しうるすべての終わり。終わり `e` をビット `e` で表す。
type Relation = Vec<u32>;

/// 1文字の番号で表した範囲。
type Span = (usize, usize);

fn has((start, end): Span, relation: &Relation) -> bool {
    relation[start] >> end & 1 == 1
}

/// `len` 文字の本文で、`matches` を満たすすべての範囲。
fn relation(len: usize, matches: impl Fn(Span) -> bool) -> Relation {
    let bit = |start, end| u32::from(matches((start, end))) << end;
    let ends = |start| (start..=len).fold(0, |ends, end| ends | bit(start, end));
    (0..=len).map(ends).collect()
}

fn then(first: &Relation, second: &Relation) -> Relation {
    let through = |&middles: &u32| {
        let middles = (0..second.len()).filter(|middle| middles >> middle & 1 == 1);
        middles.fold(0, |ends, middle| ends | second[middle])
    };
    first.iter().map(through).collect()
}

fn either(first: &Relation, second: &Relation) -> Relation {
    first.iter().zip(second).map(|(a, b)| a | b).collect()
}

impl<L> Tree<L> {
    fn random(rng: &mut Rng, depth: usize, leaf: &mut dyn FnMut(&mut Rng) -> L) -> Self {
        let kind = if depth == 0 { 0 } else { rng.below(7) };
        let mut some = |rng: &mut Rng| {
            let count = 2 + rng.below(2);
            (0..count)
                .map(|_| Self::random(rng, depth - 1, leaf))
                .collect()
        };
        match kind {
            0 | 1 => Self::Leaf(leaf(rng)),
            2 | 3 => Self::Sequence(some(rng)),
            4 => Self::Choice(some(rng)),
            _ => {
                let part = Self::random(rng, depth - 1, leaf);
                let min = rng.below(3);
                let max = (!rng.one_in(3)).then(|| min.max(1) + rng.below(3));
                Self::Repeat(Box::new(part), min, max)
            }
        }
    }

    fn render(&self, gap: &str, leaf: &dyn Fn(&L) -> String) -> String {
        let inner = |part: &Self| {
            let text = part.render(gap, leaf);
            let plain = match part {
                Self::Leaf(_) => true,
                Self::Repeat(..) => !matches!(self, Self::Repeat(..)),
                _ => false,
            };
            if plain { text } else { format!("({text})") }
        };
        let all =
            |parts: &[Self], between| parts.iter().map(inner).collect::<Vec<_>>().join(between);
        match self {
            Self::Leaf(part) => leaf(part),
            Self::Sequence(parts) => all(parts, gap),
            Self::Choice(parts) => all(parts, "|"),
            Self::Repeat(part, min, max) => {
                let max = max.map_or(String::new(), |max| max.to_string());
                format!("{}{{{min},{max}}}", inner(part))
            }
        }
    }

    fn relation(&self, len: usize, leaf: &dyn Fn(&L) -> Relation) -> Relation {
        let nothing = || relation(len, |(start, end)| start == end);
        match self {
            Self::Leaf(part) => leaf(part),
            Self::Sequence(parts) => parts.iter().fold(nothing(), |before, part| {
                then(&before, &part.relation(len, leaf))
            }),
            Self::Choice(parts) => parts.iter().fold(vec![0; len + 1], |others, part| {
                either(&others, &part.relation(len, leaf))
            }),
            Self::Repeat(part, min, max) => {
                let part = part.relation(len, leaf);
                let mut times = (0..*min).fold(nothing(), |before, _| then(&before, &part));
                let mut found = times.clone();
                // 最小の回数より後の、空でない繰り返しは、本文の文字の数を超えない。
                for _ in *min..max.unwrap_or(min + len) {
                    times = then(&times, &part);
                    found = either(&found, &times);
                }
                found
            }
        }
    }
}

impl Folds {
    fn apply(self, letter: &'static str) -> &'static str {
        match letter {
            "A" if self.case => "a",
            "カ" if self.kana => "か",
            "ガ" if self.kana => "が",
            _ => letter,
        }
    }
}

/// 結合文字を除いた文字。
fn base(letter: &str) -> &str {
    let first = letter.chars().next().unwrap();
    &letter[..first.len_utf8()]
}

impl RegexPart {
    fn random(rng: &mut Rng, palette: &[&[Letter]]) -> Self {
        match rng.below(6) {
            0..3 => Self::Letter(random_letter(rng, palette)),
            3 => Self::Dot,
            _ => {
                let count = 1 + rng.below(3);
                let items = (0..count).map(|_| SetItem::random(rng, palette)).collect();
                let negated = rng.one_in(3);
                Self::Set { negated, items }
            }
        }
    }

    fn render(&self) -> String {
        match self {
            Self::Letter((source, _)) => (*source).to_owned(),
            Self::Dot => ".".to_owned(),
            Self::Set { negated, items } => {
                let items: String = items.iter().map(SetItem::render).collect();
                format!("[{}{items}]", if *negated { "^" } else { "" })
            }
        }
    }

    /// `unit` は、`folds` を当てはめた本文の1文字。
    fn accepts(&self, unit: &str, folds: Folds) -> bool {
        match self {
            Self::Letter((_, letter)) => folds.apply(letter) == unit,
            Self::Dot => true,
            Self::Set { negated, items } => {
                items.iter().any(|item| item.accepts(unit, folds)) != *negated
            }
        }
    }
}

impl SetItem {
    fn random(rng: &mut Rng, palette: &[&[Letter]]) -> Self {
        match rng.below(4) {
            0 => {
                let (first, last) = rng.pick(&RANGES);
                Self::Range(first, last)
            }
            1 => {
                let (name, letters) = rng.pick(&KINDS);
                let negated = rng.one_in(3);
                Self::Kind {
                    negated,
                    name,
                    letters,
                }
            }
            _ => Self::Letter(random_letter(rng, palette)),
        }
    }

    fn render(&self) -> String {
        match self {
            Self::Letter((source, _)) => (*source).to_owned(),
            Self::Range(first, last) => format!("{first}-{last}"),
            Self::Kind { negated, name, .. } => {
                let (kind, rest) = name[1..].split_at(1);
                if *negated {
                    format!(r"\{}{rest}", kind.to_uppercase())
                } else {
                    (*name).to_owned()
                }
            }
        }
    }

    fn accepts(&self, unit: &str, folds: Folds) -> bool {
        // 集合の文字を1つずつ正規化した中に、`unit` があるか。
        let holds = |unit: &str, member: &dyn Fn(char) -> bool| {
            LETTERS.iter().copied().flatten().any(|(source, letter)| {
                let mut chars = source.chars();
                let source = chars.next().unwrap();
                chars.next().is_none() && member(source) && folds.apply(letter) == unit
            })
        };
        match self {
            Self::Letter((_, letter)) => folds.apply(letter) == unit,
            Self::Range(first, last) => holds(unit, &|char| (*first..=*last).contains(&char)),
            Self::Kind {
                negated, letters, ..
            } => holds(base(unit), &|char| letters.contains(char)) != *negated,
        }
    }
}

/// 定義の文法が、空の文字列に一致しうるとして断る正規表現か。
///
/// 文法は正規化する前の文字を見るので、2文字で書いた1文字を省ける形は断らない。
fn is_refused(regex: &Tree<RegexPart>) -> bool {
    match regex {
        Tree::Leaf(_) => false,
        Tree::Sequence(parts) => parts.iter().all(is_refused),
        Tree::Choice(parts) => parts.iter().any(is_refused),
        Tree::Repeat(part, min, _) => {
            let two_chars = matches!(&**part, Tree::Leaf(RegexPart::Letter((source, _)))
                if source.chars().count() == 2);
            (*min == 0 && !two_chars) || is_refused(part)
        }
    }
}

fn random_letter(rng: &mut Rng, palette: &[&[Letter]]) -> Letter {
    let same = rng.pick(palette);
    rng.pick(same)
}

impl Part {
    fn random(rng: &mut Rng, palette: &[&[Letter]], at: usize, uses: &mut Vec<usize>) -> Self {
        match rng.below(8) {
            0 | 1 => {
                let mut leaf = |rng: &mut Rng| RegexPart::random(rng, palette);
                let mut regex = Tree::random(rng, 2, &mut leaf);
                if is_refused(&regex) {
                    regex = Tree::Sequence(vec![regex, Tree::Leaf(leaf(rng))]);
                }
                Self::Regex(regex)
            }
            2 => {
                let (name, letters) = rng.pick(&CLASSES);
                Self::Class(name, letters)
            }
            3 | 4 if at > 0 => {
                let used = rng.below(at);
                uses.push(used);
                Self::Definition(used)
            }
            _ => {
                let count = 1 + rng.below(3);
                Self::Text((0..count).map(|_| random_letter(rng, palette)).collect())
            }
        }
    }

    fn render(&self) -> String {
        match self {
            Self::Text(letters) => {
                let text: String = letters.iter().map(|(source, _)| *source).collect();
                format!("\"{text}\"")
            }
            Self::Regex(regex) => format!("/{}/", regex.render("", &RegexPart::render)),
            Self::Class(name, _) => (*name).to_owned(),
            Self::Definition(at) => format!("d{at}"),
        }
    }

    /// 一致しうるすべての範囲。`found` は、番号の小さい定義の答え。
    fn relation(&self, body: &[Letter], folds: Folds, found: &[Expected]) -> Relation {
        let len = body.len();
        let units: Vec<_> = body.iter().map(|(_, unit)| folds.apply(unit)).collect();
        match self {
            Self::Text(letters) => {
                let letters = letters.iter().map(|(_, letter)| folds.apply(letter));
                let letters: Vec<_> = letters.collect();
                relation(len, |(start, end)| units[start..end] == letters)
            }
            Self::Regex(regex) => regex.relation(len, &|part| {
                relation(len, |(start, end)| {
                    end == start + 1 && part.accepts(units[start], folds)
                })
            }),
            Self::Class(name, letters) => relation(len, |(start, end)| {
                // `fold` は、組み込みの定義の領域を変えない。
                end == start + 1 && is_in_class(name, letters, body[start].1)
            }),
            Self::Definition(at) => relation(len, |span| found[*at].regions.contains(&span)),
        }
    }
}

fn is_in_class(name: &str, letters: &str, unit: &str) -> bool {
    match name {
        "any" => true,
        "kanji" => letters.contains(base(unit)),
        _ => letters.contains(unit),
    }
}

/// 1つの本文での、1つの定義の答え。
#[derive(Default, PartialEq, Debug)]
struct Expected {
    regions: Vec<Span>,
    boundary_drops: Vec<Span>,
}

impl Definition {
    fn random(rng: &mut Rng, palette: &[&[Letter]], at: usize) -> Self {
        let mut uses = Vec::new();
        let depth = 1 + rng.below(3);
        let mut leaf = |rng: &mut Rng| Part::random(rng, palette, at, &mut uses);
        let pattern = Tree::random(rng, depth, &mut leaf);
        let folds = Folds {
            case: rng.one_in(3),
            kana: rng.one_in(3),
        };
        Self {
            pattern,
            folds,
            boundary_none: rng.one_in(2),
            uses,
        }
    }

    fn render(&self, at: usize) -> String {
        let mut line = format!("d{at} : {}", self.pattern.render(" ", &Part::render));
        for (written, condition) in [
            (self.folds.case, " fold=case"),
            (self.folds.kana, " fold=kana"),
            (self.boundary_none, " boundary=none"),
        ] {
            if written {
                line.push_str(condition);
            }
        }
        line + " :\n"
    }

    fn expected(&self, body: &[Letter], found: &[Expected]) -> Expected {
        let leaf = |part: &Part| part.relation(body, self.folds, found);
        let all = self.pattern.relation(body.len(), &leaf);
        let is_alnum = |unit: &Letter| matches!(unit.1, "a" | "A" | "1");
        let mut expected = Expected::default();
        let mut start = 0;
        while start < body.len() {
            let longest = (start + 1..=body.len()).rfind(|&end| has((start, end), &all));
            let Some(end) = longest else {
                start += 1;
                continue;
            };
            let touches =
                start > 0 && is_alnum(&body[start - 1]) || end < body.len() && is_alnum(&body[end]);
            let dropped = !self.boundary_none
                && touches
                && body[start..end].iter().all(is_alnum)
                && !is_one_region(&self.pattern, (start, end), body.len(), &leaf);
            if dropped {
                expected.boundary_drops.push((start, end));
            } else {
                expected.regions.push((start, end));
            }
            start = end;
        }
        expected
    }
}

/// 一致の全体が、繰り返しの付いていない参照1つの領域になる分け方があるか。
fn is_one_region(
    pattern: &Tree<Part>,
    (start, end): Span,
    len: usize,
    leaf: &dyn Fn(&Part) -> Relation,
) -> bool {
    match pattern {
        Tree::Leaf(Part::Text(_) | Part::Regex(_)) | Tree::Repeat(..) => false,
        Tree::Leaf(part) => has((start, end), &leaf(part)),
        Tree::Choice(parts) => parts
            .iter()
            .any(|part| is_one_region(part, (start, end), len, leaf)),
        Tree::Sequence(parts) => (0..parts.len()).any(|at| {
            let is_empty = |parts: &[Tree<Part>], place| {
                let mut parts = parts.iter();
                parts.all(|part| has((place, place), &part.relation(len, leaf)))
            };
            is_one_region(&parts[at], (start, end), len, leaf)
                && is_empty(&parts[..at], start)
                && is_empty(&parts[at + 1..], end)
        }),
    }
}

/// 定義と、それが参照する定義の行。
fn written(definitions: &[Definition], at: usize) -> String {
    let mut reached = vec![at];
    let mut next = 0;
    while let Some(&at) = reached.get(next) {
        next += 1;
        for &used in &definitions[at].uses {
            if !reached.contains(&used) {
                reached.push(used);
            }
        }
    }
    let lines = reached.iter().map(|&at| definitions[at].render(at));
    lines.collect()
}

#[test]
fn random_definitions_match_the_leftmost_longest_of_every_candidate() {
    let mut rng = Rng(SEED);
    let (mut compared, mut matched, mut dropped) = (0, 0, 0);
    for round in 0..ROUNDS {
        let mut palette = vec![LATIN];
        palette.extend((0..3).map(|_| rng.pick(&LETTERS)));
        let definitions: Vec<_> = (0..DEFINITIONS)
            .map(|at| Definition::random(&mut rng, &palette, at))
            .collect();
        let bodies: Vec<Vec<Letter>> = (0..BODIES)
            .map(|_| {
                let len = 1 + rng.below(MAX_UNITS);
                let letters = (0..len).map(|_| {
                    if rng.one_in(16) {
                        ONLY_IN_BODIES
                    } else {
                        random_letter(&mut rng, &palette)
                    }
                });
                letters.collect()
            })
            .collect();
        let texts = bodies.iter().map(|body| {
            let sources = body.iter().map(|(source, _)| *source);
            sources.collect::<String>()
        });
        let texts: Vec<_> = texts.collect();

        // 参照する側を先に書く。
        let mut rules = String::new();
        for (at, definition) in definitions.iter().enumerate().rev() {
            write!(rules, "{}", definition.render(at)).unwrap();
        }
        let (list, document) = load(&rules, &texts.join("\n\n"), BodyProfile::Technical);
        let found = match_document(&document, &[list]);
        let list = found.matchers[0].list();
        let number = |entry: EntryId| {
            let entry = &list.entries[entry.0 as usize];
            let name = entry.definition.definition.name.as_str();
            name.strip_prefix('d')?.parse::<usize>().ok()
        };
        let unevaluated = found.matchers[0].unevaluated().iter();
        assert_eq!(unevaluated.filter_map(|one| number(one.entry)).count(), 0);
        assert_eq!(found.blocks.len(), BODIES);

        for ((body, text), found) in bodies.iter().zip(&texts).zip(&found.blocks) {
            let block = document.block(found.block);
            assert_eq!(block.text.as_ref().unwrap().as_str(), text);
            let mut ends = vec![0];
            for (source, _) in body {
                ends.push(ends[ends.len() - 1] + source.len());
            }
            let place = |entry, range: TextSpan| {
                let at = number(entry)?;
                let unit = |byte| {
                    ends.binary_search(&byte).unwrap_or_else(|_| {
                        let lines = written(&definitions, at);
                        panic!(
                            "d{at} の {range:?} が1文字の途中で切れている\n本文 {text:?}\n{lines}"
                        )
                    })
                };
                Some((at, (unit(range.start), unit(range.end))))
            };
            let mut actual: Vec<_> = definitions.iter().map(|_| Expected::default()).collect();
            for region in found.regions() {
                if let Some((at, span)) = place(region.entry, region.range) {
                    actual[at].regions.push(span);
                }
            }
            for drop in &found.boundary_drops {
                if let Some((at, span)) = place(drop.entry, drop.range) {
                    actual[at].boundary_drops.push(span);
                }
            }

            let mut expected = Vec::with_capacity(DEFINITIONS);
            for (at, definition) in definitions.iter().enumerate() {
                let answer = definition.expected(body, &expected);
                assert!(
                    actual[at] == answer,
                    "種 {SEED:#x} の {round} 回目の d{at} が、答えと違う\n本文 {text:?}\n{}\
                     答え {answer:?}\n照合 {:?}",
                    written(&definitions, at),
                    actual[at],
                );
                compared += 1;
                matched += usize::from(!answer.regions.is_empty());
                dropped += usize::from(!answer.boundary_drops.is_empty());
                expected.push(answer);
            }
        }
    }
    assert_eq!(compared, ROUNDS * DEFINITIONS * BODIES);
    assert!(matched * 4 > compared, "一致のある組が少ない: {matched}");
    assert!(dropped * 100 > compared, "落ちた一致が少ない: {dropped}");
}
