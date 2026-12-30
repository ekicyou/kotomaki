//! 定義の行のマッチの欄を読む。

use std::collections::HashSet;
use std::ops::Range;

use kotomaki_core::model::BlockKind;

use super::LineProblem;
use super::cursor::{Cursor, uint};
use super::lexer::TokenKind;
use crate::codes::{CONDITION_VALUE, LABEL_DUPLICATE, SYNTAX, UNKNOWN_BLOCK, UNKNOWN_CONDITION};
use crate::model::{
    Atom, Boundary, Condition, EndEdge, Expectation, Fold, GroupKind, Item, Name, Nth, NumberRange,
    Pattern, Repeat, Scope, Sequence, StartEdge,
};
use crate::regex_scope;

const NO_PART: &str = "ここに部品がありません。文字列 `\"…\"`、正規表現 `/…/`、定義名、\
    まとめ `(…)` のどれかを書いてください";
const EMPTY_TEXT: &str =
    "空の文字列には一致しません。`\"` のあいだに、本文の文字を1文字以上書いてください";
const QUOTE_FORM: &str = "引用＋文脈は、`<\"前\" \"引用\" \"後\">` のように、\
    3つの文字列を `<` と `>` のあいだに書いてください。前と後は `\"\"` でもかまいません";
const QUOTE_ALONE: &str = "引用＋文脈は、マッチのただ1つの部品としてだけ書けます。\
    繰り返し、ラベル、ほかの部品とは一緒に書けません";
const REPEAT_FORM: &str = "繰り返しは `{最小,最大}` の形で書いてください。\
    ちょうど4回は `{4,4}`、4回までは `{0,4}`、1回以上は `{1,}` です";
const LEVEL_FORM: &str =
    "見出しのレベルは、`level=2` のように、1 から 6 までの整数で書いてください";
const ANCHOR_FORM: &str =
    "固定ID は、`anchor=\"第1章\"` のように、`\"` で囲んだ文字列で書いてください";
const EMPTY_ANCHOR: &str = "空の固定ID を持つブロックはありません。\
    `anchor=\"第1章\"` のように、固定ID を1文字以上書いてください";
const TARGET_FORM: &str = "定義名を1つ、`suppress=人物` のように書いてください";
const RANGE_FORM: &str = "数の範囲は、`2..4`、`2..`、`..4` のどれかの形で書いてください。\
    ちょうど2は `2..2` です";
const NTH_FORM: &str = "何番目かは、`1`、`2..`、`last` のどれかの形で書いてください";
const AFTER_CONDITION: &str = "条件の後ろに書けるのは、`キー=値` の形の条件だけです。\
    部品は、すべての条件の前に書いてください。条件の値に、並び、選択、繰り返しを書くときは、\
    `not-in=(\"ー\" | \"ッ\")` のように括弧で囲んでください";

/// 条件の値を読む関数。
type ReadValue = for<'a> fn(&mut Parser<'a>) -> Result<Condition, LineProblem>;

/// 値を変えて複数書ける。
const MANY: bool = true;
/// 1回だけ書ける。
const ONCE: bool = false;

/// 条件のキーと、複数書けるかと、値の読み方。
const CONDITIONS: &[(&str, bool, ReadValue)] = &[
    ("fold", MANY, |p| {
        p.keyword(Fold::WORDS).map(Condition::Fold)
    }),
    ("boundary", ONCE, |p| {
        p.keyword(Boundary::WORDS).map(Condition::Boundary)
    }),
    ("in", MANY, |p| p.part().map(Condition::In)),
    ("not-in", MANY, |p| p.part().map(Condition::NotIn)),
    ("has", MANY, |p| p.part().map(Condition::Has)),
    ("not-has", MANY, |p| p.part().map(Condition::NotHas)),
    ("before", MANY, |p| p.part().map(Condition::Before)),
    ("not-before", MANY, |p| p.part().map(Condition::NotBefore)),
    ("after", MANY, |p| p.part().map(Condition::After)),
    ("not-after", MANY, |p| p.part().map(Condition::NotAfter)),
    ("not-preceded-by", MANY, |p| {
        p.part().map(Condition::NotPrecededBy)
    }),
    ("not-followed-by", MANY, |p| {
        p.part().map(Condition::NotFollowedBy)
    }),
    ("start", ONCE, |p| {
        p.keyword(StartEdge::WORDS).map(Condition::Start)
    }),
    ("end", ONCE, |p| {
        p.keyword(EndEdge::WORDS).map(Condition::End)
    }),
    ("length", ONCE, |p| {
        p.word(RANGE_FORM, number_range).map(Condition::Length)
    }),
    ("block", ONCE, |p| p.block().map(Condition::Block)),
    ("level", ONCE, |p| {
        p.word(LEVEL_FORM, level).map(Condition::Level)
    }),
    ("anchor", ONCE, |p| {
        let at_value = p.cursor;
        let anchor = p.cursor.text(ANCHOR_FORM)?;
        if anchor.is_empty() {
            return Err(at_value.problem(SYNTAX, EMPTY_ANCHOR));
        }
        Ok(Condition::Anchor(anchor))
    }),
    ("meta", ONCE, |p| p.cursor.filter().map(Condition::Meta)),
    ("scope", ONCE, |p| {
        p.keyword(Scope::WORDS).map(Condition::Scope)
    }),
    ("nth", ONCE, |p| p.word(NTH_FORM, nth).map(Condition::Nth)),
    ("count", ONCE, |p| {
        p.word(RANGE_FORM, number_range).map(Condition::Count)
    }),
    ("interval", ONCE, |p| {
        p.word(RANGE_FORM, number_range).map(Condition::Interval)
    }),
    ("block-nth", ONCE, |p| {
        p.word(NTH_FORM, nth).map(Condition::BlockNth)
    }),
    ("group", ONCE, |p| {
        p.keyword(GroupKind::WORDS).map(Condition::Group)
    }),
    ("expect", ONCE, |p| {
        p.keyword(Expectation::WORDS).map(Condition::Expect)
    }),
    ("force", MANY, |p| p.target().map(Condition::Force)),
    ("suppress", MANY, |p| p.target().map(Condition::Suppress)),
];

/// 括弧の入れ子の上限。構文木をたどる再帰の深さも、これで決まる。
pub(crate) const MAX_DEPTH: usize = 250;

/// マッチの欄を読んだ結果。
#[derive(Debug)]
pub(super) struct Match {
    pub(super) pattern: Pattern,
    /// 書かれた順。
    pub(super) conditions: Vec<Condition>,
    /// 部品に付けたラベル。
    pub(super) labels: HashSet<Name>,
    /// 部品と条件で使っている定義名の、行の中の範囲。書かれた順。
    pub(super) uses: Vec<Range<usize>>,
}

/// マッチの欄の全体を読む。`cursor` は空でない欄とする。
pub(super) fn parse_match(cursor: Cursor<'_>) -> Result<Match, LineProblem> {
    let mut parser = Parser::new(cursor);
    if parser.cursor.at_key() {
        let no_part = parser.cursor.problem(SYNTAX, NO_PART);
        let unknown = parser.condition().err();
        return Err(unknown
            .filter(|problem| problem.code == UNKNOWN_CONDITION)
            .unwrap_or(no_part));
    }
    let pattern = parser.parts()?;
    let conditions = parser.conditions(&pattern)?;
    Ok(Match {
        pattern,
        conditions,
        labels: parser.labels,
        uses: parser.uses,
    })
}

