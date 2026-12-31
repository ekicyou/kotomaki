//! 文字クラスの正規化、大きさの上限、一致の始まりと終わりの走査。
// 探索の処理をつなぐまで、テストだけが呼ぶ。
#![allow(dead_code)]

use std::convert::Infallible;
use std::mem;
use std::ops::Range;
use std::slice;

use regex_syntax::ast::parse::Parser;
use regex_syntax::ast::{
    self, Ast, ClassBracketed, ClassSet, ClassSetItem, RepetitionKind, RepetitionRange,
};
use regex_syntax::hir::translate::Translator;
use regex_syntax::hir::{Class, ClassUnicode, ClassUnicodeRange, Hir, HirKind, Repetition};
use unicode_normalization::char::is_combining_mark;

use crate::normalize::{Folds, MarkedChars, Stream, UNASSIGNED, UnitText, normalize_char};

/// インラインコードを置き換えた記号。
const OBJECT: char = '\u{FFFC}';

/// 面16の始まり。流れの面16の文字は、割り当てた番号か `UNASSIGNED` である。
const PLANE_16: char = '\u{100000}';

/// 正規化か `fold` で変わる文字を、すべて含む範囲。
const CHANGING: [(char, char); 4] = [('A', 'Z'), ('ァ', 'ヾ'), ('０', 'ｚ'), ('ｦ', 'ﾝ')];

/// 正規表現に書かれた印付きの文字に、番号を割り当てる。`source` は、`regex_scope::check` を通った正規表現である。
pub(super) fn assign_marked(source: &str, folds: Folds, marked: &mut MarkedChars) {
    let written = Written::new(source);
    let runs = written.runs.iter().map(|(_, text)| text);
    for text in runs.chain(written.segments.iter().map(|segment| &segment.text)) {
        marked.assign(&UnitText::new(text), folds);
    }
}

/// 正規表現を、照合に渡す文字列に合わせた形に変える。印付きの文字には、先に `assign_marked` で番号を割り当てておく。
pub(super) fn translate(source: &str, folds: Folds, marked: &MarkedChars) -> Hir {
    Translation { folds, marked }.hir(&join_units(source, folds, marked))
}

fn parse(source: &str) -> Ast {
    Parser::new()
        .parse(source)
        .expect("`regex_scope::check` を通った正規表現")
}

/// 文字クラスの外の文字を、1文字ごとに流れの中の1つの文字へ置き換えた構文木。
fn join_units(source: &str, folds: Folds, marked: &MarkedChars) -> Ast {
    let mut joined = String::new();
    let mut copied = 0;
    for (range, text) in Written::new(source).runs {
        joined.push_str(&source[copied..range.start]);
        for unit in encode(&UnitText::new(&text), folds, marked) {
            regex_syntax::escape_into(unit.encode_utf8(&mut [0; 4]), &mut joined);
        }
        copied = range.end;
    }
    joined.push_str(&source[copied..]);
    parse(&joined)
}

/// 1文字ごとの、流れの中の文字。どこにも一致させない U+FFFC は、印付きでも `OBJECT` にする。
fn encode(units: &UnitText<'_>, folds: Folds, marked: &MarkedChars) -> Vec<char> {
    let stream = Stream::new(units, folds, false, marked);
    debug_assert!(!stream.text().contains(UNASSIGNED), "番号がない");
    let chars = stream.text().chars().enumerate();
    chars
        .map(|(at, c)| if units.base(at) == OBJECT { OBJECT } else { c })
        .collect()
}

/// 正規表現に書かれた文字。
#[derive(Default)]
struct Written {
    /// 文字クラスの外で、あいだに記号をはさまずに続く文字と、その場所。
    runs: Vec<(Range<usize>, String)>,
    /// 文字クラスの中の文字。
    segments: Vec<Segment>,
}

