//! 注釈ファイルの1行を字句に分ける。

use std::ops::Range;

use super::LineProblem;
use crate::codes::{DIRECTIVE_SYNTAX, RuleCode, SYNTAX};

/// 字句と、行の中のバイトの範囲。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Token<'a> {
    pub(super) kind: TokenKind<'a>,
    pub(super) range: Range<usize>,
}

/// 字句の種類。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum TokenKind<'a> {
    /// 語。語の文字が続くかぎり長く切るので、語が2つ続けば、あいだに必ず空白がある。
    Word(&'a str),
    /// 文字列。エスケープを解いた中身。
    Text(String),
    /// 正規表現。書いたとおりの中身で、`range.start + 1` から始まる。
    Regex(&'a str),
    /// 記号。`: | ( ) { } , $ [ ] = < >` と、指定の行の始まりの `@`。
    Symbol(char),
}

/// 1行の字句と誤り。どちらも書かれた順に並ぶ。誤りのある所の字句は `tokens` に入らない。
#[derive(Debug)]
pub(super) struct Lexed<'a> {
    pub(super) tokens: Vec<Token<'a>>,
    pub(super) problems: Vec<LineProblem>,
}

/// 1行を字句に分ける。`line` は、空の行でもコメントの行でもない行とする。
///
/// 誤りの後も読み続けるので、欄の区切りの `:` は残る。閉じていない文字列と正規表現、後ろのコメントだけは、行の終わりまでを1つの誤りにする。
pub(super) fn lex(line: &str) -> Lexed<'_> {
    let rest = line.trim_start_matches([' ', '\t']);
    let directive = rest.starts_with('@');
    let mut lexer = Lexer {
        line,
        pos: line.len() - rest.len(),
        code: if directive { DIRECTIVE_SYNTAX } else { SYNTAX },
        lexed: Lexed {
            tokens: Vec::new(),
            problems: Vec::new(),
        },
    };
    if directive {
        lexer.bump();
        lexer.token(lexer.pos - 1, TokenKind::Symbol('@'));
    }
    lexer.run();
    lexer.lexed
}

struct Lexer<'a> {
    line: &'a str,
    pos: usize,
    code: RuleCode,
    lexed: Lexed<'a>,
}

impl<'a> Lexer<'a> {
    fn bump(&mut self) -> Option<char> {
        let c = self.line[self.pos..].chars().next()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn token(&mut self, start: usize, kind: TokenKind<'a>) {
        let range = start..self.pos;
        self.lexed.tokens.push(Token { kind, range });
    }

    fn problem(&mut self, start: usize, message: impl Into<String>) {
        self.lexed.problems.push(LineProblem {
            code: self.code,
            range: start..self.pos,
            message: message.into(),
        });
    }

    fn run(&mut self) {
        let mut start = self.pos;
        while let Some(c) = self.bump() {
            match c {
                ' ' | '\t' => {}
                '"' => self.text(start),
                '/' => self.regex(start),
                ':' | '|' | '(' | ')' | '{' | '}' | ',' | '$' | '[' | ']' | '=' | '<' | '>' => {
                    self.token(start, TokenKind::Symbol(c));
                }
                '#' => {
                    self.pos = self.line.len();
                    self.problem(
                        start,
                        "行の後ろにコメントは書けません。`#` で始まる別の行に書いてください。\
                         文字として書くときは `\"#\"` のように囲んでください",
                    );
                }
                _ if is_word(c) => {
                    let rest = &self.line[self.pos..];
                    self.pos += rest.find(|c| !is_word(c)).unwrap_or(rest.len());
                    self.token(start, TokenKind::Word(&self.line[start..self.pos]));
                }
                _ => self.problem(start, unusable(c)),
            }
            start = self.pos;
        }
    }

    fn text(&mut self, start: usize) {
        let earlier = self.lexed.problems.len();
        let mut text = String::new();
        loop {
            let at = self.pos;
            let c = match self.bump() {
                Some('"') => break,
                Some('\\') if self.pos < self.line.len() => self.escape(),
                Some(c) if c.is_control() => {
                    self.problem(
                        at,
                        format!(
                            "文字列の中に、制御文字がそのまま書かれています。`{}` と書いてください",
                            c.escape_default()
                        ),
                    );
                    None
                }
                Some(c) => Some(c),
                None => {
                    self.lexed.problems.truncate(earlier);
                    self.problem(
                        start,
                        "文字列が閉じていません。終わりに `\"` を書いてください。\
                         `\\\"` は文字としての `\"` で、文字列の終わりになりません",
                    );
                    return;
                }
            };
            text.extend(c);
        }
        if self.lexed.problems.len() == earlier {
            self.token(start, TokenKind::Text(text));
        }
    }

    /// `\` の次から、エスケープを1つ解く。
    fn escape(&mut self) -> Option<char> {
        let start = self.pos - 1;
        let decoded = match self.bump() {
            Some(c @ ('"' | '\\')) => Some(c),
            Some('n') => Some('\n'),
            Some('r') => Some('\r'),
            Some('t') => Some('\t'),
            Some('u') => self.code_point(),
            _ => None,
        };
        if decoded.is_none() {
            self.problem(
                start,
                "このエスケープは使えません。使えるエスケープは \
                 `\\\"`、`\\\\`、`\\n`、`\\r`、`\\t`、`\\u{3042}`（文字の番号を16進の1〜6桁で書く）です",
            );
        }
        decoded
    }

    fn code_point(&mut self) -> Option<char> {
        let body = self.line[self.pos..].strip_prefix('{')?;
        let digits = body.bytes().take_while(u8::is_ascii_hexdigit).count();
        self.pos += 1 + digits;
        if !body[digits..].starts_with('}') {
            return None;
        }
        self.pos += 1;
        if digits > 6 {
            return None;
        }
        char::from_u32(u32::from_str_radix(&body[..digits], 16).ok()?)
    }

    fn regex(&mut self, start: usize) {
        let earlier = self.lexed.problems.len();
        let mut escaped = false;
        loop {
            let at = self.pos;
            match self.bump() {
                Some('/') if !escaped => break,
                Some(c) => {
                    if c.is_control() {
                        self.problem(
                            at,
                            "正規表現の中に、制御文字がそのまま書かれています。\
                             消すか、空白の文字に一致する `\\s` を書いてください",
                        );
                    }
                    escaped = c == '\\' && !escaped;
                }
                None => {
                    self.lexed.problems.truncate(earlier);
                    self.problem(
                        start,
                        "正規表現が閉じていません。終わりに `/` を書いてください。\
                         正規表現の中の `/` は `\\/` と書きます",
                    );
                    return;
                }
            }
        }
        if self.lexed.problems.len() == earlier {
            let source = &self.line[start + 1..self.pos - 1];
            self.token(start, TokenKind::Regex(source));
        }
    }
}

fn is_word(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
    } else {
        !c.is_whitespace() && !c.is_control()
    }
}