/// マッチの欄の読み取りの状態。
///
/// `pattern`・`sequence`・`item`・`atom`・`group` は括弧の段ごとに積まれる。最適化なしのビルドのスタックに収めるため、説明の組み立てなどは別の関数に置く。
struct Parser<'a> {
    cursor: Cursor<'a>,
    /// 今いる括弧の深さ。
    depth: usize,
    /// 部品を読み終えて、条件を読んでいる。
    in_conditions: bool,
    labels: HashSet<Name>,
    /// 付けたラベルの範囲。書かれた順。
    label_ranges: Vec<Range<usize>>,
    /// 参照した定義名の範囲。書かれた順。
    uses: Vec<Range<usize>>,
}

impl<'a> Parser<'a> {
    fn new(cursor: Cursor<'a>) -> Self {
        Self {
            cursor,
            depth: 0,
            in_conditions: false,
            labels: HashSet::new(),
            label_ranges: Vec::new(),
            uses: Vec::new(),
        }
    }

    /// 部品を、欄の終わりか最初の条件の前まで読む。
    fn parts(&mut self) -> Result<Pattern, LineProblem> {
        if self.cursor.at('<') {
            let atom = self.quote()?;
            if self.cursor.peek().is_some() && !self.cursor.at_key() {
                return Err(self.cursor.problem(SYNTAX, QUOTE_ALONE));
            }
            let item = Item {
                atom,
                repeat: None,
                label: None,
            };
            return Ok(Pattern {
                branches: vec![Sequence { items: vec![item] }],
            });
        }
        let pattern = self.pattern()?;
        if self.cursor.at(')') {
            return Err(self.cursor.problem(
                SYNTAX,
                "この `)` に対応する `(` がありません。`)` を消すか、前に `(` を書いてください",
            ));
        }
        Ok(pattern)
    }

    fn quote(&mut self) -> Result<Atom, LineProblem> {
        self.cursor.expect('<', QUOTE_FORM)?;
        let prefix = self.cursor.text(QUOTE_FORM)?;
        let at_exact = self.cursor;
        let exact = self.cursor.text(QUOTE_FORM)?;
        if exact.is_empty() {
            return Err(at_exact.problem(SYNTAX, EMPTY_TEXT));
        }
        let suffix = self.cursor.text(QUOTE_FORM)?;
        self.cursor.expect('>', QUOTE_FORM)?;
        Ok(Atom::Quote {
            prefix,
            exact,
            suffix,
        })
    }

    fn pattern(&mut self) -> Result<Pattern, LineProblem> {
        let mut branches = vec![self.sequence()?];
        while self.cursor.eat('|') {
            branches.push(self.sequence()?);
        }
        Ok(Pattern { branches })
    }

    fn sequence(&mut self) -> Result<Sequence, LineProblem> {
        let mut items = Vec::new();
        while !self.at_sequence_end() {
            items.push(self.item()?);
        }
        if items.is_empty() && !(self.depth == 0 && self.cursor.at(')')) {
            return Err(self.cursor.problem(SYNTAX, NO_PART));
        }
        Ok(Sequence { items })
    }

    fn at_sequence_end(&self) -> bool {
        self.cursor.peek().is_none()
            || self.cursor.at('|')
            || self.cursor.at(')')
            || self.cursor.at_key()
    }

    fn item(&mut self) -> Result<Item, LineProblem> {
        let outer_labels = self.label_ranges.len();
        let atom = self.atom()?;
        self.item_suffix(atom, outer_labels)
    }

    /// 部品の後ろの、繰り返しとラベル。`outer_labels` は、部品を読む前に付いていたラベルの数。
    fn item_suffix(&mut self, atom: Atom, outer_labels: usize) -> Result<Item, LineProblem> {
        let repeat = if self.cursor.at('{') {
            if let Some(range) = self.label_ranges.get(outer_labels) {
                return Err(LineProblem {
                    code: LABEL_DUPLICATE,
                    range: range.clone(),
                    message: "繰り返しの中の部品に、ラベルは付けられません。\
                              `(…){1,2}$n` のように、繰り返しの後ろに付けてください"
                        .to_owned(),
                });
            }
            Some(self.repeat()?)
        } else {
            None
        };
        let label = if self.cursor.eat('$') {
            Some(self.label()?)
        } else {
            None
        };
        Ok(Item {
            atom,
            repeat,
            label,
        })
    }

    fn label(&mut self) -> Result<Name, LineProblem> {
        if self.in_conditions {
            return Err(self.cursor.problem(
                CONDITION_VALUE,
                "条件の値の中に、ラベルは付けられません。`$` とラベルの名前を消すか、\
                 条件の前の部品に付けてください",
            ));
        }
        let at_label = self.cursor;
        let label = self
            .cursor
            .name("`$` の後ろにラベルの名前がありません。`人物$p` のように書いてください")?;
        if !self.labels.insert(label.clone()) {
            return Err(at_label.problem(
                LABEL_DUPLICATE,
                format!(
                    "同じラベル「{}」を2回付けています。部品ごとに別の名前を付けてください",
                    label.as_str()
                ),
            ));
        }
        self.label_ranges.push(at_label.range());
        Ok(label)
    }

    fn repeat(&mut self) -> Result<Repeat, LineProblem> {
        self.cursor.expect('{', REPEAT_FORM)?;
        let min = self.word(REPEAT_FORM, uint)?;
        self.cursor.expect(',', REPEAT_FORM)?;
        let max = if self.cursor.at('}') {
            None
        } else {
            let at_max = self.cursor;
            let max = self.word(REPEAT_FORM, uint)?;
            if min > max {
                return Err(at_max.problem(
                    SYNTAX,
                    format!(
                        "繰り返しの最小 {min} が、最大 {max} より大きくなっています。\
                         `{{{max},{min}}}` のように、最小を先に書いてください"
                    ),
                ));
            }
            Some(max)
        };
        self.cursor.expect('}', REPEAT_FORM)?;
        Ok(Repeat { min, max })
    }

    /// 決まった形の語。`read` は、形に合わない語の説明を返す。
    fn word<T>(
        &mut self,
        missing: &str,
        read: impl FnOnce(&str) -> Result<T, String>,
    ) -> Result<T, LineProblem> {
        let Some(TokenKind::Word(word)) = self.cursor.peek() else {
            return Err(self.cursor.problem(SYNTAX, missing));
        };
        let value = read(word).map_err(|message| self.cursor.problem(SYNTAX, message))?;
        self.cursor.bump();
        Ok(value)
    }

    fn atom(&mut self) -> Result<Atom, LineProblem> {
        match self.cursor.peek() {
            Some(TokenKind::Word(_)) => self.reference(),
            Some(TokenKind::Text(text)) if !text.is_empty() => {
                self.cursor.bump();
                Ok(Atom::Text(text.clone()))
            }
            Some(TokenKind::Regex(source)) => self.regex(source),
            Some(TokenKind::Symbol('(')) => self.group(),
            _ => Err(self.not_an_atom()),
        }
    }