impl Written {
    fn new(source: &str) -> Self {
        let Ok(written) = ast::visit(&parse(source), Self::default());
        written
    }
}

impl ast::Visitor for Written {
    type Output = Self;
    type Err = Infallible;

    fn finish(self) -> Result<Self, Infallible> {
        Ok(self)
    }

    fn visit_pre(&mut self, ast: &Ast) -> Result<(), Infallible> {
        match ast {
            Ast::Literal(literal) => {
                let (start, end) = (literal.span.start.offset, literal.span.end.offset);
                match self.runs.last_mut() {
                    Some((range, text)) if range.end == start => {
                        range.end = end;
                        text.push(literal.c);
                    }
                    _ => self.runs.push((start..end, literal.c.into())),
                }
            }
            Ast::ClassBracketed(class) => self.segments.extend(segments(class)),
            _ => {}
        }
        Ok(())
    }
}

/// 文字クラスの中で、範囲の `-` と文字の種類で区切った文字の並び。
#[derive(Default)]
struct Segment {
    text: String,
    /// 前の区切りの最後の1文字から、この区切りの最初の1文字までが範囲のとき、書かれた両端の文字。
    range: Option<(char, char)>,
}

fn segments(class: &ClassBracketed) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut last = Segment::default();
    for item in items(class) {
        let next = match item {
            ClassSetItem::Literal(literal) => {
                last.text.push(literal.c);
                continue;
            }
            ClassSetItem::Range(range) => {
                last.text.push(range.start.c);
                Segment {
                    text: range.end.c.into(),
                    range: Some((range.start.c, range.end.c)),
                }
            }
            _ => Segment::default(),
        };
        segments.push(mem::replace(&mut last, next));
    }
    segments.push(last);
    segments
}

fn items(class: &ClassBracketed) -> &[ClassSetItem] {
    match &class.kind {
        ClassSet::Item(ClassSetItem::Union(union)) => &union.items,
        ClassSet::Item(item) => slice::from_ref(item),
        ClassSet::BinaryOp(_) => unreachable!("集合演算は `regex_scope::check` を通らない"),
    }
}

/// 前の文字とまとめて1文字になりうる文字。
fn is_mark(c: char) -> bool {
    is_combining_mark(c) || matches!(c, 'ﾞ' | 'ﾟ')
}

/// 範囲の端になる文字。濁点を結合文字に分けて書いたかなは、合成した文字を端とする。
fn endpoint(text: &str, units: &UnitText<'_>, at: usize) -> char {
    let first = text[units.span(at as u32..at as u32 + 1).start..]
        .chars()
        .next()
        .expect("1文字は空でない");
    if normalize_char(first) == first {
        units.base(at)
    } else {
        first
    }
}

struct Translation<'a> {
    folds: Folds,
    marked: &'a MarkedChars,
}

