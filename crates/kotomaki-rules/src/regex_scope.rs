//! 正規表現が使える範囲に収まるかを確かめる。

use std::convert::Infallible;
use std::ops::Range;

use regex_syntax::ast::parse::Parser;
use regex_syntax::ast::{
    self, AssertionKind, Ast, ClassSetItem, ClassUnicode, ClassUnicodeKind, ErrorKind, GroupKind,
    Literal, LiteralKind, Repetition, Span,
};
use regex_syntax::hir::translate::Translator;
use regex_syntax::hir::{Hir, HirKind};

use crate::codes::{REGEX_SYNTAX, REGEX_UNSUPPORTED, RuleCode};

const EMPTY_PART: &str = "正規表現に、中身のない部分があります。\
    1文字以上に一致する形を書いてください。省ける部分には `?` を付けてください";
const EMPTY_MATCH: &str = "空の文字列に一致しうる正規表現は使えません。\
    1文字以上に必ず一致する形で書いてください（`魔*` の代わりに `魔+` など）";
const UNKNOWN_KIND: &str = "`\\p{…}` の中が、文字の種類（一般カテゴリかスクリプト）の名前ではありません。\
    `\\p{Han}`、`\\p{Lu}` のように書いてください";
const KIND_FORM: &str = "文字の種類は、波括弧の中に名前だけを書いてください。\
    書ける形は `\\p{Han}`、`\\P{L}` などです";
const FLAGS: &str = "フラグ（`(?i)` など）は使えません。\
    大文字と小文字を区別しないときは、条件 `fold=case` を書いてください";

/// 正規表現の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RegexProblem {
    /// 報告の種類。
    pub code: RuleCode,
    /// 正規表現の中のバイトの範囲。
    pub range: Range<usize>,
    /// 何が誤りかと、書ける形。
    pub message: String,
}

/// 正規表現が使える範囲に収まるかを確かめ、誤りを書かれた順に返す。
pub fn check(source: &str) -> Result<(), Vec<RegexProblem>> {
    let ast = Parser::new().parse(source).map_err(|error| {
        let (code, message) = parse_error(error.kind());
        vec![problem(code, bytes(error.span()), message)]
    })?;

    let mut scope = Scope {
        source,
        problems: Vec::new(),
    };
    let Ok(()) = ast::visit(&ast, &mut scope);
    if !scope.problems.is_empty() {
        scope.problems.sort_by_key(|problem| problem.range.start);
        return Err(scope.problems);
    }

    let hir = Translator::new()
        .translate(source, &ast)
        .map_err(|error| vec![problem(REGEX_SYNTAX, bytes(error.span()), UNKNOWN_KIND)])?;
    if matches_empty(&hir) {
        return Err(vec![problem(
            REGEX_UNSUPPORTED,
            0..source.len(),
            EMPTY_MATCH,
        )]);
    }
    Ok(())
}

fn problem(code: RuleCode, range: Range<usize>, message: &str) -> RegexProblem {
    RegexProblem {
        code,
        range,
        message: message.to_owned(),
    }
}

fn bytes(span: &Span) -> Range<usize> {
    span.start.offset..span.end.offset
}

// `Properties::minimum_len` は、`[^\s\S]*` のように何にも一致しない部分の繰り返しで、0 でなく `None` を返す。
fn matches_empty(hir: &Hir) -> bool {
    match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => true,
        HirKind::Literal(_) | HirKind::Class(_) => false,
        HirKind::Repetition(repetition) => repetition.min == 0 || matches_empty(&repetition.sub),
        HirKind::Capture(capture) => matches_empty(&capture.sub),
        HirKind::Concat(parts) => parts.iter().all(matches_empty),
        HirKind::Alternation(branches) => branches.iter().any(matches_empty),
    }
}

struct Scope<'a> {
    source: &'a str,
    problems: Vec<RegexProblem>,
}