    fn not_an_atom(&self) -> LineProblem {
        let message = match self.cursor.peek() {
            Some(TokenKind::Text(_)) => EMPTY_TEXT.to_owned(),
            Some(TokenKind::Symbol('<')) => QUOTE_ALONE.to_owned(),
            Some(TokenKind::Symbol('{')) => {
                "繰り返しは、部品のすぐ後ろ、ラベルの前に、1つだけ書けます。\
                 `digit{4,4}$n` のように書いてください"
                    .to_owned()
            }
            Some(TokenKind::Symbol('$')) => "ラベルは、部品と繰り返しの後ろに、1つだけ書けます。\
                 `人物$p` のように書いてください"
                .to_owned(),
            Some(TokenKind::Symbol('[')) => "属性の条件は、定義名のすぐ後ろに、1組だけ書けます。\
                 `人物[分類=\"敵\"]` のように書いてください"
                .to_owned(),
            Some(TokenKind::Symbol(symbol)) => format!(
                "「{symbol}」は、ここには書けません。\
                 文字として書くときは `\"{symbol}\"` のように囲んでください"
            ),
            _ => NO_PART.to_owned(),
        };
        self.cursor.problem(SYNTAX, message)
    }

    fn reference(&mut self) -> Result<Atom, LineProblem> {
        let range = self.cursor.range();
        let name = self.cursor.name("定義名がありません")?;
        self.uses.push(range);
        let filter = if self.cursor.at('[') {
            self.cursor.filter()?
        } else {
            Vec::new()
        };
        Ok(Atom::Reference { name, filter })
    }

    fn regex(&mut self, source: &str) -> Result<Atom, LineProblem> {
        if let Err(problems) = regex_scope::check(source) {
            let inside = self.cursor.range().start + 1;
            if let Some(problem) = problems.into_iter().next() {
                return Err(LineProblem {
                    code: problem.code,
                    range: inside + problem.range.start..inside + problem.range.end,
                    message: problem.message,
                });
            }
        }
        self.cursor.bump();
        Ok(Atom::Regex(source.to_owned()))
    }

    fn group(&mut self) -> Result<Atom, LineProblem> {
        if self.depth == MAX_DEPTH {
            return Err(self.too_deep());
        }
        self.cursor.bump();
        self.depth += 1;
        let pattern = self.pattern()?;
        self.depth -= 1;
        let unclosed = if self.cursor.at_key() {
            "条件は、括弧の中に書けません。括弧を閉じて、すべての部品の後ろに書いてください"
        } else {
            "括弧が閉じていません。まとめの終わりに `)` を書いてください"
        };
        self.cursor.expect(')', unclosed)?;
        Ok(Atom::Group(Box::new(pattern)))
    }

    fn too_deep(&self) -> LineProblem {
        self.cursor.problem(
            SYNTAX,
            format!(
                "括弧の入れ子が深すぎます。入れ子は {MAX_DEPTH} 段までです。\
                 内側を別の定義に分けて、その定義名を書いてください"
            ),
        )
    }

    /// 条件を、欄の終わりまで読む。
    fn conditions(&mut self, pattern: &Pattern) -> Result<Vec<Condition>, LineProblem> {
        self.in_conditions = true;
        let mut conditions: Vec<Condition> = Vec::new();
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        while self.cursor.peek().is_some() {
            if !self.cursor.at_key() {
                return Err(self.cursor.problem(SYNTAX, AFTER_CONDITION));
            }
            let at_key = self.cursor;
            let (condition, many) = self.condition()?;
            let key = condition.key();
            if !many && conditions.iter().any(|other| other.key() == key) {
                return Err(at_key.problem(
                    CONDITION_VALUE,
                    format!("条件 `{key}` を2回書いています。`{key}` は1回だけ書いてください"),
                ));
            }
            if !seen.insert(condition.clone()) {
                return Err(at_key.problem(
                    CONDITION_VALUE,
                    format!(
                        "同じ値の条件 `{key}` を2回書いています。\
                         片方を消すか、別の値にしてください"
                    ),
                ));
            }
            conditions.push(condition);
            keys.push(at_key);
        }
        for (condition, at_key) in conditions.iter().zip(keys) {
            if let Some(companion) = missing_companion(condition, &conditions, pattern) {
                let key = condition.key();
                return Err(at_key.problem(
                    CONDITION_VALUE,
                    format!("条件 `{key}` は、{companion}と一緒に書いてください"),
                ));
            }
        }
        Ok(conditions)
    }

    /// 1つの条件と、そのキーを複数書けるか。次が `キー=` の形のときに呼ぶ。
    fn condition(&mut self) -> Result<(Condition, bool), LineProblem> {
        let found = match self.cursor.peek() {
            Some(TokenKind::Word(word)) => CONDITIONS.iter().find(|(key, ..)| key == word),
            _ => None,
        };
        let Some(&(_, many, read)) = found else {
            return Err(self.unknown_condition());
        };
        self.cursor.bump();
        self.cursor.bump();
        if self.cursor.at_key() {
            // 値を書き忘れた条件。次の条件のキーを値として読まず、値がない誤りにする。
            self.cursor = Cursor::new(&[], self.cursor.range().start);
        }
        let condition = read(self).map_err(|mut problem| {
            if problem.code == SYNTAX {
                problem.code = CONDITION_VALUE;
            }
            problem
        })?;
        Ok((condition, many))
    }

    fn unknown_condition(&self) -> LineProblem {
        let key = match self.cursor.peek() {
            Some(TokenKind::Word(word)) => *word,
            _ => "",
        };
        let reason = if matches!(key, "when" | "speaker") {
            format!("条件のキー `{key}` は、後から足す条件のために予約してあり、まだ書けません")
        } else {
            format!("「{key}」という条件のキーはありません")
        };
        let keys = listed(CONDITIONS.iter().map(|(key, ..)| *key));
        self.cursor.problem(
            UNKNOWN_CONDITION,
            format!("{reason}。書けるキーは {keys} です"),
        )
    }

    fn keyword<T: Copy>(&mut self, words: &[(&str, T)]) -> Result<T, LineProblem> {
        let form = format!(
            "この条件に書ける値は {} です",
            listed(words.iter().map(|(word, _)| *word))
        );
        self.word(&form, |word| {
            let found = words.iter().find(|(known, _)| *known == word);
            found.map(|(_, value)| *value).ok_or_else(|| form.clone())
        })
    }

    /// 条件の値に書く部品。
    fn part(&mut self) -> Result<Atom, LineProblem> {
        let atom = self.atom()?;
        if self.cursor.eat('$') {
            self.label()?;
        }
        Ok(atom)
    }

    /// 強制・抑止する定義名。
    fn target(&mut self) -> Result<Name, LineProblem> {
        let range = self.cursor.range();
        let name = self.cursor.name(TARGET_FORM)?;
        self.uses.push(range);
        Ok(name)
    }

    fn block(&mut self) -> Result<&'static str, LineProblem> {
        let at_value = self.cursor;
        let kinds = listed(BlockKind::NAMES.iter().copied());
        let found = self.word(
            &format!("ブロックの種類は、{kinds} のどれかで書いてください"),
            |word| Ok(BlockKind::NAMES.iter().find(|name| **name == word)),
        )?;
        found.copied().ok_or_else(|| {
            at_value.problem(
                UNKNOWN_BLOCK,
                format!("この名前のブロックの種類はありません。書ける種類は {kinds} です"),
            )
        })
    }
}

/// 一緒に書く必要があるのに、書かれていないもの。
fn missing_companion(
    condition: &Condition,
    conditions: &[Condition],
    pattern: &Pattern,
) -> Option<&'static str> {
    let (found, companion) = match condition {
        Condition::Nth(_)
        | Condition::Count(_)
        | Condition::Interval(_)
        | Condition::BlockNth(_) => (
            conditions.iter().any(|c| matches!(c, Condition::Scope(_))),
            "`scope=chapter` のような、数える範囲の条件",
        ),
        Condition::Level(_) => (
            conditions.contains(&Condition::Block("heading")),
            "`block=heading` ",
        ),
        Condition::Force(_) | Condition::Suppress(_) => (
            pattern
                .branches
                .iter()
                .flat_map(|branch| &branch.items)
                .any(|item| matches!(item.atom, Atom::Quote { .. })),
            "`<\"前\" \"引用\" \"後\">` の形の引用＋文脈",
        ),
        _ => return None,
    };
    (!found).then_some(companion)
}