impl Translation<'_> {
    fn hir(&self, ast: &Ast) -> Hir {
        match ast {
            Ast::Literal(literal) if literal.c == OBJECT => Hir::fail(),
            Ast::Literal(literal) => Hir::literal(literal.c.to_string().into_bytes()),
            Ast::Dot(_) => self.class(&[], &[], true),
            Ast::ClassPerl(class) => {
                self.class(&[], &[ClassSetItem::Perl((**class).clone())], false)
            }
            Ast::ClassUnicode(class) => {
                self.class(&[], &[ClassSetItem::Unicode((**class).clone())], false)
            }
            Ast::ClassBracketed(class) => self.class(&segments(class), items(class), class.negated),
            Ast::Repetition(repetition) => {
                let (min, max) = match repetition.op.kind {
                    RepetitionKind::ZeroOrOne => (0, Some(1)),
                    RepetitionKind::ZeroOrMore => (0, None),
                    RepetitionKind::OneOrMore => (1, None),
                    RepetitionKind::Range(RepetitionRange::Exactly(n)) => (n, Some(n)),
                    RepetitionKind::Range(RepetitionRange::AtLeast(min)) => (min, None),
                    RepetitionKind::Range(RepetitionRange::Bounded(min, max)) => (min, Some(max)),
                };
                Hir::repetition(Repetition {
                    min,
                    max,
                    greedy: true,
                    sub: Box::new(self.hir(&repetition.ast)),
                })
            }
            Ast::Group(group) => self.hir(&group.ast),
            Ast::Alternation(branches) => {
                Hir::alternation(branches.asts.iter().map(|ast| self.hir(ast)).collect())
            }
            Ast::Concat(parts) => Hir::concat(parts.asts.iter().map(|ast| self.hir(ast)).collect()),
            Ast::Empty(_) | Ast::Flags(_) | Ast::Assertion(_) => {
                unreachable!("`regex_scope::check` を通らない")
            }
        }
    }

    /// `items` からは文字の種類だけを読む。文字と範囲は `segments` で渡す。
    fn class(&self, segments: &[Segment], items: &[ClassSetItem], negated: bool) -> Hir {
        let plane_16 = ClassUnicode::new([ClassUnicodeRange::new(PLANE_16, char::MAX)]);
        let (written, ranges) = self.written(segments);
        // 先頭の文字で判定する印付きの文字の、先頭の文字。面16の文字は、範囲でも先頭の文字で判定する。
        let mut bases = ranges.clone();
        bases.intersect(&plane_16);
        // 印のない文字と、印付きの文字の番号。
        let mut chars = ranges;
        for kind in items.iter().filter_map(|item| self.kind(item)) {
            bases.union(&kind);
            chars.union(&kind);
        }
        chars.difference(&plane_16);
        chars.union(&written);

        let numbers: Vec<_> = self
            .marked
            .iter()
            .filter(|&(number, base)| {
                (contains(&chars, number) || contains(&bases, base)) != negated
            })
            .map(|(number, _)| ClassUnicodeRange::new(number, number))
            .collect();
        if negated {
            chars.negate();
            bases.negate();
        }
        chars.difference(&plane_16);
        // `\w` のような大きな集合を2回並べず、オートマトンの大きさを半分にする。
        let mut both = chars.clone();
        both.intersect(&bases);
        chars.difference(&both);
        bases.difference(&both);
        chars.union(&ClassUnicode::new(numbers));

        let set = |set| Hir::class(Class::Unicode(set));
        let unassigned = Hir::literal(UNASSIGNED.to_string().into_bytes());
        let optional = Hir::repetition(Repetition {
            min: 0,
            max: Some(1),
            greedy: true,
            sub: Box::new(unassigned.clone()),
        });
        Hir::alternation(vec![
            set(chars),
            Hir::concat(vec![optional, set(both)]),
            Hir::concat(vec![unassigned, set(bases)]),
        ])
    }

    /// 書かれた文字の流れの中の文字と、書かれた範囲を正規化した集合。
    fn written(&self, segments: &[Segment]) -> (ClassUnicode, ClassUnicode) {
        let mut written = Vec::new();
        let mut ranges = Vec::new();
        let mut before = None;
        for segment in segments {
            let units = UnitText::new(&segment.text);
            let end_of = |at| endpoint(&segment.text, &units, at);
            if let (Some((first, last)), Some(start)) = (segment.range, before) {
                let end = end_of(0);
                // 記号どうしの範囲（`[ｱ-ﾊﾞ-ﾟ]`）と、前の文字が終わりより後ろの範囲（`[龠\u{301}-あ]`）は、前の文字から始めない。
                let (start, end) = if (is_mark(first) && is_mark(last)) || start > end {
                    (first, last)
                } else {
                    (start, end)
                };
                ranges.push(ClassUnicodeRange::new(start, end));
            }
            before = units.len().checked_sub(1).map(end_of);
            let chars = encode(&units, self.folds, self.marked).into_iter();
            written.extend(
                chars
                    .filter(|&c| c != OBJECT)
                    .map(|c| ClassUnicodeRange::new(c, c)),
            );
        }
        (
            ClassUnicode::new(written),
            self.normalize(ClassUnicode::new(ranges)),
        )
    }

    /// 文字の種類なら、正規化した集合。
    fn kind(&self, item: &ClassSetItem) -> Option<ClassUnicode> {
        let (ast, negated) = match item {
            ClassSetItem::Perl(class) => (Ast::class_perl(class.clone()), class.negated),
            ClassSetItem::Unicode(class) => (Ast::class_unicode(class.clone()), class.negated),
            _ => return None,
        };
        let hir = Translator::new()
            .translate("", &ast)
            .expect("`regex_scope::check` が確かめた文字の種類");
        let mut kind = match hir.into_kind() {
            HirKind::Class(Class::Unicode(kind)) => kind,
            // `Hir` は、1つの文字だけの種類（`\p{Zl}` など）を文字列に変える。
            HirKind::Literal(one) => {
                let one = str::from_utf8(&one.0).expect("文字の種類は Unicode の文字");
                ClassUnicode::new(one.chars().map(|c| ClassUnicodeRange::new(c, c)))
            }
            _ => ClassUnicode::empty(),
        };
        if negated {
            kind.negate();
        }
        kind = self.normalize(kind);
        if negated {
            kind.negate();
        }
        Some(kind)
    }

    /// 1文字ずつ正規化した集合。U+FFFC は除く。
    fn normalize(&self, mut set: ClassUnicode) -> ClassUnicode {
        let ranges = CHANGING.map(|(start, end)| ClassUnicodeRange::new(start, end));
        let mut changing = ClassUnicode::new(ranges);
        changing.intersect(&set);
        let changed = changing
            .iter()
            .flat_map(|range| range.start()..=range.end());
        let changed = changed
            .map(|c| self.folds.apply(normalize_char(c)))
            .map(|c| ClassUnicodeRange::new(c, c));
        set.difference(&changing);
        set.union(&ClassUnicode::new(changed));
        set.difference(&ClassUnicode::new([ClassUnicodeRange::new(OBJECT, OBJECT)]));
        set
    }
}