impl Scope<'_> {
    fn unsupported(&mut self, range: Range<usize>, message: &str) {
        self.problems
            .push(problem(REGEX_UNSUPPORTED, range, message));
    }

    fn literal(&mut self, literal: &Literal) {
        let message = match literal.kind {
            LiteralKind::Verbatim | LiteralKind::Meta | LiteralKind::Superfluous => return,
            LiteralKind::Octal | LiteralKind::HexFixed(_) | LiteralKind::HexBrace(_) => {
                "文字の番号（`\\x41`、`\\u{3042}` など）は使えません。文字をそのまま書いてください"
            }
            LiteralKind::Special(_) => {
                "制御文字のエスケープ（`\\t`、`\\n` など）は使えません。\
                 空白の文字は `\\s` で書いてください"
            }
        };
        self.unsupported(bytes(&literal.span), message);
    }

    fn character_kind(&mut self, class: &ClassUnicode) {
        let range = bytes(&class.span);
        match &class.kind {
            ClassUnicodeKind::OneLetter(_) | ClassUnicodeKind::NamedValue { .. } => {
                self.unsupported(range, KIND_FORM);
            }
            ClassUnicodeKind::Named(name) => {
                if !is_category_or_script(name) {
                    self.problems
                        .push(problem(REGEX_SYNTAX, range, UNKNOWN_KIND));
                }
            }
        }
    }

    fn repetition(&mut self, repetition: &Repetition) {
        let range = bytes(&repetition.op.span);
        if !repetition.greedy {
            self.unsupported(
                range,
                "最短一致（`*?`、`+?` など）は使えません。繰り返しの後ろの `?` を消してください。\
                 短く止めるときは、`「[^」]*」` のように、続けない文字を除いて書きます",
            );
        } else if self.source[range.clone()].contains(char::is_whitespace) {
            self.unsupported(
                range,
                "繰り返しの回数の中に、空白は書けません。`{2}`、`{2,}`、`{2,4}` の形で書いてください",
            );
        }
    }
}

// 名前だけで引くと二値の属性（`White_Space` など）も見つかるので、一般カテゴリとスクリプトに絞って引く。
fn is_category_or_script(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let plain = lower
        .strip_prefix("is")
        .unwrap_or(&lower)
        .replace([' ', '_', '-'], "");
    // `regex-syntax` は、名前の中の ASCII でない文字を読み飛ばす。
    name.is_ascii()
        && !matches!(plain.as_str(), "any" | "ascii" | "assigned")
        && ["gc", "sc"]
            .iter()
            .any(|property| regex_syntax::parse(&format!("\\p{{{property}={name}}}")).is_ok())
}

impl ast::Visitor for &mut Scope<'_> {
    type Output = ();
    type Err = Infallible;

    fn finish(self) -> Result<(), Infallible> {
        Ok(())
    }

    fn visit_pre(&mut self, ast: &Ast) -> Result<(), Infallible> {
        match ast {
            Ast::Dot(_)
            | Ast::ClassPerl(_)
            | Ast::ClassBracketed(_)
            | Ast::Alternation(_)
            | Ast::Concat(_) => {}
            Ast::Empty(span) => self.unsupported(bytes(span), EMPTY_PART),
            Ast::Flags(flags) => self.unsupported(bytes(&flags.span), FLAGS),
            Ast::Literal(literal) => self.literal(literal),
            Ast::Assertion(assertion) => {
                self.unsupported(bytes(&assertion.span), assertion_message(&assertion.kind));
            }
            Ast::ClassUnicode(class) => self.character_kind(class),
            Ast::Repetition(repetition) => self.repetition(repetition),
            Ast::Group(group) => {
                let start = group.span.start.offset;
                match &group.kind {
                    GroupKind::CaptureIndex(_) => {}
                    GroupKind::CaptureName { name, .. } => self.unsupported(
                        start..name.span.end.offset + 1,
                        "名前つきのグループは使えません。`(…)` で書いてください",
                    ),
                    GroupKind::NonCapturing(flags) => self.unsupported(
                        start..flags.span.end.offset + 1,
                        if flags.items.is_empty() {
                            "`(?:…)` は使えません。`(…)` で書いてください"
                        } else {
                            FLAGS
                        },
                    ),
                }
            }
        }
        Ok(())
    }

    fn visit_class_set_item_pre(&mut self, item: &ClassSetItem) -> Result<(), Infallible> {
        match item {
            // 中身のない項目は集合演算の片側にだけ現れ、集合演算の誤りになる。
            ClassSetItem::Empty(_) | ClassSetItem::Perl(_) | ClassSetItem::Union(_) => {}
            ClassSetItem::Literal(literal) => self.literal(literal),
            ClassSetItem::Range(range) => {
                self.literal(&range.start);
                self.literal(&range.end);
            }
            ClassSetItem::Ascii(class) => self.unsupported(
                bytes(&class.span),
                "`[:alpha:]` の形は使えません。`a-z` のような範囲か、\
                 `\\p{L}` のような文字の種類で書いてください",
            ),
            ClassSetItem::Unicode(class) => self.character_kind(class),
            ClassSetItem::Bracketed(class) => self.unsupported(
                bytes(&class.span),
                "文字クラスの中に、文字クラスは書けません。1つの `[…]` に並べて書いてください。\
                 文字の `[` は `\\[` と書きます",
            ),
        }
        Ok(())
    }

    fn visit_class_set_binary_op_pre(
        &mut self,
        op: &ast::ClassSetBinaryOp,
    ) -> Result<(), Infallible> {
        self.unsupported(
            op.lhs.span().end.offset..op.rhs.span().start.offset,
            "文字クラスの集合演算（`&&`、`--`、`~~`）は使えません。\
             一致させる文字を、1つの `[…]` に並べて書いてください。\
             文字の `&`、`-`、`~` は `\\&`、`\\-`、`\\~` と書きます",
        );
        Ok(())
    }
}