fn number_range(word: &str) -> Result<NumberRange, String> {
    let (min, max) = word
        .split_once("..")
        .filter(|ends| *ends != ("", ""))
        .ok_or(RANGE_FORM)?;
    let end = |digits: &str| {
        (!digits.is_empty())
            .then(|| uint(digits))
            .transpose()
            .map_err(|message| format!("{message}。{RANGE_FORM}"))
    };
    let range = NumberRange {
        min: end(min)?,
        max: end(max)?,
    };
    match range {
        NumberRange {
            min: Some(min),
            max: Some(max),
        } if min > max => Err(format!(
            "範囲の最小 {min} が、最大 {max} より大きくなっています。\
             `{max}..{min}` のように、最小を先に書いてください"
        )),
        _ => Ok(range),
    }
}

fn nth(word: &str) -> Result<Nth, String> {
    if word == "last" {
        return Ok(Nth::Last);
    }
    let (digits, nth): (_, fn(u32) -> Nth) = match word.strip_suffix("..") {
        Some(from) => (from, Nth::From),
        None => (word, Nth::Exactly),
    };
    match uint(digits) {
        Ok(0) => Err(format!("何番目かは 1 から数えます。{NTH_FORM}")),
        Ok(n) => Ok(nth(n)),
        Err(message) => Err(format!("{message}。{NTH_FORM}")),
    }
}

fn level(word: &str) -> Result<u8, String> {
    match word.as_bytes() {
        [digit @ b'1'..=b'6'] => Ok(digit - b'0'),
        _ => Err(LEVEL_FORM.to_owned()),
    }
}