fn contains(set: &ClassUnicode, c: char) -> bool {
    let at = set.ranges().partition_point(|range| range.end() < c);
    set.ranges().get(at).is_some_and(|range| range.start() <= c)
}

#[cfg(test)]
mod tests {
    use regex_automata::hybrid::dfa::DFA;
    use regex_automata::nfa::thompson::NFA;
    use regex_automata::{Anchored, Input, MatchKind};

    use super::*;
    use crate::regex_scope;

    const EXACT: Folds = Folds {
        case: false,
        kana: false,
    };
    const CASE: Folds = Folds {
        case: true,
        kana: false,
    };
    const KANA: Folds = Folds {
        case: false,
        kana: true,
    };

    /// 正規表現が、本文の全体に一致しうるか。
    fn covers(source: &str, folds: Folds, body: &str, marked: &MarkedChars) -> bool {
        let nfa = NFA::compiler()
            .build_from_hir(&translate(source, folds, marked))
            .unwrap();
        let dfa = DFA::builder()
            .configure(DFA::config().match_kind(MatchKind::All))
            .build_from_nfa(nfa)
            .unwrap();
        let stream = Stream::new(&UnitText::new(body), folds, false, marked);
        let input = Input::new(stream.text()).anchored(Anchored::Yes);
        let longest = dfa.try_search_fwd(&mut dfa.create_cache(), &input).unwrap();
        longest.is_some_and(|end| end.offset() == stream.text().len())
    }