/// 文字列と正規表現の外に書けない文字の説明。
fn unusable(c: char) -> String {
    let hint = match c {
        '@' => {
            return "`@` は、行の最初にだけ書けます。\
                    `@include \"…\"` か `@no-inherit` を、1つの行に書いてください"
                .to_owned();
        }
        _ if c.is_control() => {
            return format!(
                "使えない制御文字（U+{:04X}）があります。消してください",
                u32::from(c)
            );
        }
        _ if c.is_whitespace() => {
            return format!(
                "使えない空白（U+{:04X}）があります。\
                 文字列の外の空白は、半角の空白かタブで書いてください",
                u32::from(c)
            );
        }
        '\'' | '`' => "文字列は `\"…\"` の形で書いてください".to_owned(),
        '*' => "0回以上の繰り返しは `{0,}` と書いてください".to_owned(),
        '+' => "1回以上の繰り返しは `{1,}` と書いてください。正の数に符号は付けません".to_owned(),
        '?' => "省ける部品は `{0,1}` を付けて書いてください".to_owned(),
        '!' => "否定の条件は `not-in=…` のように書いてください".to_owned(),
        '\\' => "文字として書くときは `\"\\\\\"` と書いてください".to_owned(),
        _ => format!("文字として書くときは `\"{c}\"` のように囲んでください"),
    };
    format!("「{c}」は、文字列と正規表現の外に書けません。{hint}")
}

#[cfg(test)]
mod tests {
    use super::TokenKind::{Regex, Symbol, Text, Word};
    use super::*;