fn assertion_message(kind: &AssertionKind) -> &'static str {
    match kind {
        AssertionKind::StartLine | AssertionKind::StartText => {
            "先頭を表す `^`、`\\A` は使えません。\
             条件 `start=paragraph` か `start=sentence` を書いてください"
        }
        AssertionKind::EndLine | AssertionKind::EndText => {
            "末尾を表す `$`、`\\z` は使えません。\
             条件 `end=paragraph` か `end=sentence` を書いてください"
        }
        AssertionKind::WordBoundaryStartAngle | AssertionKind::WordBoundaryEndAngle => {
            "語の境界を表す `\\<`、`\\>` は使えません。\
             文字の `<`、`>` は、`\\` を付けずに書いてください"
        }
        AssertionKind::WordBoundary
        | AssertionKind::NotWordBoundary
        | AssertionKind::WordBoundaryStart
        | AssertionKind::WordBoundaryEnd
        | AssertionKind::WordBoundaryStartHalf
        | AssertionKind::WordBoundaryEndHalf => {
            "語の境界を表す `\\b`、`\\B` は使えません。\
             英数字だけの一致は、何も書かなければ、前後が英数字でないときに限られます。\
             限らないときは、条件 `boundary=none` を書いてください"
        }
    }
}

fn parse_error(kind: &ErrorKind) -> (RuleCode, &'static str) {
    let message = match kind {
        ErrorKind::UnsupportedLookAround => {
            return (
                REGEX_UNSUPPORTED,
                "先読みと後読みは使えません。前後の文字で一致を除くときは、\
                 条件 `not-preceded-by` か `not-followed-by` を書いてください",
            );
        }
        ErrorKind::UnsupportedBackreference => {
            return (
                REGEX_UNSUPPORTED,
                "後方参照（`\\1` など）は使えません。一致させる文字を、もう一度書いてください",
            );
        }
        ErrorKind::ClassEscapeInvalid => {
            "文字クラスの中に、先頭・末尾・語の境界は書けません。\
             文字、範囲、`\\d`、`\\s`、`\\w`、`\\p{…}` を書いてください"
        }
        ErrorKind::ClassRangeInvalid => {
            "文字クラスの範囲の始まりが、終わりより後の文字です。\
             `[あ-ん]` のように、文字の番号の小さいほうから書いてください"
        }
        ErrorKind::ClassRangeLiteral => {
            "文字クラスの範囲の端は、1つの文字で書いてください。文字の `-` は `\\-` と書きます"
        }
        ErrorKind::ClassUnclosed => {
            "`[` に対応する `]` がありません。`[あ-ん]` の形で書いてください。\
             文字の `[` は `\\[` と書きます"
        }
        ErrorKind::EscapeHexEmpty
        | ErrorKind::EscapeHexInvalid
        | ErrorKind::EscapeHexInvalidDigit => {
            "文字の番号の書き方が正しくありません。番号は使えないので、文字をそのまま書いてください"
        }
        ErrorKind::EscapeUnexpectedEof => {
            "`\\` で始まるエスケープが、途中で終わっています。文字の `\\` は `\\\\` と書きます"
        }
        ErrorKind::EscapeUnrecognized => {
            "知らないエスケープです。`\\` の後ろには、`.` や `*` などの記号か、\
             `d`、`s`、`w`、`p{…}` とその大文字を書いてください"
        }
        ErrorKind::FlagDanglingNegation
        | ErrorKind::FlagDuplicate { .. }
        | ErrorKind::FlagRepeatedNegation { .. }
        | ErrorKind::FlagUnexpectedEof
        | ErrorKind::FlagUnrecognized
        | ErrorKind::GroupNameDuplicate { .. }
        | ErrorKind::GroupNameEmpty
        | ErrorKind::GroupNameInvalid
        | ErrorKind::GroupNameUnexpectedEof => {
            "`(?` で始まる形は使えません。グループは `(…)` で書いてください。\
             文字の `?` は `\\?` と書きます"
        }
        ErrorKind::GroupUnclosed => {
            "`(` に対応する `)` がありません。`(…)` の形で書いてください。\
             文字の `(` は `\\(` と書きます"
        }
        ErrorKind::GroupUnopened => {
            "`)` に対応する `(` がありません。`(…)` の形で書いてください。\
             文字の `)` は `\\)` と書きます"
        }
        ErrorKind::NestLimitExceeded(_) => {
            "入れ子が深すぎます。括弧と繰り返しの入れ子を、250段までに減らしてください"
        }
        ErrorKind::RepetitionCountInvalid => {
            "繰り返しの最小の回数が、最大の回数より大きくなっています。\
             `{2,4}` のように、最小、最大の順に書いてください"
        }
        ErrorKind::RepetitionCountDecimalEmpty => {
            "繰り返しの最小の回数がありません。`{2}`、`{2,}`、`{0,3}` の形で書いてください。\
             文字の `{` は `\\{` と書きます"
        }
        ErrorKind::DecimalInvalid => {
            "繰り返しの回数が大きすぎます。4294967295 までの数で書いてください"
        }
        ErrorKind::RepetitionCountUnclosed => {
            "`{` で始まる繰り返しの形が正しくありません。`{2}`、`{2,}`、`{2,4}` の形で書いてください。\
             文字の `{` は `\\{` と書きます"
        }
        ErrorKind::RepetitionMissing => {
            "繰り返す対象がありません。`魔*` のように、文字やグループの後ろに書いてください。\
             文字の `*`、`+`、`?`、`{` は `\\*`、`\\+`、`\\?`、`\\{` と書きます"
        }
        ErrorKind::SpecialWordBoundaryUnclosed
        | ErrorKind::SpecialWordBoundaryUnrecognized
        | ErrorKind::SpecialWordOrRepetitionUnexpectedEof => {
            "語の境界を表す `\\b{…}` は使えません。`\\b{…}` を消してください"
        }
        ErrorKind::UnicodeClassInvalid => KIND_FORM,
        _ => {
            "正規表現の書き方が正しくありません。文字、`[…]`、`(…)`、`|`、`?`、`*`、`+`、`{2,4}` で書いてください"
        }
    };
    (REGEX_SYNTAX, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `before`＋`bad`＋`after` の誤りが、`bad` の場所だけを指すことを確かめる。
    #[track_caller]
    fn assert_problem(code: RuleCode, [before, bad, after]: [&str; 3], advice: &str) {
        let source = format!("{before}{bad}{after}");
        let problems = check(&source).expect_err(&source);
        assert_eq!(problems.len(), 1, "{source}: {problems:?}");
        let problem = &problems[0];
        assert_eq!(problem.code, code, "{source}: {problem:?}");
        assert_eq!(
            problem.range,
            before.len()..before.len() + bad.len(),
            "{source}: {problem:?}"
        );
        assert!(problem.message.contains(advice), "{source}: {problem:?}");
    }

    #[test]
    fn everything_in_the_list_is_accepted() {
        for source in [
            "勇者岡本",
            r"\.\*\+\?\(\)\[\]\{\}\|\\\^\$\/\-\&\~\#",
            "/",
            "魔.城",
            "[あ-んー]",
            "[^、。]",
            r"[\]\-\^]",
            r"[\d\s\w\D\S\W\p{Han}\P{Lu}]",
            r"\d\D\s\S\w\W",
            r"\p{L}\p{Lu}\p{Uppercase_Letter}\p{Han}\p{Hiragana}\P{Katakana}\p{Sc}",
            "魔王|勇者|岡本",
            "((魔)王)",
            "魔?王",
            "魔*王",
            "魔+",
            "[0-9]{2}",
            "[0-9]{2,}",
            "[0-9]{2,4}",
            "(魔王|勇者){1,3}",
        ] {
            assert_eq!(check(source), Ok(()), "{source}");
        }
    }

    #[test]
    fn look_around_and_backreferences_are_unsupported() {
        for (parts, advice) in [
            (["岡本", "(?=", "様)"], "not-followed-by"),
            (["岡本", "(?!", "様)"], "not-followed-by"),
            (["", "(?<=", "勇者)岡本"], "not-preceded-by"),
            (["", "(?<!", "勇者)岡本"], "not-preceded-by"),
            (["(魔)", r"\1", "王"], "後方参照"),
            (["(魔)", r"\9", ""], "後方参照"),
        ] {
            assert_problem(REGEX_UNSUPPORTED, parts, advice);
        }
    }

    #[test]
    fn anchors_and_boundaries_are_unsupported_and_name_the_condition() {
        for (parts, advice) in [
            (["", "^", "魔王"], "start=paragraph"),
            (["", r"\A", "魔王"], "start=paragraph"),
            (["魔王", "$", ""], "end=paragraph"),
            (["魔王", r"\z", ""], "end=paragraph"),
            (["魔", r"\b", "王"], "boundary=none"),
            (["魔", r"\B", "王"], "boundary=none"),
            (["魔", r"\b{start}", "王"], "boundary=none"),
            (["魔", r"\b{end}", "王"], "boundary=none"),
            (["魔", r"\b{start-half}", "王"], "boundary=none"),
            (["魔", r"\b{end-half}", "王"], "boundary=none"),
            (["魔", r"\<", "王"], "`<`"),
            (["魔", r"\>", "王"], "`>`"),
        ] {
            assert_problem(REGEX_UNSUPPORTED, parts, advice);
        }
    }

    #[test]
    fn flags_and_special_groups_are_unsupported() {
        for (parts, advice) in [
            (["魔", "(?i)", "王"], "fold=case"),
            (["魔", "(?i-s)", "王"], "fold=case"),
            (["魔", "(?x)", " 王 # 注"], "フラグ"),
            (["魔", "(?i:", "王)"], "fold=case"),
            (["魔", "(?:", "王)"], "`(…)`"),
            (["魔", "(?<名>", "王)"], "`(…)`"),
            (["魔", "(?P<name>", "王)"], "`(…)`"),
        ] {
            assert_problem(REGEX_UNSUPPORTED, parts, advice);
        }
    }

    #[test]
    fn lazy_repetitions_are_unsupported() {
        for bad in ["??", "*?", "+?", "{2}?", "{2,}?", "{2,4}?"] {
            assert_problem(REGEX_UNSUPPORTED, ["魔", bad, "王"], "最短一致");
        }
    }

    #[test]
    fn spaces_in_a_count_are_unsupported() {
        for bad in ["{ 2}", "{2, 4}", "{2 ,}", "{2\u{3000}}"] {
            assert_problem(REGEX_UNSUPPORTED, ["魔", bad, "王"], "`{2,4}`");
        }
    }

    #[test]
    fn set_operations_and_nested_classes_are_unsupported() {
        for (parts, advice) in [
            (["[あ-ん", "&&", "い]"], "集合演算"),
            (["[あ-ん", "--", "い]"], "集合演算"),
            (["[^あ-ん", "~~", "い]"], "集合演算"),
            (["[あ", "[いう]", "え]"], r"`\[`"),
            (["[", "[:alpha:]", "あ]"], r"`\p{L}`"),
            (["[あ", "[:^digit:]", "]"], r"`\p{L}`"),
        ] {
            assert_problem(REGEX_UNSUPPORTED, parts, advice);
        }
    }

    #[test]
    fn character_numbers_and_control_escapes_are_unsupported() {
        for bad in [r"\x41", r"\x{3042}", r"\u3042", r"\u{3042}", r"\U00003042"] {
            assert_problem(REGEX_UNSUPPORTED, ["魔", bad, "王"], "そのまま");
        }
        for bad in [r"\a", r"\f", r"\t", r"\n", r"\r", r"\v"] {
            assert_problem(REGEX_UNSUPPORTED, ["魔", bad, "王"], r"`\s`");
        }
        assert_problem(REGEX_UNSUPPORTED, ["[あ", r"\t", "]"], r"`\s`");
        assert_problem(REGEX_UNSUPPORTED, ["[", r"\u{3041}", "-ん]"], "そのまま");
        assert_problem(REGEX_UNSUPPORTED, ["[ぁ-", r"\u{3093}", "]"], "そのまま");
    }

    #[test]
    fn character_kinds_are_written_as_one_name_in_braces() {
        for bad in [
            r"\pL",
            r"\PL",
            r"\p{Script=Han}",
            r"\p{sc:Han}",
            r"\p{gc!=L}",
            r"\p{scx=Han}",
        ] {
            assert_problem(REGEX_UNSUPPORTED, ["魔", bad, "王"], r"`\p{Han}`");
            assert_problem(REGEX_UNSUPPORTED, ["[魔", bad, "王]"], r"`\p{Han}`");
        }
    }

    #[test]
    fn unknown_character_kinds_are_syntax_errors() {
        for bad in [
            r"\p{Kanji}",
            r"\P{}",
            r"\p{漢字}",
            r"\p{Han漢字}",
            r"\p{Alphabetic}",
            r"\p{White_Space}",
            r"\p{space}",
            r"\p{Any}",
            r"\p{is_ASCII}",
            r"\p{assigned}",
        ] {
            assert_problem(REGEX_SYNTAX, ["魔", bad, "王"], r"`\p{Han}`");
            assert_problem(REGEX_SYNTAX, ["[魔", bad, "王]"], r"`\p{Han}`");
        }
    }

    #[test]
    fn broken_expressions_are_syntax_errors() {
        for (parts, advice) in [
            (["魔", "(", "王"], r"`\(`"),
            (["魔", ")", "王"], r"`\)`"),
            (["魔", "[", "王"], r"`\[`"),
            (["魔[", "ん-あ", "]"], "小さい"),
            (["魔[", r"\d", "-あ]"], r"`\-`"),
            (["魔[", r"\b", "]"], "文字クラス"),
            (["", "", "*王"], r"`\*`"),
            (["魔|", "", "+"], r"`\*`"),
            (["魔{", "", "王}"], r"`\{`"),
            (["魔", "{2", ""], r"`\{`"),
            (["魔", "{4,2}", ""], "最小"),
            (["魔{", "99999999999", "}"], "大きすぎ"),
            (["魔", r"\q", "王"], "記号"),
            (["魔", r"\王", ""], "記号"),
            (["魔", r"\", ""], r"`\\`"),
            ([r"魔\x{", "g", "}"], "そのまま"),
            (["魔(?", "z", ")"], "`(…)`"),
            (["魔(?<", "1", ">王)"], "`(…)`"),
            ([r"魔\b{", "word", "}"], "境界"),
        ] {
            assert_problem(REGEX_SYNTAX, parts, advice);
        }
    }

    #[test]
    fn a_count_needs_its_minimum() {
        assert_problem(REGEX_SYNTAX, ["魔{", "", ",3}"], "`{0,3}`");
        assert_problem(REGEX_SYNTAX, ["魔{", "", "}"], "`{0,3}`");
    }

    #[test]
    fn deep_nesting_is_an_error_and_not_a_crash() {
        let nested = |depth: usize| format!("{}魔{}", "(".repeat(depth), ")".repeat(depth));
        assert_eq!(check(&nested(250)), Ok(()));
        for depth in [251, 100_000] {
            let problems = check(&nested(depth)).unwrap_err();
            assert_eq!(problems[0].code, REGEX_SYNTAX);
            assert!(problems[0].message.contains("250"));
        }
    }

    #[test]
    fn what_can_match_the_empty_string_is_unsupported() {
        for source in [
            "魔?",
            "魔*",
            "魔{0,2}",
            "魔{0}",
            "(魔?)(王*)",
            "魔王|勇?",
            "(魔?)+",
            r"[^\s\S]*",
            r"魔|[^\d\D]?",
        ] {
            assert_problem(REGEX_UNSUPPORTED, ["", source, ""], "1文字以上");
        }
        for source in ["魔?王", "(魔?|勇)王", "魔{0}王", r"[^\s\S]", r"[^\s\S]+"] {
            assert_eq!(check(source), Ok(()), "{source}");
        }
    }

    #[test]
    fn empty_branches_and_groups_are_unsupported() {
        for parts in [
            ["", "", ""],
            ["魔|", "", ""],
            ["", "", "|魔"],
            ["(魔|", "", ")王"],
            ["魔(", "", ")王"],
        ] {
            assert_problem(REGEX_UNSUPPORTED, parts, "`?`");
        }
    }

    #[test]
    fn problems_are_returned_in_the_order_they_are_written() {
        let problems = check(r"^魔(?:王*?)\p{Kanji}$").unwrap_err();
        let found: Vec<_> = problems
            .iter()
            .map(|problem| (problem.code, problem.range.clone()))
            .collect();
        assert_eq!(
            found,
            [
                (REGEX_UNSUPPORTED, 0..1),
                (REGEX_UNSUPPORTED, 4..7),
                (REGEX_UNSUPPORTED, 10..12),
                (REGEX_SYNTAX, 13..22),
                (REGEX_UNSUPPORTED, 22..23),
            ]
        );
    }
}