    /// `hits` の全体に一致し、`misses` の全体には一致しないことを確かめる。
    /// 本文の印付きの文字に、番号がないときとあるときの両方で調べる。
    #[track_caller]
    fn assert_covers(source: &str, folds: Folds, hits: &[&str], misses: &[&str]) {
        assert_eq!(regex_scope::check(source), Ok(()), "{source}");
        for (bodies, expected) in [(hits, true), (misses, false)] {
            for body in bodies {
                let mut marked = MarkedChars::default();
                assign_marked(source, folds, &mut marked);
                let found = covers(source, folds, body, &marked);
                assert_eq!(found, expected, "{source:?} {folds:?} {body:?}");
                marked.assign(&UnitText::new(body), folds);
                let found = covers(source, folds, body, &marked);
                assert_eq!(found, expected, "{source:?} {folds:?} {body:?} 番号あり");
            }
        }
    }

    #[test]
    fn ranges_are_normalized_char_by_char() {
        assert_covers("[Ａ-Ｚ]", EXACT, &["A", "Z", "Ｍ"], &["a", "@", "["]);
        assert_covers("[A-Z]", EXACT, &["A", "Ｚ"], &["ａ"]);
        assert_covers(
            "[ｰ-ﾝ]",
            EXACT,
            &["ー", "ｱ", "ン"],
            &["ガ", "ヲ", "ァ", "・"],
        );
        assert_covers("[ｦ-ﾝ]", EXACT, &["ヲ", "ァ", "ー", "ン"], &["ヴ", "・", "ﾞ"]);
        assert_covers("[!-～]", EXACT, &["A", "ア", "葛", "！"], &[" ", "｡", "𠮷"]);
    }

    #[test]
    fn a_mark_after_a_range_adds_one_char_and_keeps_the_end() {
        assert_covers(
            "[ｱ-ﾊﾟ]",
            EXACT,
            &["ア", "ハ", "パ", "ﾊﾟ", "ハ\u{309A}"],
            &["バ", "ヒ", "ﾟ"],
        );
        assert_covers(
            "[一-葛\u{E0100}]",
            EXACT,
            &["一", "葛", "葛\u{E0100}"],
            &["葛\u{E0101}", "一\u{E0100}", "龠", "\u{E0100}"],
        );
        assert_covers("[a-ｚ\u{301}]", EXACT, &["z", "z\u{301}"], &["a\u{301}"]);
    }

    #[test]
    fn a_mark_starting_a_range_belongs_to_the_char_before_it() {
        for source in ["[が-ヿ]", "[か\u{3099}-ヿ]"] {
            assert_covers(source, EXACT, &["が", "き", "ア", "ｶﾞ"], &["か", "あ"]);
        }
        assert_covers(
            "[e\u{301}-あ]",
            EXACT,
            &["e\u{301}", "e", "z", "あ"],
            &["a", "z\u{301}", "い"],
        );
        assert_covers(
            "[あ-ん\u{300}-\u{36F}]",
            EXACT,
            &["あ", "ん", "ん\u{300}", "\u{301}"],
            &["あ\u{300}", "ア"],
        );
    }

    #[test]
    fn a_range_of_marks_does_not_start_at_the_char_before_it() {
        assert_covers(
            "[一-龠\u{E0100}-\u{E01EF}]",
            EXACT,
            &["一", "龠", "龠\u{E0100}", "\u{E0101}"],
            &["！", "😀", "한", "龠\u{E0101}"],
        );
        assert_covers(
            "[^一-龠\u{E0100}-\u{E01EF}]",
            EXACT,
            &["！", "😀", "龠\u{E0101}"],
            &["一", "龠", "龠\u{E0100}", "\u{E0101}"],
        );
        assert_covers(
            "[a-z\u{300}-\u{36F}]",
            EXACT,
            &["z", "z\u{300}", "\u{301}"],
            &["|", "é", "z\u{301}"],
        );
        assert_covers(
            "[a\u{300}-\u{36F}]",
            EXACT,
            &["a\u{300}", "\u{300}", "\u{36F}"],
            &["a", "b"],
        );
        assert_covers(
            "[ぁ-ん\u{3099}-\u{309A}]",
            EXACT,
            &["ん", "ん\u{3099}", "\u{309A}"],
            &["ゔ"],
        );
        assert_covers(
            "[か\u{3099}-\u{309A}]",
            EXACT,
            &["が", "\u{309A}"],
            &["か", "ん"],
        );
        assert_covers("[ｱ-ﾊﾞ-ﾟ]", EXACT, &["ハ", "バ", "ﾞ", "ﾟ"], &["ン", "パ"]);
        assert_covers(
            "[\u{300}-\u{36F}\u{E0100}-\u{E01EF}]",
            EXACT,
            &["\u{301}", "\u{E0101}"],
            &["あ"],
        );
    }

