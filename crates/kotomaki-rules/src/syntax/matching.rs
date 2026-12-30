//! 定義の行のマッチの欄を読む。

use std::collections::HashSet;
use std::ops::Range;

use super::LineProblem;
use super::cursor::{Cursor, uint};
use super::lexer::TokenKind;
use crate::codes::{LABEL_DUPLICATE, SYNTAX};
use crate::model::{Atom, Item, Name, Pattern, Repeat, Sequence};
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

/// 括弧の入れ子の上限。構文木をたどる再帰の深さも、これで決まる。
const MAX_DEPTH: usize = 250;

/// マッチの欄の読み取りの状態。
///
/// `pattern`・`sequence`・`item`・`atom`・`group` は括弧の段ごとに積まれる。最適化なしのビルドのスタックに収めるため、説明の組み立てなどは別の関数に置く。
struct Parser<'a> {
    cursor: Cursor<'a>,
    /// 今いる括弧の深さ。
    depth: usize,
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
        let min = self.count()?;
        self.cursor.expect(',', REPEAT_FORM)?;
        let max = if self.cursor.at('}') {
            None
        } else {
            let at_max = self.cursor;
            let max = self.count()?;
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

    fn count(&mut self) -> Result<u32, LineProblem> {
        let Some(TokenKind::Word(word)) = self.cursor.peek() else {
            return Err(self.cursor.problem(SYNTAX, REPEAT_FORM));
        };
        let count = uint(word).map_err(|message| self.cursor.problem(SYNTAX, message))?;
        self.cursor.bump();
        Ok(count)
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::{NAME_INVALID, REGEX_SYNTAX, REGEX_UNSUPPORTED, RuleCode};
    use crate::model::{AttributeName, AttributeTest, Condition, Content, Definition};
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

    fn assert_problem(source: &str, code: RuleCode, at: usize, pointed: &str, hint: &str) {
        let problem = parse(source).expect_err(source);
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
}
