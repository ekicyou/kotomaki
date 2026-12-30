//! `@` で始まる指定の行を読む。

use std::ops::Range;

use super::cursor::Cursor;
use super::lexer::{Token, TokenKind};
use super::{IncludeLine, LineProblem};
use crate::codes::DIRECTIVE_SYNTAX;

/// 指定の行を読んだ結果。
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Directive {
    Include(IncludeLine),
    NoInherit,
}

/// 指定の行を読む。`tokens` は字句の誤りがなかった行の字句の全体（始まりは `@`）、`end` は行の長さ。
pub(super) fn parse_directive(tokens: &[Token<'_>], end: usize) -> Result<Directive, LineProblem> {
    let mut cursor = Cursor::new(tokens, end);
    let at = cursor.range();
    cursor.bump();
    let word = cursor.range();
    let adjacent = word.start == at.end;
    let (directive, last) = match cursor.peek() {
        Some(&TokenKind::Word(name @ ("include" | "no-inherit"))) if !adjacent => {
            return Err(problem(
                at.start..word.end,
                format!("`@` の後ろに空白は書けません。`@{name}` と続けて書いてください"),
            ));
        }
        Some(TokenKind::Word("include")) => {
            cursor.bump();
            let path_range = cursor.range();
            let Some(TokenKind::Text(path)) = cursor.peek() else {
                return Err(cursor.problem(
                    DIRECTIVE_SYNTAX,
                    "取り込むファイルのパスを、`@include \"用語.rules\"` のように \
                     `\"` で囲んで書いてください",
                ));
            };
            if path_range.start == word.end {
                return Err(cursor.problem(
                    DIRECTIVE_SYNTAX,
                    "`include` の後ろに空白を入れてから、パスを書いてください",
                ));
            }
            cursor.bump();
            let include = IncludeLine {
                path: path.clone(),
                path_range,
            };
            (Directive::Include(include), "パス")
        }
        Some(TokenKind::Word("no-inherit")) => {
            cursor.bump();
            (Directive::NoInherit, "`@no-inherit` ")
        }
        _ => {
            let end = if adjacent && !word.is_empty() {
                word.end
            } else {
                at.end
            };
            return Err(problem(
                at.start..end,
                "この指定はありません。指定の行は \
                 `@include \"相対パス\"` か `@no-inherit` と書いてください"
                    .to_owned(),
            ));
        }
    };
    if cursor.peek().is_some() {
        return Err(cursor.problem(
            DIRECTIVE_SYNTAX,
            format!("{last}の後ろには何も書けません。消すか、別の行に書いてください"),
        ));
    }
    Ok(directive)
}

fn problem(range: Range<usize>, message: String) -> LineProblem {
    LineProblem {
        code: DIRECTIVE_SYNTAX,
        range,
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::super::lexer::lex;
    use super::*;

    fn parse(line: &str) -> Result<Directive, LineProblem> {
        let lexed = lex(line);
        assert_eq!(lexed.problems, [], "{line}");
        parse_directive(&lexed.tokens, line.len())
    }

    fn include(path: &str, path_range: Range<usize>) -> Directive {
        Directive::Include(IncludeLine {
            path: path.to_owned(),
            path_range,
        })
    }

    fn assert_problem(line: &str, at: usize, source: &str, hint: &str) {
        let problem = parse(line).expect_err(line);
        assert_eq!(problem.code, DIRECTIVE_SYNTAX, "{line}");
        assert_eq!(problem.range, at..at + source.len(), "{line}");
        assert_eq!(&line[problem.range.clone()], source, "{line}");
        assert!(
            problem.message.contains(hint),
            "{line}: {}",
            problem.message
        );
    }

    #[test]
    fn include_has_the_decoded_path_and_the_range_of_the_quoted_string() {
        for (line, path, quoted) in [
            (r#"@include "a.rules""#, "a.rules", r#""a.rules""#),
            (
                " \t@include \t \"../用語/人物.rules\" \t",
                "../用語/人物.rules",
                "\"../用語/人物.rules\"",
            ),
            (
                r#"@include "\u{3042}.rules""#,
                "あ.rules",
                r#""\u{3042}.rules""#,
            ),
        ] {
            let at = line.find('"').unwrap();
            let expected = include(path, at..at + quoted.len());
            assert_eq!(parse(line), Ok(expected), "{line}");
        }
    }

    #[test]
    fn content_of_the_path_is_not_checked() {
        for (line, path) in [
            (r#"@include "/abs/a.rules""#, "/abs/a.rules"),
            (r#"@include "a\\b.rules""#, r"a\b.rules"),
            (r#"@include "a.txt""#, "a.txt"),
            (r#"@include """#, ""),
        ] {
            assert_eq!(parse(line), Ok(include(path, 9..line.len())), "{line}");
        }
    }

    #[test]
    fn no_inherit_is_read_with_surrounding_whitespace() {
        assert_eq!(parse("@no-inherit"), Ok(Directive::NoInherit));
        assert_eq!(parse("\t @no-inherit \t"), Ok(Directive::NoInherit));
    }

    #[test]
    fn whitespace_after_the_at_sign_is_a_problem() {
        let hint = "`@` の後ろに空白";
        assert_problem(r#"@ include "a.rules""#, 0, "@ include", hint);
        assert_problem(" @\tno-inherit", 1, "@\tno-inherit", hint);
    }

    #[test]
    fn unknown_directives_are_problems_at_the_name() {
        let hint = "`@include \"相対パス\"` か `@no-inherit`";
        assert_problem("@unknown", 0, "@unknown", hint);
        assert_problem("@Include \"a.rules\"", 0, "@Include", hint);
        assert_problem("@no-inherits", 0, "@no-inherits", hint);
        assert_problem("@", 0, "@", hint);
        assert_problem(" @ ", 1, "@", hint);
        assert_problem("@\"include\"", 0, "@\"include\"", hint);
    }

    #[test]
    fn include_without_a_path_is_a_problem_at_the_end_of_the_line() {
        let hint = "取り込むファイルのパス";
        assert_problem("@include", 8, "", hint);
        assert_problem("@include \t", 10, "", hint);
    }

    #[test]
    fn missing_whitespace_before_the_path_is_a_problem_at_the_path() {
        let hint = "`include` の後ろに空白";
        assert_problem("@include\"a.rules\"", 8, "\"a.rules\"", hint);
    }

    #[test]
    fn unquoted_path_is_a_problem_at_the_path() {
        let hint = "`\"` で囲んで";
        assert_problem("@include x.rules", 9, "x.rules", hint);
        assert_problem("@include /x/", 9, "/x/", hint);
    }

    #[test]
    fn anything_after_the_directive_is_a_problem() {
        let hint = "後ろには何も書けません";
        assert_problem("@include \"a\" \"b\"", 13, "\"b\"", hint);
        assert_problem("@include \"a\":", 12, ":", hint);
        assert_problem("@no-inherit x", 12, "x", hint);
        assert_problem("@no-inherit \"x\"", 12, "\"x\"", hint);
    }
}