    #[test]
    fn a_range_that_would_be_reversed_keeps_its_written_ends() {
        assert_covers(
            "[ワ\u{3099}-ゝ]",
            EXACT,
            &["ヷ", "゛", "ゝ"],
            &["ワ", "ん", "ゞ"],
        );
        assert_covers("[龠\u{301}-あ]", EXACT, &["龠\u{301}", "あ"], &["龠", "い"]);
    }

    #[test]
    fn decomposed_voiced_kana_in_a_class_equal_composed_ones() {
        for source in ["[は-ぱ]", "[は-は\u{309A}]"] {
            assert_covers(source, EXACT, &["は", "ば", "ぱ", "は\u{3099}"], &["ひ"]);
        }
        assert_covers("[か\u{3099}]", EXACT, &["が"], &["か", "\u{3099}"]);
        assert_covers("[ｶﾞ]", EXACT, &["ガ"], &["カ", "ﾞ"]);
        assert_covers("[ｱﾞ]", EXACT, &["ア", "ﾞ"], &["゛"]);
    }

    #[test]
    fn a_marked_char_in_a_class_is_one_char() {
        assert_covers(
            "[葛\u{E0100}]",
            EXACT,
            &["葛\u{E0100}"],
            &["葛", "葛\u{E0101}", "\u{E0100}", "\u{100000}"],
        );
        assert_covers("[\\.\u{301}]", EXACT, &[".\u{301}"], &[".", "\u{301}"]);
    }

    #[test]
    fn negation_is_taken_after_normalization() {
        assert_covers("[^Ａ]", EXACT, &["a", "Ｂ", "A\u{301}", "\n"], &["A", "Ａ"]);
        assert_covers(
            "[^葛\u{E0100}]",
            EXACT,
            &["葛", "葛\u{E0101}", "あ", "\u{100000}", "\u{10FFFF}"],
            &["葛\u{E0100}"],
        );
        assert_covers(
            r"[^\p{Han}]",
            EXACT,
            &["あ", "あ\u{E0100}"],
            &["葛", "葛\u{E0100}"],
        );
        assert_covers(
            r"[^\D５-７]",
            EXACT,
            &["0", "８", "٣", "8\u{20E3}"],
            &["5", "a", "a\u{301}", "\u{FFFC}"],
        );
    }

    #[test]
    fn character_kinds_judge_marked_chars_by_their_base() {
        assert_covers(
            r"\p{Han}",
            EXACT,
            &["葛", "葛\u{E0100}", "々"],
            &["あ", "あ\u{E0100}", "\u{E0100}", "〆"],
        );
        assert_covers(r"\d", EXACT, &["1", "１", "1\u{20E3}"], &["①", "a"]);
        assert_covers(r"\D", EXACT, &["①", "a\u{301}"], &["１", "1\u{20E3}"]);
        assert_covers(r"\s", EXACT, &["　", "\n"], &["a", "\u{FFFC}"]);
        assert_covers(r"\w", EXACT, &["ｶﾞ", "e\u{301}"], &["。", "。\u{301}"]);
        assert_covers(r"[\p{Lu}\d]", EXACT, &["Ａ", "É", "1"], &["a", "a\u{301}"]);
        assert_covers(r"\p{Zl}", EXACT, &["\u{2028}"], &["\u{2029}"]);
        assert_covers(r"[^\p{Zl}]", EXACT, &["\u{2029}"], &["\u{2028}"]);
    }