    fn kinds(line: &str) -> Vec<TokenKind<'_>> {
        let lexed = lex(line);
        assert_eq!(lexed.problems, [], "{line}");
        lexed.tokens.into_iter().map(|token| token.kind).collect()
    }

    fn text(value: &str) -> TokenKind<'_> {
        Text(value.to_owned())
    }

    /// 誤りごとの、範囲が指す文字列と説明。
    fn problems(line: &str) -> Vec<(&str, String)> {
        lex(line)
            .problems
            .into_iter()
            .map(|problem| {
                assert_eq!(problem.code, SYNTAX, "{line}");
                (&line[problem.range], problem.message)
            })
            .collect()
    }

    fn assert_problem(line: &str, at: usize, source: &str, hint: &str) {
        let lexed = lex(line);
        let [problem] = lexed.problems.as_slice() else {
            panic!("{line}: {:?}", lexed.problems);
        };
        assert_eq!(problem.code, SYNTAX, "{line}");
        assert_eq!(problem.range, at..at + source.len(), "{line}");
        assert_eq!(&line[problem.range.clone()], source, "{line}");
        assert!(
            problem.message.contains(hint),
            "{line}: {}",
            problem.message
        );
    }

    #[test]
    fn definition_line_is_cut_into_tokens_with_byte_ranges() {
        let line = r#" 人物 : /[0-9]+/$n "年\n" : ruby"#;
        let lexed = lex(line);
        assert_eq!(lexed.problems, []);
        let actual: Vec<_> = lexed
            .tokens
            .into_iter()
            .map(|token| (&line[token.range.clone()], token.range.start, token.kind))
            .collect();
        let expected = [
            ("人物", 1, Word("人物")),
            (":", 8, Symbol(':')),
            ("/[0-9]+/", 10, Regex("[0-9]+")),
            ("$", 18, Symbol('$')),
            ("n", 19, Word("n")),
            (r#""年\n""#, 21, text("年\n")),
            (":", 29, Symbol(':')),
            ("ruby", 31, Word("ruby")),
        ];
        assert_eq!(actual, expected);
    }

    #[test]
    fn every_symbol_of_the_grammar_is_a_token() {
        let symbols = ":|(){},$[]=<>";
        let expected: Vec<_> = symbols.chars().map(Symbol).collect();
        assert_eq!(kinds(symbols), expected);
    }

    #[test]
    fn words_run_as_long_as_word_characters_continue() {
        for word in [
            "not-in",
            "2..4",
            "-1",
            "kinsoku.line_start",
            "人物_A",
            "Ａ：Ｂ",
        ] {
            assert_eq!(kinds(word), [Word(word)]);
        }
        assert_eq!(kinds("人物 敬称"), [Word("人物"), Word("敬称")]);
        assert_eq!(kinds("人物\t敬称"), [Word("人物"), Word("敬称")]);
        assert_eq!(kinds("digit\"年\""), [Word("digit"), text("年")]);
    }

    #[test]
    fn amount_of_whitespace_does_not_change_the_tokens() {
        let dense = r#"岡本:人物[分類="敵"]{2,4}$p|<"a""b""c">/x/in=(甲 乙):ruby$p="お:か""#;
        let sparse = " \t岡本 : 人物 [ 分類 = \"敵\" ]\t{ 2 , 4 } $ p | < \"a\"  \"b\" \"c\" > \
                      /x/ in = ( 甲 \t 乙 ) : ruby $ p = \"お:か\" \t";
        assert_eq!(kinds(dense).len(), 34);
        assert_eq!(kinds(dense), kinds(sparse));
        assert_eq!(kinds(""), []);
        assert_eq!(kinds(" \t "), []);
    }

    #[test]
    fn six_escapes_are_decoded() {
        assert_eq!(kinds(r#""\"""#), [text("\"")]);
        assert_eq!(kinds(r#""\\""#), [text("\\")]);
        assert_eq!(kinds(r#""\n""#), [text("\n")]);
        assert_eq!(kinds(r#""\r""#), [text("\r")]);
        assert_eq!(kinds(r#""\t""#), [text("\t")]);
        assert_eq!(
            kinds(r#""\u{9}\u{3042}\u{01F600}\u{10ffff}""#),
            [text("\t\u{3042}\u{1F600}\u{10FFFF}")]
        );
    }

    #[test]
    fn grammar_symbols_are_plain_characters_inside_strings_and_regexes() {
        assert_eq!(kinds("\"a:#@!　'/\""), [text("a:#@!　'/")]);
        assert_eq!(kinds("/a:#@!　'\"/"), [Regex("a:#@!　'\"")]);
        assert_eq!(kinds("\"\""), [text("")]);
    }

    #[test]
    fn unknown_escapes_are_problems_at_the_escape() {
        let hint = "使えるエスケープは";
        for escape in [
            r"\a",
            r"\'",
            r"\/",
            r"\あ",
            r"\ ",
            r"\u",
            r"\u{",
            r"\u{12",
            r"\u{}",
            r"\u{1234567}",
            r"\u{000009a}",
            r"\u{D800}",
            r"\u{110000}",
            r"\u{+41}",
        ] {
            let line = format!("あ : \"い{escape}\" : ruby");
            let source = if escape == r"\u{+41}" { r"\u{" } else { escape };
            assert_problem(&line, 10, source, hint);
        }
    }

    #[test]
    fn regex_ends_at_the_first_slash_that_is_not_escaped() {
        assert_eq!(kinds(r"/a\/b/"), [Regex(r"a\/b")]);
        assert_eq!(kinds(r"/a\\/ b"), [Regex(r"a\\"), Word("b")]);
        assert_eq!(kinds(r"/a\\\/b/"), [Regex(r"a\\\/b")]);
        assert_eq!(kinds(r"/\p{Han}\あ/"), [Regex(r"\p{Han}\あ")]);
        assert_eq!(kinds("//"), [Regex("")]);
    }

    #[test]
    fn unclosed_strings_and_regexes_are_one_problem_from_the_opening() {
        let string = "文字列が閉じていません";
        assert_problem("あ : \"い : ruby", 6, "\"い : ruby", string);
        assert_problem("\"", 0, "\"", string);
        assert_problem(r#""い\""#, 0, r#""い\""#, string);
        assert_problem(r#""い\"#, 0, r#""い\"#, string);
        assert_problem(r#""\a"#, 0, r#""\a"#, string);
        let regex = "正規表現が閉じていません";
        assert_problem("あ : /い : ruby", 6, "/い : ruby", regex);
        assert_problem(r"/い\/", 0, r"/い\/", regex);
        assert_problem(r"/い\", 0, r"/い\", regex);
        assert_problem("/\t", 0, "/\t", regex);
    }

    #[test]
    fn raw_control_characters_are_problems() {
        assert_problem("\"い\tう\"", 4, "\t", "`\\t`");
        assert_problem("\"い\nう\"", 4, "\n", "`\\n`");
        assert_problem("\"い\rう\"", 4, "\r", "`\\r`");
        assert_problem("\"\u{0}\"", 1, "\u{0}", "`\\u{0}`");
        assert_problem("\"\u{85}\"", 1, "\u{85}", "`\\u{85}`");
        for control in ["\t", "\n", "\r", "\u{7f}", "\u{85}"] {
            assert_problem(&format!("/い{control}/"), 4, control, "正規表現の中");
            assert_problem(&format!("/い\\{control}/"), 5, control, "正規表現の中");
        }
        for control in ["\u{0}", "\n", "\r", "\u{7f}", "\u{85}"] {
            assert_problem(&format!("い{control}う"), 3, control, "制御文字");
        }
    }

    #[test]
    fn unassigned_symbols_are_problems_that_show_what_to_write() {
        for (symbol, hint) in [
            ("!", "`not-in=…`"),
            ("%", "`\"%\"`"),
            ("&", "`\"&\"`"),
            ("'", "`\"…\"`"),
            ("*", "`{0,}`"),
            ("+", "`{1,}`"),
            (";", "`\";\"`"),
            ("?", "`{0,1}`"),
            ("^", "`\"^\"`"),
            ("~", "`\"~\"`"),
            ("`", "`\"…\"`"),
            ("\\", "`\"\\\\\"`"),
            ("@", "行の最初"),
        ] {
            assert_problem(&format!("人物 : a{symbol}b :"), 10, symbol, hint);
        }
    }

    #[test]
    fn whitespace_other_than_ascii_space_and_tab_is_a_problem() {
        for space in ["\u{3000}", "\u{a0}", "\u{2028}"] {
            assert_problem(&format!("人物{space}: a :"), 6, space, "半角の空白");
        }
    }

    #[test]
    fn trailing_comment_is_one_problem_to_the_end_of_the_line() {
        let hint = "行の後ろにコメントは書けません";
        assert_problem("人物 : a : ruby # 敵: '!", 18, "# 敵: '!", hint);
        assert_problem("人物 : a#1 :", 10, "#1 :", hint);
    }

    #[test]
    fn problems_keep_the_other_tokens_and_the_field_boundaries() {
        let line = r#"人物! : "\a" 'x : /	/ ruby"#;
        let lexed = lex(line);
        let kinds: Vec<_> = lexed.tokens.into_iter().map(|token| token.kind).collect();
        assert_eq!(
            kinds,
            [
                Word("人物"),
                Symbol(':'),
                Word("x"),
                Symbol(':'),
                Word("ruby")
            ]
        );
        let sources: Vec<_> = problems(line)
            .into_iter()
            .map(|(source, _)| source)
            .collect();
        assert_eq!(sources, ["!", r"\a", "'", "\t"]);
    }

    #[test]
    fn directive_line_starts_with_at_and_reports_as_a_directive() {
        assert_eq!(
            kinds(" @include \"人物.rules\""),
            [Symbol('@'), Word("include"), text("人物.rules")]
        );
        assert_eq!(kinds("@no-inherit"), [Symbol('@'), Word("no-inherit")]);
        for line in ["@no-inherit # 説明", "@include \"a", "@@"] {
            let codes: Vec<_> = lex(line).problems.iter().map(|p| p.code).collect();
            assert_eq!(codes, [DIRECTIVE_SYNTAX], "{line}");
        }
    }
}