fn listed<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let quoted: Vec<_> = words.map(|word| format!("`{word}`")).collect();
    quoted.join("、")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{NAME_INVALID, REGEX_SYNTAX, REGEX_UNSUPPORTED, RuleCode};
    use crate::model::{AttributeName, AttributeTest, Content, Definition};
    use crate::syntax::lexer::lex;

    const PREFIX: &str = "定義 : ";

    /// 読んだ部品と、参照の範囲が指す文字列と、読まずに残した所の始まり。
    type Parts = (Pattern, Vec<String>, usize);

    fn parse(source: &str) -> Result<Parts, LineProblem> {
        let line = format!("{PREFIX}{source}: x");
        let lexed = lex(&line);
        assert_eq!(lexed.problems, [], "{line}");
        let end = PREFIX.len() + source.len();
        let from = 2;
        let to = lexed.tokens.len() - 2;
        let mut parser = Parser::new(Cursor::new(&lexed.tokens[from..to], end));
        let pattern = parser.parts()?;
        let uses = parser
            .uses
            .iter()
            .map(|range| line[range.clone()].to_owned());
        let rest = parser.cursor.range().start - PREFIX.len();
        Ok((pattern, uses.collect(), rest))
    }

    fn pattern(source: &str) -> Pattern {
        let (pattern, _, rest) = parse(source).unwrap_or_else(|p| panic!("{source}: {p:?}"));
        assert_eq!(rest, source.len(), "{source}");
        pattern
    }

    /// 1つだけの部品。
    fn single(source: &str) -> Item {
        let mut pattern = pattern(source);
        assert_eq!(pattern.branches.len(), 1, "{source}");
        let mut branch = pattern.branches.remove(0);
        assert_eq!(branch.items.len(), 1, "{source}");
        branch.items.remove(0)
    }

    fn whole(source: &str) -> Result<(Match, Vec<String>), LineProblem> {
        let line = format!("{PREFIX}{source}: x");
        let lexed = lex(&line);
        assert_eq!(lexed.problems, [], "{line}");
        let tokens = &lexed.tokens[2..lexed.tokens.len() - 2];
        let read = parse_match(Cursor::new(tokens, PREFIX.len() + source.len()))?;
        let uses = read.uses.iter().map(|range| line[range.clone()].to_owned());
        let uses = uses.collect();
        Ok((read, uses))
    }

    fn conditions(source: &str) -> Vec<Condition> {
        let read = whole(source).unwrap_or_else(|p| panic!("{source}: {p:?}"));
        read.0.conditions
    }

    fn assert_match_problem(source: &str, code: RuleCode, at: usize, pointed: &str, hint: &str) {
        check_problem(
            whole(source).expect_err(source),
            source,
            code,
            at,
            pointed,
            hint,
        );
    }

    /// 部品 `a` の後ろに書いた条件の、値の始まりを指す誤り。
    fn assert_value_problem(key: &str, value: &str, code: RuleCode, pointed: &str, hint: &str) {
        let source = format!("a {key}={value}");
        assert_match_problem(&source, code, key.len() + 3, pointed, hint);
    }

    fn assert_problem(source: &str, code: RuleCode, at: usize, pointed: &str, hint: &str) {
        check_problem(
            parse(source).expect_err(source),
            source,
            code,
            at,
            pointed,
            hint,
        );
    }

    fn check_problem(
        problem: LineProblem,
        source: &str,
        code: RuleCode,
        at: usize,
        pointed: &str,
        hint: &str,
    ) {
        let start = PREFIX.len() + at;
        assert_eq!(problem.code, code, "{source}: {}", problem.message);
        assert_eq!(
            problem.range,
            start..start + pointed.len(),
            "{source}: {}",
            problem.message
        );
        assert!(source[at..].starts_with(pointed), "{source}");
        assert!(
            problem.message.contains(hint),
            "{source}: {}",
            problem.message
        );
    }

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn text(value: &str) -> Atom {
        Atom::Text(value.to_owned())
    }

    fn test(attribute: &str, value: Option<&str>) -> AttributeTest {
        AttributeTest {
            name: AttributeName::new(attribute).unwrap(),
            value: value.map(str::to_owned),
        }
    }

    fn reference(target: &str, filter: Vec<AttributeTest>) -> Atom {
        Atom::Reference {
            name: name(target),
            filter,
        }
    }

    fn item(atom: Atom) -> Item {
        Item {
            atom,
            repeat: None,
            label: None,
        }
    }

    fn repeated(atom: Atom, min: u32, max: Option<u32>) -> Item {
        Item {
            repeat: Some(Repeat { min, max }),
            ..item(atom)
        }
    }

    fn labeled(item: Item, label: &str) -> Item {
        Item {
            label: Some(name(label)),
            ..item
        }
    }

    fn branches(branches: Vec<Vec<Item>>) -> Pattern {
        Pattern {
            branches: branches
                .into_iter()
                .map(|items| Sequence { items })
                .collect(),
        }
    }

    fn quote(prefix: &str, exact: &str, suffix: &str) -> Atom {
        Atom::Quote {
            prefix: prefix.to_owned(),
            exact: exact.to_owned(),
            suffix: suffix.to_owned(),
        }
    }

    #[test]
    fn strings_and_regexes_are_parts() {
        assert_eq!(single(r#""勇者岡本""#), item(text("勇者岡本")));
        assert_eq!(single(r#""a\n""#), item(text("a\n")));
        let regex = Atom::Regex("[0-9]{2,4}".to_owned());
        assert_eq!(single("/[0-9]{2,4}/"), item(regex));
        assert_eq!(single(r"/a\/b/"), item(Atom::Regex(r"a\/b".to_owned())));
    }

    #[test]
    fn references_may_have_a_filter() {
        assert_eq!(single("人物"), item(reference("人物", vec![])));
        assert_eq!(
            single(r#"人物[分類="敵"]"#),
            item(reference("人物", vec![test("分類", Some("敵"))]))
        );
        assert_eq!(
            single("人物[reading]"),
            item(reference("人物", vec![test("reading", None)]))
        );
        assert_eq!(
            single(r#"body.word[分類="人物"]"#),
            item(reference("body.word", vec![test("分類", Some("人物"))]))
        );
        assert_eq!(
            single(r#"body.attr[分類="" reading "a b"="c" "1"]"#),
            item(reference(
                "body.attr",
                vec![
                    test("分類", Some("")),
                    test("reading", None),
                    test("a b", Some("c")),
                    test("1", None),
                ]
            ))
        );
        assert_eq!(
            pattern("scope when"),
            branches(vec![vec![
                item(reference("scope", vec![])),
                item(reference("when", vec![])),
            ]])
        );
    }

    #[test]
    fn sequences_bind_tighter_than_choices_and_keep_the_written_order() {
        let person = || item(reference("人物", vec![]));
        let title = || item(reference("敬称", vec![]));
        assert_eq!(
            pattern("人物 敬称"),
            branches(vec![vec![person(), title()]])
        );
        assert_eq!(
            pattern(r#""勇者岡本" | "岡本""#),
            branches(vec![vec![item(text("勇者岡本"))], vec![item(text("岡本"))]])
        );
        assert_eq!(
            pattern(r#"人物 "a" | 敬称 人物"#),
            branches(vec![
                vec![person(), item(text("a"))],
                vec![title(), person()]
            ])
        );
    }

    #[test]
    fn parentheses_make_one_part() {
        let either = || {
            Atom::Group(Box::new(branches(vec![
                vec![item(text("ー"))],
                vec![item(text("ッ"))],
            ])))
        };
        assert_eq!(single(r#"("ー" | "ッ")"#), item(either()));
        assert_eq!(
            single(r#"("ー" | "ッ"){1,2}$x"#),
            labeled(repeated(either(), 1, Some(2)), "x")
        );
        assert_eq!(
            single(r#"(("a"$x))"#),
            item(Atom::Group(Box::new(branches(vec![vec![item(
                Atom::Group(Box::new(branches(vec![vec![labeled(
                    item(text("a")),
                    "x"
                )]])))
            )]]))))
        );
    }

    #[test]
    fn repeats_have_a_minimum_and_an_optional_maximum() {
        let digit = || reference("digit", vec![]);
        assert_eq!(single("digit{2,4}"), repeated(digit(), 2, Some(4)));
        assert_eq!(single("digit { 2 , 4 }"), repeated(digit(), 2, Some(4)));
        assert_eq!(single("digit{1,}"), repeated(digit(), 1, None));
        assert_eq!(
            single("any{0,5}"),
            repeated(reference("any", vec![]), 0, Some(5))
        );
        assert_eq!(
            single("digit{0,4294967295}"),
            repeated(digit(), 0, Some(u32::MAX))
        );
        assert_eq!(
            single(r#"人物[x]{3,3}"#),
            repeated(reference("人物", vec![test("x", None)]), 3, Some(3))
        );
    }

    #[test]
    fn labels_name_the_whole_repeat() {
        assert_eq!(
            pattern(r#"digit{4,4}$n "年""#),
            branches(vec![vec![
                labeled(repeated(reference("digit", vec![]), 4, Some(4)), "n"),
                item(text("年")),
            ]])
        );
        assert_eq!(
            pattern(r#""a"$x | "b"$y ("c"$z)"#).branches.len(),
            2,
            "別のラベルは、枝の中にも括弧の中にも付けられる"
        );
    }

    #[test]
    fn quote_is_the_only_part_of_the_match() {
        assert_eq!(
            single(r#"<"勇者" "岡本" "様は">"#),
            item(quote("勇者", "岡本", "様は"))
        );
        assert_eq!(single(r#"<"" "岡本" "">"#), item(quote("", "岡本", "")));

        let only = "ただ1つの部品";
        let first = r#"<"a" "b" "c">"#;
        for next in ["{", "$", "|", r#""d""#, "<", ")", "/d/", "人物"] {
            let after = match next {
                "{" => "{1,2}",
                "$" => "$x",
                "|" => r#"| "d""#,
                "<" => first,
                _ => next,
            };
            assert_problem(&format!("{first}{after}"), SYNTAX, first.len(), next, only);
        }
        assert_problem(&format!(r#""d" {first}"#), SYNTAX, 4, "<", only);
        assert_problem(&format!(r#""d" | {first}"#), SYNTAX, 6, "<", only);
        assert_problem(&format!("({first})"), SYNTAX, 1, "<", only);
    }

    #[test]
    fn quote_needs_three_strings_and_a_quoted_text() {
        let form = r#"`<"前" "引用" "後">`"#;
        assert_problem("<>", SYNTAX, 1, ">", form);
        assert_problem(r#"<"a" "b">"#, SYNTAX, 8, ">", form);
        assert_problem(r#"<"a" "b" "c" "d">"#, SYNTAX, 13, r#""d""#, form);
        assert_problem(r#"<"a" 人物 "c">"#, SYNTAX, 5, "人物", form);
        assert_problem(r#"<"a" "b" "c""#, SYNTAX, 12, "", form);
        assert_problem(r#"<"a" "" "c">"#, SYNTAX, 5, r#""""#, "空の文字列");
    }

    #[test]
    fn parts_end_before_a_word_followed_by_an_equals_sign() {
        for (source, rest) in [
            (r#"人物 in=bracket"#, 7),
            (r#"scope scope = chapter"#, 6),
            (r#"人物 | "a"{1,2}$x nope=1"#, 20),
            (r#"<"a" "b" "c"> force=人物"#, 14),
        ] {
            assert_eq!(parse(source).unwrap().2, rest, "{source}");
        }
        let missing = "部品がありません";
        assert_problem("in=bracket", SYNTAX, 0, "in", missing);
        assert_problem(r#""a" | in=bracket"#, SYNTAX, 6, "in", missing);
        assert_problem(r#"("a" in=bracket)"#, SYNTAX, 5, "in", "括弧の中");
    }

    #[test]
    fn uses_point_at_each_name_in_the_order_of_references() {
        let source = r#"人物[分類="敵"] (甲{1,2} | (乙$p 人物)) "丙" | 丁"#;
        let (pattern, uses, _) = parse(source).unwrap();
        assert_eq!(uses, ["人物", "甲", "乙", "人物", "丁"]);
        let definition = Definition {
            name: name("定義"),
            pattern: Some(pattern),
            conditions: Vec::<Condition>::new(),
            content: Content::default(),
        };
        let references = definition.references();
        let names: Vec<_> = references.iter().map(|used| used.name.as_str()).collect();
        assert_eq!(uses, names);
    }

    #[test]
    fn a_label_is_used_once_in_a_match() {
        let hint = "2回";
        for (source, at) in [
            (r#""a"$x "b"$x"#, 10),
            (r#""a"$x | "b"$x"#, 12),
            (r#"("a"$x) "b"$x"#, 12),
            (r#""a"$x ("b"$x){1,2}"#, 11),
        ] {
            assert_problem(source, LABEL_DUPLICATE, at, "x", hint);
        }
    }

    #[test]
    fn labels_inside_a_repeat_are_problems_at_the_label() {
        let hint = "繰り返しの中";
        assert_problem(r#"("a"$x){1,2}"#, LABEL_DUPLICATE, 5, "x", hint);
        assert_problem(r#"("a"$x){1,1}"#, LABEL_DUPLICATE, 5, "x", hint);
        assert_problem(
            r#""a"$w (("b"$x "c"$y)){0,}$z"#,
            LABEL_DUPLICATE,
            12,
            "x",
            hint,
        );
        pattern(r#"("a"$x) ("b"){1,2}"#);
    }

    #[test]
    fn repeat_counts_are_checked() {
        let form = "`{4,4}`";
        assert_problem("digit{4}", SYNTAX, 7, "}", form);
        assert_problem("digit{,4}", SYNTAX, 6, ",", form);
        assert_problem("digit{}", SYNTAX, 6, "}", form);
        assert_problem("digit{1,2,3}", SYNTAX, 9, ",", form);
        assert_problem("digit{1,", SYNTAX, 8, "", form);
        assert_problem("digit{1", SYNTAX, 7, "", form);
        assert_problem(r#"digit{"1",2}"#, SYNTAX, 6, r#""1""#, form);
        assert_problem("digit{4,2}", SYNTAX, 8, "2", "最小");
        for number in ["01", "00", "-1", "１", "1..2", "x"] {
            assert_problem(&format!("a{{{number},5}}"), SYNTAX, 2, number, "整数");
            assert_problem(&format!("a{{0,{number}}}"), SYNTAX, 4, number, "整数");
        }
        for number in ["4294967296", "99999999999999999999999999"] {
            assert_problem(&format!("a{{{number},}}"), SYNTAX, 2, number, "4294967295");
            assert_problem(&format!("a{{0,{number}}}"), SYNTAX, 4, number, "4294967295");
        }
    }

    #[test]
    fn empty_strings_and_missing_parts_are_problems() {
        assert_problem(r#""a" """#, SYNTAX, 4, r#""""#, "空の文字列");
        let missing = "部品がありません";
        assert_problem("", SYNTAX, 0, "", missing);
        assert_problem("|", SYNTAX, 0, "|", missing);
        assert_problem(r#""a" |"#, SYNTAX, 5, "", missing);
        assert_problem(r#""a" || "b""#, SYNTAX, 5, "|", missing);
        assert_problem("()", SYNTAX, 1, ")", missing);
        assert_problem(r#"("a" | )"#, SYNTAX, 7, ")", missing);
    }

    #[test]
    fn unbalanced_parentheses_are_problems() {
        assert_problem(r#"("a""#, SYNTAX, 4, "", "`)`");
        assert_problem(r#"(("a") "b""#, SYNTAX, 10, "", "`)`");
        assert_problem(r#""a")"#, SYNTAX, 3, ")", "`(`");
        assert_problem(")", SYNTAX, 0, ")", "`(`");
    }

    #[test]
    fn misplaced_symbols_are_problems() {
        assert_problem("{1,2}", SYNTAX, 0, "{", "繰り返し");
        assert_problem("a{1,2}{1,2}", SYNTAX, 6, "{", "繰り返し");
        assert_problem("a$x{1,2}", SYNTAX, 3, "{", "繰り返し");
        assert_problem("$x a", SYNTAX, 0, "$", "ラベル");
        assert_problem("a$x$y", SYNTAX, 3, "$", "ラベル");
        assert_problem(r#""a"[x]"#, SYNTAX, 3, "[", "定義名");
        assert_problem("a{1,2}[x]", SYNTAX, 6, "[", "定義名");
        assert_problem(r#""a"="b""#, SYNTAX, 3, "=", "「=」");
        assert_problem("a, b", SYNTAX, 1, ",", "「,」");
        assert_problem("a > b", SYNTAX, 2, ">", "「>」");
    }

    #[test]
    fn names_and_labels_must_be_identifiers() {
        assert_problem("人物-甲", NAME_INVALID, 6, "-", "「-」");
        assert_problem("人物（敵）", NAME_INVALID, 6, "（", "半角");
        assert_problem("2..4", NAME_INVALID, 0, "2..4", "始めて");
        assert_problem("か\u{3099}", NAME_INVALID, 0, "か\u{3099}", "NFC");
        assert_problem("a$1", NAME_INVALID, 2, "1", "始めて");
        assert_problem("a$n-1", NAME_INVALID, 3, "-", "「-」");
        assert_problem("a$", SYNTAX, 2, "", "ラベル");
        assert_problem(r#"a$"x""#, SYNTAX, 2, r#""x""#, "ラベル");
    }

    #[test]
    fn filters_are_checked() {
        let form = r#"`[分類="人物" reading]`"#;
        assert_problem("a[]", SYNTAX, 2, "]", form);
        assert_problem("a[", SYNTAX, 2, "", form);
        assert_problem("a[x", SYNTAX, 3, "", form);
        assert_problem("a[x, y]", SYNTAX, 3, ",", form);
        assert_problem(r#"a[="b"]"#, SYNTAX, 2, "=", form);
        assert_problem("a[x=y]", SYNTAX, 4, "y", form);
        assert_problem("a[x=]", SYNTAX, 4, "]", form);
        assert_problem("a[x-y]", NAME_INVALID, 3, "-", "「-」");
        assert_problem(r#"a["分類"="b"]"#, SYNTAX, 2, r#""分類""#, "囲まずに");
        assert_problem(r#"a[""="b"]"#, SYNTAX, 2, r#""""#, "空");
    }

    #[test]
    fn regex_problems_point_inside_the_regex() {
        assert_problem("人物 /あ(?=b)/", REGEX_UNSUPPORTED, 11, "(?=", "");
        assert_problem("/a*/", REGEX_UNSUPPORTED, 1, "a*", "空の文字列");
        assert_problem("/い[/", REGEX_SYNTAX, 4, "[", "");
        assert_problem("//", REGEX_UNSUPPORTED, 1, "", "");
        assert_problem("/^a$/", REGEX_UNSUPPORTED, 1, "^", "");
    }

    #[test]
    fn parentheses_nest_up_to_250_levels() {
        let nested = |depth| format!("{}\"a\"{}", "(".repeat(depth), ")".repeat(depth));
        let mut atom = single(&nested(250)).atom;
        for level in 0..250 {
            let Atom::Group(mut inner) = atom else {
                panic!("{level}");
            };
            atom = inner.branches.remove(0).items.remove(0).atom;
        }
        assert_eq!(atom, text("a"));

        let hint = "250";
        assert_problem(&nested(251), SYNTAX, 250, "(", hint);
        assert_problem(&nested(100_000), SYNTAX, 250, "(", hint);
        assert_problem(&"(".repeat(100_000), SYNTAX, 250, "(", hint);
    }

    #[test]
    fn closed_parentheses_do_not_count_as_nesting() {
        let source = vec![r#"("a")"#; 300].join(" ");
        assert_eq!(pattern(&source).branches[0].items.len(), 300);
    }

    fn range(min: Option<u32>, max: Option<u32>) -> NumberRange {
        NumberRange { min, max }
    }

    #[test]
    fn every_key_reads_its_values() {
        type MakePart = fn(Atom) -> Condition;
        let parts: [(&str, MakePart); 10] = [
            ("in", Condition::In),
            ("not-in", Condition::NotIn),
            ("has", Condition::Has),
            ("not-has", Condition::NotHas),
            ("before", Condition::Before),
            ("not-before", Condition::NotBefore),
            ("after", Condition::After),
            ("not-after", Condition::NotAfter),
            ("not-preceded-by", Condition::NotPrecededBy),
            ("not-followed-by", Condition::NotFollowedBy),
        ];
        let mut cases: Vec<(String, Condition)> = Vec::new();
        for (key, make) in parts {
            let either = branches(vec![
                vec![item(text("ー"))],
                vec![repeated(reference("b", vec![]), 1, None)],
            ]);
            for (value, atom) in [
                (r#""b""#, text("b")),
                ("/b/", Atom::Regex("b".to_owned())),
                (
                    r#"bracket[kind="「」"]"#,
                    reference("bracket", vec![test("kind", Some("「」"))]),
                ),
                (r#"("ー" | b{1,})"#, Atom::Group(Box::new(either))),
            ] {
                cases.push((format!("{key}={value}"), make(atom)));
            }
        }
        for (source, condition) in [
            ("fold=case", Condition::Fold(Fold::Case)),
            ("fold=kana", Condition::Fold(Fold::Kana)),
            ("fold=long-vowel", Condition::Fold(Fold::LongVowel)),
            ("fold=variant", Condition::Fold(Fold::Variant)),
            ("boundary=none", Condition::Boundary(Boundary::None)),
            ("start=paragraph", Condition::Start(StartEdge::Paragraph)),
            ("start=sentence", Condition::Start(StartEdge::Sentence)),
            ("start=bunsetsu", Condition::Start(StartEdge::Bunsetsu)),
            ("end=paragraph", Condition::End(EndEdge::Paragraph)),
            ("end=sentence", Condition::End(EndEdge::Sentence)),
            ("length=2..4", Condition::Length(range(Some(2), Some(4)))),
            ("length=2..2", Condition::Length(range(Some(2), Some(2)))),
            ("length=2..", Condition::Length(range(Some(2), None))),
            ("length=..4", Condition::Length(range(None, Some(4)))),
            ("scope=document", Condition::Scope(Scope::Document)),
            ("scope=part", Condition::Scope(Scope::Part)),
            ("scope=chapter", Condition::Scope(Scope::Chapter)),
            ("scope=section", Condition::Scope(Scope::Section)),
            ("scope=scene", Condition::Scope(Scope::Scene)),
            ("group=term", Condition::Group(GroupKind::Term)),
            ("expect=match", Condition::Expect(Expectation::Match)),
            (r#"anchor="第1章""#, Condition::Anchor("第1章".to_owned())),
            (
                r#"meta=[status="公開" author]"#,
                Condition::Meta(vec![test("status", Some("公開")), test("author", None)]),
            ),
        ] {
            cases.push((source.to_owned(), condition));
        }
        for name in BlockKind::NAMES {
            cases.push((format!("block={name}"), Condition::Block(name)));
        }
        for (source, condition) in cases {
            assert_eq!(conditions(&format!("a {source}")), [condition], "{source}");
        }

        for (source, condition) in [
            ("nth=1", Condition::Nth(Nth::Exactly(1))),
            ("nth=2..", Condition::Nth(Nth::From(2))),
            ("nth=last", Condition::Nth(Nth::Last)),
            ("count=0..3", Condition::Count(range(Some(0), Some(3)))),
            (
                "interval=..400",
                Condition::Interval(range(None, Some(400))),
            ),
            ("block-nth=1", Condition::BlockNth(Nth::Exactly(1))),
            ("block-nth=2..", Condition::BlockNth(Nth::From(2))),
            ("block-nth=last", Condition::BlockNth(Nth::Last)),
        ] {
            assert_eq!(
                conditions(&format!("a scope=part {source}")),
                [Condition::Scope(Scope::Part), condition],
                "{source}"
            );
        }
        for level in 1..=6 {
            assert_eq!(
                conditions(&format!("a block=heading level={level}")),
                [Condition::Block("heading"), Condition::Level(level)]
            );
        }
        assert_eq!(
            conditions(r#"<"" "a" ""> force=b suppress=人物.甲"#),
            [
                Condition::Force(name("b")),
                Condition::Suppress(name("人物.甲"))
            ]
        );
    }

    #[test]
    fn a_word_is_a_key_only_before_an_equals_sign() {
        let (read, uses) = whole("scope scope = chapter in=scope").unwrap();
        assert_eq!(
            read.pattern,
            branches(vec![vec![item(reference("scope", vec![]))]])
        );
        assert_eq!(
            read.conditions,
            [
                Condition::Scope(Scope::Chapter),
                Condition::In(reference("scope", vec![]))
            ]
        );
        assert_eq!(uses, ["scope", "scope"]);
        assert_eq!(conditions("scope"), []);
    }

    #[test]
    fn a_match_returns_its_labels_and_uses_in_the_order_of_references() {
        let source = r#"<"" "a" ""> in=(甲 | 乙[x]) suppress=丙 has=丁 force=甲"#;
        let (read, uses) = whole(source).unwrap();
        assert_eq!(uses, ["甲", "乙", "丙", "丁", "甲"]);
        let definition = Definition {
            name: name("定義"),
            pattern: Some(read.pattern),
            conditions: read.conditions,
            content: Content::default(),
        };
        let references = definition.references();
        let names: Vec<_> = references.iter().map(|used| used.name.as_str()).collect();
        assert_eq!(uses, names);

        let (read, uses) = whole("人物$p 敬称$q in=b").unwrap();
        assert_eq!(read.labels, HashSet::from([name("p"), name("q")]));
        assert_eq!(uses, ["人物", "敬称", "b"]);
    }

    #[test]
    fn unknown_and_reserved_keys_are_problems_at_the_key() {
        for key in ["nope", "Fold", "preceded-by", "範囲", "when", "speaker"] {
            let source = format!("a {key}=b");
            assert_match_problem(&source, UNKNOWN_CONDITION, 2, key, "`block-nth`");
            let source = format!("{key} = b");
            assert_match_problem(&source, UNKNOWN_CONDITION, 0, key, "`block-nth`");
        }
        assert_match_problem("a when=", UNKNOWN_CONDITION, 2, "when", "予約");
        assert_match_problem("a speaker=b", UNKNOWN_CONDITION, 2, "speaker", "予約");
        assert_match_problem("in=b", SYNTAX, 0, "in", "部品がありません");
    }

    #[test]
    fn only_conditions_follow_a_condition() {
        for (source, at, pointed) in [
            ("a in=b c", 7, "c"),
            (r#"a fold=case "b""#, 12, r#""b""#),
            ("a in=b | c", 7, "|"),
            ("a in=b{1,2}", 6, "{"),
            ("a fold=case,kana", 11, ","),
            ("a in=b)", 6, ")"),
            ("a in=b c in=d", 7, "c"),
        ] {
            assert_match_problem(source, SYNTAX, at, pointed, "括弧で囲んで");
        }
    }

    #[test]
    fn a_missing_value_is_a_problem() {
        for (key, ..) in CONDITIONS {
            for next in ["", "fold=case"] {
                let source = format!("a {key}= {next}");
                let problem = whole(&source).expect_err(&source);
                assert_eq!(problem.code, CONDITION_VALUE, "{source}");
                let at = PREFIX.len() + key.len() + 4;
                assert_eq!(problem.range, at..at, "{source}");
                assert!(problem.message.contains("書"), "{source}");
            }
        }
    }

    #[test]
    fn word_values_are_checked() {
        for (key, last) in [
            ("fold", "`variant`"),
            ("boundary", "`none`"),
            ("start", "`bunsetsu`"),
            ("end", "`sentence`"),
            ("scope", "`scene`"),
            ("group", "`term`"),
            ("expect", "`match`"),
        ] {
            for value in ["nope", "Case", "章", r#""case""#, "1"] {
                assert_value_problem(key, value, CONDITION_VALUE, value, last);
            }
        }
        assert_value_problem("end", "bunsetsu", CONDITION_VALUE, "bunsetsu", "`sentence`");
    }

    #[test]
    fn unknown_block_kinds_have_their_own_code() {
        for kind in ["dialogue", "Heading", "見出し"] {
            assert_value_problem("block", kind, UNKNOWN_BLOCK, kind, "`heading`");
        }
        let quoted = r#""heading""#;
        assert_value_problem("block", quoted, CONDITION_VALUE, quoted, "`heading`");
    }

    #[test]
    fn number_values_are_checked() {
        for key in ["length", "count", "interval"] {
            for value in [
                "2", "..", "a..b", "02..4", "2..04", "-1..2", "2...4", "2..3..4", "２..４", "last",
            ] {
                assert_value_problem(key, value, CONDITION_VALUE, value, "`2..4`");
            }
            assert_value_problem(key, "4..2", CONDITION_VALUE, "4..2", "`2..4`");
            let huge = "..4294967296";
            assert_value_problem(key, huge, CONDITION_VALUE, huge, "4294967295");
            assert_value_problem(key, r#""2..4""#, CONDITION_VALUE, r#""2..4""#, "`2..4`");
        }
        for key in ["nth", "block-nth"] {
            for value in ["..2", "1..2", "01", "-1", "..", "first", "１", r#""1""#] {
                assert_value_problem(key, value, CONDITION_VALUE, value, "`last`");
            }
            for value in ["0", "0.."] {
                assert_value_problem(key, value, CONDITION_VALUE, value, "1 から数えます");
            }
            let huge = "4294967296..";
            assert_value_problem(key, huge, CONDITION_VALUE, huge, "4294967295");
        }
        for value in ["0", "7", "02", "10", "1..2", "２", r#""2""#] {
            assert_value_problem("level", value, CONDITION_VALUE, value, "1 から 6");
        }
    }

    #[test]
    fn string_filter_and_name_values_are_checked() {
        assert_value_problem("anchor", "第1章", CONDITION_VALUE, "第1章", "文字列");
        assert_value_problem("anchor", r#""""#, CONDITION_VALUE, r#""""#, "空の固定ID");
        assert_value_problem("meta", "status", CONDITION_VALUE, "status", "属性の条件");
        assert_match_problem("a meta=[]", CONDITION_VALUE, 8, "]", "属性の条件");
        assert_match_problem("a meta=[x-y]", NAME_INVALID, 9, "-", "「-」");
        for key in ["force", "suppress"] {
            assert_value_problem(key, r#""b""#, CONDITION_VALUE, r#""b""#, "定義名");
            assert_value_problem(key, "1b", NAME_INVALID, "1b", "始めて");
        }
    }

    #[test]
    fn part_values_are_checked() {
        for key in ["in", "not-followed-by"] {
            let quote = r#"<"" "b" "">"#;
            assert_value_problem(key, quote, CONDITION_VALUE, "<", "引用＋文脈");
            assert_value_problem(key, r#""""#, CONDITION_VALUE, r#""""#, "空の文字列");
            assert_value_problem(key, "| b", CONDITION_VALUE, "|", "「|」");
            assert_value_problem(key, "2..4", NAME_INVALID, "2..4", "始めて");
        }
        assert_match_problem("a in=(b", CONDITION_VALUE, 7, "", "`)`");
        assert_match_problem("a in=/b(?=c)/", REGEX_UNSUPPORTED, 7, "(?=", "");
        let deep = format!("a in={}", "(".repeat(100_000));
        assert_match_problem(&deep, CONDITION_VALUE, 255, "(", "250");
    }

    #[test]
    fn labels_are_not_allowed_in_values() {
        for (source, at) in [
            ("a in=b$x", 7),
            ("a in=(b$x)", 8),
            ("a$x in=(b$x)", 10),
            ("a in=((b | c$x){1,2})", 13),
            ("a fold=case not-has=(b$x)", 23),
        ] {
            assert_match_problem(source, CONDITION_VALUE, at, "x", "ラベル");
        }
    }

    #[test]
    fn conditions_need_their_companions() {
        for condition in ["nth=1", "count=1..", "interval=..9", "block-nth=last"] {
            let key = condition.split('=').next().unwrap();
            let source = format!("a fold=case {condition}");
            assert_match_problem(&source, CONDITION_VALUE, 12, key, "`scope=chapter`");
            conditions(&format!("a {condition} scope=part"));
        }
        assert_match_problem("a level=2", CONDITION_VALUE, 2, "level", "`block=heading`");
        let source = "a block=paragraph level=2";
        assert_match_problem(source, CONDITION_VALUE, 18, "level", "`block=heading`");
        conditions("a level=2 block=heading");
        for key in ["force", "suppress"] {
            let source = format!("a {key}=b");
            assert_match_problem(&source, CONDITION_VALUE, 2, key, "引用＋文脈");
        }
    }

    #[test]
    fn conditions_are_not_repeated() {
        for source in [
            "boundary=none boundary=none",
            "start=paragraph start=sentence",
            "end=paragraph end=sentence",
            "length=1.. length=..2",
            "block=table block=heading",
            "level=1 level=2",
            r#"anchor="b" anchor="c""#,
            "meta=[b] meta=[c]",
            "scope=part scope=scene",
            "nth=1 nth=2",
            "count=1.. count=..2",
            "interval=1.. interval=..2",
            "block-nth=1 block-nth=2",
            "group=term group=term",
            "expect=match expect=match",
        ] {
            let key = source.split('=').next().unwrap();
            let at = 2 + source.rfind(&format!(" {key}=")).unwrap() + 1;
            let source = format!("a {source}");
            assert_match_problem(&source, CONDITION_VALUE, at, key, "1回だけ");
        }

        let quote = r#"<"" "a" "">"#;
        let many = ["in", "not-in", "has", "not-has", "before", "not-before"]
            .into_iter()
            .chain(["after", "not-after", "not-preceded-by", "not-followed-by"])
            .chain(["force", "suppress"])
            .map(|key| (key, "b", "c"))
            .chain([("fold", "case", "kana")]);
        for (key, first, second) in many {
            let twice = format!("{quote} {key}={first} {key}={second}");
            assert_eq!(conditions(&twice).len(), 2, "{twice}");
            let same = format!("{twice} {key}={first}");
            let at = twice.len() + 1;
            assert_match_problem(&same, CONDITION_VALUE, at, key, "同じ値");
        }
        assert_eq!(conditions("a in=b not-in=b").len(), 2);
    }

    #[test]
    fn many_conditions_on_a_line_are_read() {
        let values: Vec<String> = (0..100_000).map(|n| format!("in=n{n}")).collect();
        let distinct = format!("a {}", values.join(" "));
        assert_eq!(conditions(&distinct).len(), values.len());
        let same = format!("{distinct} in=n0");
        assert_match_problem(&same, CONDITION_VALUE, distinct.len() + 1, "in", "同じ値");
    }
}