    #[test]
    fn marks_after_a_kind_in_a_class_stand_alone() {
        assert_covers(
            "[\\d\u{301}]",
            EXACT,
            &["1", "\u{301}", "1\u{301}"],
            &["a\u{301}", "\u{302}"],
        );
    }

    #[test]
    fn folds_apply_before_negation() {
        assert_covers("[Ａ-Ｃ]", CASE, &["a", "Ｂ", "c"], &["d", "a\u{301}"]);
        assert_covers("[^Ａ-Ｃ]", CASE, &["D", "a\u{301}"], &["a", "B"]);
        assert_covers(r"\p{Lu}", CASE, &["a", "É"], &["é", "1"]);
        assert_covers(r"\p{Hiragana}", KANA, &["あ", "ア", "ｶﾞ"], &["ー", "ヷ"]);
        assert_covers(r"\P{Hiragana}", KANA, &["ー", "漢"], &["あ", "ア", "ｱ"]);
        assert_covers("[^ァ-ヶ]", KANA, &["ー"], &["あ", "ア", "が"]);
        assert_covers(
            "[A\u{301}]ガ\u{301}",
            Folds {
                case: true,
                kana: true,
            },
            &["a\u{301}か\u{3099}\u{301}"],
            &["a\u{301}が", "aが\u{301}"],
        );
    }

    #[test]
    fn dot_and_negations_accept_every_unit() {
        let all = [
            "a",
            "\n",
            "\u{FFFC}",
            "葛\u{E0100}",
            "\u{FFFC}\u{301}",
            "\u{100000}",
            "\u{10FFFF}",
        ];
        assert_covers(".", EXACT, &all, &["", "aa", "葛\u{E0100}a"]);
        assert_covers("[^x]", EXACT, &all, &["x", "", "葛\u{E0100}a"]);
        assert_covers(r"\P{Han}", EXACT, &["\u{FFFC}", "\n"], &["葛"]);
        assert_covers(r"[^\s\S]", EXACT, &[], &all);
    }

    #[test]
    fn the_object_symbol_is_only_in_dot_and_negations() {
        assert_covers(r"\p{So}", EXACT, &["☆"], &["\u{FFFC}", "\u{FFFC}\u{301}"]);
        assert_covers(r"[\p{So}]", EXACT, &["☆"], &["\u{FFFC}"]);
        for source in [
            "\u{FFFC}",
            "[\u{FFFC}]",
            "[\u{FFF0}-\u{FFFD}]",
            "\u{FFFC}\u{301}",
            "[\u{FFFC}\u{301}]",
        ] {
            let bodies = ["\u{FFFC}", "\u{FFFC}\u{301}", "\u{301}"];
            assert_covers(source, EXACT, &[], &bodies);
        }
        assert_covers(r"[^\P{So}]", EXACT, &["☆"], &["\u{FFFC}", "a"]);
    }

    #[test]
    fn marked_literals_repeat_as_a_whole() {
        assert_covers(
            "葛\u{E0100}+",
            EXACT,
            &["葛\u{E0100}", "葛\u{E0100}葛\u{E0100}"],
            &["葛", "葛\u{E0100}\u{E0100}", "\u{100000}"],
        );
        assert_covers("ｶﾞ{2}", EXACT, &["ガガ", "カ\u{3099}ガ"], &["ガ"]);
        assert_covers("Ａか\u{3099}?", EXACT, &["A", "Ａが"], &["Aか", "a"]);
        assert_covers(
            "\\.\u{301}+",
            EXACT,
            &[".\u{301}.\u{301}"],
            &[".", "a\u{301}"],
        );
        assert_covers("Ａb", CASE, &["aB"], &["b"]);
    }

    #[test]
    fn marks_after_a_metacharacter_stand_alone() {
        for source in [".\u{301}", "(e)\u{301}", "e{1}\u{301}", "[e]\u{301}"] {
            assert_covers(source, EXACT, &[], &["e\u{301}", "e"]);
        }
        assert_covers(
            "(e|\u{301}\u{302}+)",
            EXACT,
            &["\u{301}\u{302}"],
            &["\u{301}"],
        );
        assert_covers(".\u{301}\u{302}?", EXACT, &["a", "a\u{301}"], &["ab"]);
    }

    #[test]
    fn repetitions_groups_and_escapes_keep_their_meaning() {
        assert_covers(
            "(魔王|勇者?)+様{0,1}",
            EXACT,
            &["魔王", "勇勇者様"],
            &["様", "魔"],
        );
        assert_covers(
            "a*b{2,}c{1,2}",
            EXACT,
            &["bbc", "aabbbcc"],
            &["bc", "bbccc"],
        );
        assert_covers(r"\(\[a-\]]\}", EXACT, &["([a-]]}"], &["(a}"]);
        assert_covers(r"[\]\-\\&]+", EXACT, &[r"]-\&"], &["["]);
        assert_covers(r"[a-]", EXACT, &["a", "-"], &["b"]);
        assert_covers(r"[a-cx-]", EXACT, &["b", "x", "-"], &["y", "d"]);
    }

    #[test]
    fn plane_16_chars_in_a_range_match_the_same_chars() {
        assert_covers(
            "[\u{100000}-\u{10000F}]",
            EXACT,
            &["\u{100000}", "\u{100005}", "\u{10000F}"],
            &["\u{100010}", "葛\u{E0100}", "a"],
        );
        assert_covers(
            "[^\u{100000}-\u{10000F}]",
            EXACT,
            &["\u{100010}"],
            &["\u{100005}"],
        );
        assert_covers("\u{100001}+", EXACT, &["\u{100001}"], &["\u{100000}"]);
        assert_covers(
            r"\p{Co}",
            EXACT,
            &["\u{100005}", "\u{E000}"],
            &["葛\u{E0100}"],
        );
    }

    #[test]
    fn numbers_of_other_definitions_do_not_change_the_result() {
        let mut marked = MarkedChars::default();
        marked.assign(&UnitText::new("あ\u{301}葛\u{E0100}\u{100000}"), EXACT);
        for (source, body, expected) in [
            (r"\p{Han}", "葛\u{E0100}", true),
            (r"\p{Han}", "あ\u{301}", false),
            ("[あ-ん]", "あ\u{301}", false),
            ("[^あ-ん]", "あ\u{301}", true),
            (r"\p{Co}", "\u{100000}", true),
            (r"\p{Co}", "葛\u{E0100}", false),
        ] {
            assert_eq!(
                covers(source, EXACT, body, &marked),
                expected,
                "{source} {body}"
            );
        }
    }

    #[test]
    fn every_changing_char_is_in_the_listed_ranges() {
        let folds = Folds {
            case: true,
            kana: true,
        };
        for c in '\0'..=char::MAX {
            if folds.apply(normalize_char(c)) != c {
                let listed = CHANGING
                    .iter()
                    .any(|&(start, end)| (start..=end).contains(&c));
                assert!(listed, "{c:?}");
            }
        }
    }

    #[test]
    fn the_deepest_nesting_is_translated() {
        let nested = |inner| format!("{}{inner}{}", "(".repeat(249), ")".repeat(249));
        assert_covers(&nested("葛\u{E0100}"), EXACT, &["葛\u{E0100}"], &["葛"]);
        assert_covers(&nested("(\u{FFFC})"), EXACT, &[], &["\u{FFFC}"]);
    }
}
