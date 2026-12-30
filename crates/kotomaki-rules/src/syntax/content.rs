//! 定義の行の注釈内容の欄を読む。

use std::collections::HashSet;
use std::ops::Range;

use super::LineProblem;
use super::cursor::Cursor;
use super::lexer::TokenKind;
use crate::codes::{ATTRIBUTE_DUPLICATE, ATTRIBUTE_VALUE, SYNTAX};
use crate::model::{AttributeName, Content, ContentItem, Instruction, Name};

const ITEM_FORM: &str = "注釈内容には、`ruby`、`class=\"tcy\"`、`reading=\"よみ\"`、`priority=10` のような\
    属性か、1つ前の定義を引き継ぐための定義名を、空白で区切って書いてください";
const LONE_TEXT: &str = "この文字列は、属性の名前とも値とも読めません。\
    値は、`ruby=\"よみ\"` のように、名前と `=` の後ろに書いてください";
const CLASS_FORM: &str = "`class` には、`class=\"tcy 人名\"` のように、クラスの名前を\
    半角の空白1つで区切った文字列を書いてください。ほかの空白と制御文字は書けません";
const RUBY_FORM: &str = "`ruby` の値は、`ruby=\"ゆうしゃ\"` か `ruby=\"ゆう|しゃ\"` のように、\
    空でない読みの文字列で書いてください。`|` で区切った1つ1つも空にできません。\
    情報 `reading` を使うときは、`ruby` とだけ書いてください";
const INDEX_FORM: &str = "`index` の値は、`index=\"ゆうしゃ\"` のように、空でない文字列で書いてください。\
    情報 `reading` を使うときは、`index` とだけ書いてください";
const ABBR_FORM: &str = "`abbr` の値は、`abbr=\"World Wide Web\"` のように、空でない文字列で書いてください。\
    情報 `formal_name` を使うときは、`abbr` とだけ書いてください";
const INFO_FORM: &str =
    "情報の値は、`reading=\"よみ\"` のように、`\"` で囲んだ文字列で書いてください";

/// 注釈内容の欄を読んだ結果。
#[derive(Debug)]
pub(super) struct ParsedContent {
    pub(super) content: Content,
    /// 引き継ぎとして書いた定義名の、行の中の範囲。
    pub(super) inherit: Option<Range<usize>>,
    /// 属性の付け先のラベルと、行の中の範囲。書かれた順。マッチにあるかは確かめていない。
    pub(super) labels: Vec<(Name, Range<usize>)>,
}

/// 注釈内容の欄の全体を読む。空の欄でもよい。`definition` は、その行に書かれた定義名。
pub(super) fn parse_content(
    cursor: Cursor<'_>,
    definition: &str,
) -> Result<ParsedContent, LineProblem> {
    let mut parser = Parser {
        cursor,
        definition,
        names: HashSet::new(),
        inherit: None,
        labels: Vec::new(),
    };
    let mut items = Vec::new();
    while parser.cursor.peek().is_some() {
        items.push(parser.item()?);
    }
    Ok(ParsedContent {
        content: Content { items },
        inherit: parser.inherit,
        labels: parser.labels,
    })
}

struct Parser<'a> {
    cursor: Cursor<'a>,
    definition: &'a str,
    /// それまでに書かれた属性の名前。引き継ぎは含まない。
    names: HashSet<AttributeName>,
    inherit: Option<Range<usize>>,
    labels: Vec<(Name, Range<usize>)>,
}

impl Parser<'_> {
    fn item(&mut self) -> Result<ContentItem, LineProblem> {
        let at_name = self.cursor;
        let lone_text = self.at_lone_text();
        let name = self
            .cursor
            .attribute_name(ITEM_FORM)
            .map_err(|mut problem| {
                if lone_text {
                    problem.message = LONE_TEXT.to_owned();
                }
                problem
            })?;
        let at_label = self.cursor;
        let target = self.label()?;
        let has_value = self.cursor.eat('=');
        let text = name.as_str();

        if text == self.definition && !has_value {
            if target.is_some() {
                return Err(at_label.problem(
                    SYNTAX,
                    format!(
                        "引き継ぎにラベルは付けられません。1つ前の定義を引き継ぐときは `{text}` とだけ、\
                         情報を付けるときは `{text}$ラベル=\"値\"` のように書いてください"
                    ),
                ));
            }
            if self.inherit.replace(at_name.range()).is_some() {
                return Err(at_name.problem(
                    ATTRIBUTE_DUPLICATE,
                    format!("引き継ぎ `{text}` を2回書いています。1回だけ書いてください"),
                ));
            }
            return Ok(ContentItem::Inherit);
        }

        if !self.names.insert(name.clone()) {
            return Err(at_name.problem(
                ATTRIBUTE_DUPLICATE,
                format!(
                    "同じ名前の属性「{text}」を2回書いています。ラベルが違っても、\
                     1つの定義に1回だけ書けます。片方を消すか、別の定義に分けてください"
                ),
            ));
        }

        let instruction = match text {
            "class" if has_value => {
                let classes = self.text(CLASS_FORM, |text| text.split(' ').all(is_class))?;
                Instruction::Class(split(&classes, ' '))
            }
            "class" => return Err(at_name.problem(ATTRIBUTE_VALUE, CLASS_FORM)),
            "ruby" => Instruction::Ruby(
                self.optional_text(has_value, RUBY_FORM, |text| {
                    text.split('|').all(|reading| !reading.is_empty())
                })?
                .map(|readings| split(&readings, '|')),
            ),
            "index" => Instruction::Index(self.optional_text(has_value, INDEX_FORM, not_empty)?),
            "abbr" => Instruction::Abbr(self.optional_text(has_value, ABBR_FORM, not_empty)?),
            "kenten" | "tcy" | "nobreak" if has_value => {
                return Err(self.cursor.problem(
                    ATTRIBUTE_VALUE,
                    format!("`{text}` に値は書けません。`{text}` とだけ書いてください"),
                ));
            }
            "kenten" => Instruction::Kenten,
            "tcy" => Instruction::Tcy,
            "nobreak" => Instruction::Nobreak,
            "priority" => {
                if target.is_some() {
                    return Err(at_label.problem(
                        SYNTAX,
                        "優先度は定義の全体に付くので、ラベルは付けられません。\
                         `priority=10` のように書いてください",
                    ));
                }
                let at_value = if has_value { self.cursor } else { at_name };
                let priority = has_value.then(|| self.priority()).flatten();
                return priority.ok_or_else(|| {
                    at_value.problem(
                        ATTRIBUTE_VALUE,
                        format!(
                            "優先度は、`priority=10` や `priority=-1` のように、{} から {} までの、\
                             0 でない整数で書いてください。半角の数字で、先頭に 0 を付けません",
                            i32::MIN,
                            i32::MAX
                        ),
                    )
                });
            }
            _ if has_value => {
                let value = self.text(INFO_FORM, |_| true)?;
                return Ok(ContentItem::Info {
                    name,
                    value,
                    target,
                });
            }
            _ if lone_text => return Err(at_name.problem(ATTRIBUTE_VALUE, LONE_TEXT)),
            _ => {
                return Err(at_name.problem(
                    ATTRIBUTE_VALUE,
                    format!(
                        "情報「{text}」に値がありません。`reading=\"よみ\"` のように、`=` と文字列を\
                         続けて書いてください。名前だけで書けるのは、`ruby`、`index`、`abbr`、`kenten`、\
                         `tcy`、`nobreak` と、引き継ぎを表すこの行の定義名だけです"
                    ),
                ));
            }
        };
        Ok(ContentItem::Instruction {
            instruction,
            target,
        })
    }

    /// 次が、`=` も `$` も続かない文字列か。
    fn at_lone_text(&self) -> bool {
        let mut next = self.cursor;
        next.bump();
        matches!(self.cursor.peek(), Some(TokenKind::Text(_))) && !next.at('=') && !next.at('$')
    }

    fn label(&mut self) -> Result<Option<Name>, LineProblem> {
        if !self.cursor.eat('$') {
            return Ok(None);
        }
        let range = self.cursor.range();
        let label = self
            .cursor
            .name("`$` の後ろにラベルの名前がありません。`ruby$p` のように書いてください")?;
        self.labels.push((label.clone(), range));
        Ok(Some(label))
    }

    /// 文字列の値。`form` は、文字列でないときと `valid` が偽のときの説明。
    fn text(&mut self, form: &str, valid: fn(&str) -> bool) -> Result<String, LineProblem> {
        let at_value = self.cursor;
        self.cursor
            .text(form)
            .ok()
            .filter(|text| valid(text))
            .ok_or_else(|| at_value.problem(ATTRIBUTE_VALUE, form))
    }

    fn optional_text(
        &mut self,
        has_value: bool,
        form: &str,
        valid: fn(&str) -> bool,
    ) -> Result<Option<String>, LineProblem> {
        has_value.then(|| self.text(form, valid)).transpose()
    }

    fn priority(&mut self) -> Option<ContentItem> {
        let Some(TokenKind::Word(word)) = self.cursor.peek() else {
            return None;
        };
        let digits = word.strip_prefix('-').unwrap_or(word);
        if !digits.starts_with(|c| matches!(c, '1'..='9')) {
            return None;
        }
        let priority = word.parse().ok()?;
        self.cursor.bump();
        Some(ContentItem::Priority(priority))
    }
}

fn is_class(name: &str) -> bool {
    !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn not_empty(text: &str) -> bool {
    !text.is_empty()
}

fn split(text: &str, separator: char) -> Vec<String> {
    text.split(separator).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use kotomaki_core::model::INSTRUCTIONS;

    use super::*;
    use crate::codes::{NAME_INVALID, RuleCode};
    use crate::syntax::lexer::lex;

    const PREFIX: &str = "自分 : 人物$p : ";

    fn parse_as(definition: &str, source: &str) -> Result<ParsedContent, LineProblem> {
        let line = format!("{PREFIX}{source}");
        let lexed = lex(&line);
        assert_eq!(lexed.problems, [], "{line}");
        let from = lex(PREFIX).tokens.len();
        parse_content(Cursor::new(&lexed.tokens[from..], line.len()), definition)
    }

    fn items(source: &str) -> Vec<ContentItem> {
        let read = parse_as("自分", source).unwrap_or_else(|p| panic!("{source}: {p:?}"));
        read.content.items
    }

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn info(name: &str, value: &str) -> ContentItem {
        ContentItem::Info {
            name: AttributeName::new(name).unwrap(),
            value: value.to_owned(),
            target: None,
        }
    }

    fn instruction(instruction: Instruction) -> ContentItem {
        ContentItem::Instruction {
            instruction,
            target: None,
        }
    }

    fn strings(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    /// `at` は、`source` の中の誤りの始まり。
    fn assert_problem_as(
        definition: &str,
        source: &str,
        code: RuleCode,
        at: usize,
        pointed: &str,
        hint: &str,
    ) {
        let problem = parse_as(definition, source).expect_err(source);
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

    fn assert_problem(source: &str, code: RuleCode, at: usize, pointed: &str, hint: &str) {
        assert_problem_as("自分", source, code, at, pointed, hint);
    }

    #[test]
    fn empty_field_has_no_items() {
        let read = parse_as("自分", "").unwrap();
        assert_eq!(read.content, Content::default());
        assert_eq!(read.inherit, None);
        assert_eq!(read.labels, []);
    }

    #[test]
    fn items_keep_the_written_order() {
        assert_eq!(
            items(r#"reading="ゆうしゃ" ruby 自分 priority=10 分類="人物""#),
            [
                info("reading", "ゆうしゃ"),
                instruction(Instruction::Ruby(None)),
                ContentItem::Inherit,
                ContentItem::Priority(10),
                info("分類", "人物"),
            ]
        );
    }

    #[test]
    fn instructions_have_these_values() {
        for (source, expected) in [
            (r#"class="tcy""#, Instruction::Class(strings(&["tcy"]))),
            (
                r#"class="tcy 人名 a:b""#,
                Instruction::Class(strings(&["tcy", "人名", "a:b"])),
            ),
            ("ruby", Instruction::Ruby(None)),
            (
                r#"ruby="ゆうしゃ""#,
                Instruction::Ruby(Some(strings(&["ゆうしゃ"]))),
            ),
            (
                r#"ruby="ゆう|しゃ""#,
                Instruction::Ruby(Some(strings(&["ゆう", "しゃ"]))),
            ),
            ("index", Instruction::Index(None)),
            (
                r#"index="い|う""#,
                Instruction::Index(Some("い|う".to_owned())),
            ),
            ("abbr", Instruction::Abbr(None)),
            (
                r#"abbr="World Wide Web""#,
                Instruction::Abbr(Some("World Wide Web".to_owned())),
            ),
            ("kenten", Instruction::Kenten),
            ("tcy", Instruction::Tcy),
            ("nobreak", Instruction::Nobreak),
        ] {
            assert_eq!(items(source), [instruction(expected)], "{source}");
        }
    }

    #[test]
    fn exactly_the_names_of_the_shared_table_are_instructions() {
        for name in INSTRUCTIONS {
            let source = if name == "class" {
                r#"class="a""#
            } else {
                name
            };
            assert!(
                matches!(items(source)[..], [ContentItem::Instruction { .. }]),
                "{name}"
            );
        }
        for name in ["Ruby", "when", "formal_name", "rubies", "ｒｕｂｙ"] {
            assert_eq!(items(&format!("{name}=\"a\"")), [info(name, "a")]);
        }
    }

    #[test]
    fn wrong_instruction_values_are_reported_at_the_value() {
        for value in [
            r#""""#,
            r#"" a""#,
            r#""a ""#,
            r#""a  b""#,
            r#""a\tb""#,
            r#""a　b""#,
            r#""a\u{0}""#,
            "tcy",
            "/a/",
        ] {
            let source = format!("class={value}");
            assert_problem(&source, ATTRIBUTE_VALUE, 6, value, "class=\"tcy 人名\"");
        }
        for value in [
            r#""""#,
            r#""|""#,
            r#""ゆう|""#,
            r#""|しゃ""#,
            r#""ゆう||しゃ""#,
            "1",
        ] {
            let source = format!("ruby={value}");
            assert_problem(&source, ATTRIBUTE_VALUE, 5, value, "ruby=\"ゆう|しゃ\"");
        }
        for (name, hint) in [("index", "`reading`"), ("abbr", "`formal_name`")] {
            for value in [r#""""#, "a"] {
                let source = format!("{name}={value}");
                assert_problem(&source, ATTRIBUTE_VALUE, name.len() + 1, value, hint);
            }
        }
        for name in ["kenten", "tcy", "nobreak"] {
            for value in [r#""""#, r#""a""#, "1"] {
                let source = format!("{name}={value}");
                let hint = format!("`{name}` とだけ");
                assert_problem(&source, ATTRIBUTE_VALUE, name.len() + 1, value, &hint);
            }
        }
    }

    #[test]
    fn missing_values_are_reported() {
        assert_problem("class", ATTRIBUTE_VALUE, 0, "class", "class=\"tcy 人名\"");
        assert_problem(
            "tcy reading",
            ATTRIBUTE_VALUE,
            4,
            "reading",
            "reading=\"よみ\"",
        );
        assert_problem("人物", ATTRIBUTE_VALUE, 0, "人物", "この行の定義名");
        assert_problem("reading$p", ATTRIBUTE_VALUE, 0, "reading", "値がありません");
        for name in [
            "class", "ruby", "index", "abbr", "tcy", "priority", "reading",
        ] {
            let source = format!("{name}=");
            assert_problem(&source, ATTRIBUTE_VALUE, source.len(), "", "");
        }
    }

    #[test]
    fn info_takes_any_string_and_only_strings() {
        assert_eq!(items(r#"説明="""#), [info("説明", "")]);
        assert_eq!(items(r#"説明="a:b |\n""#), [info("説明", "a:b |\n")]);
        for value in ["人物", "1", "/a/"] {
            let source = format!("a={value}");
            assert_problem(&source, ATTRIBUTE_VALUE, 2, value, "reading=\"よみ\"");
        }
    }

    #[test]
    fn attribute_names_are_quoted_only_when_they_are_not_names() {
        assert_eq!(items(r#""data-x y"="1""#), [info("data-x y", "1")]);
        assert_problem(r#""reading"="a""#, SYNTAX, 0, r#""reading""#, "囲まずに");
        assert_problem(r#""ruby"="a""#, SYNTAX, 0, r#""ruby""#, "囲まずに");
        assert_problem(r#"""="a""#, SYNTAX, 0, r#""""#, "空です");
        assert_problem(r#"data-x="a""#, NAME_INVALID, 4, "-", "名前に使えません");
        assert_problem(r#"1a="a""#, NAME_INVALID, 0, "1a", "`_` で始めて");
    }

    #[test]
    fn text_without_a_name_is_explained_as_a_detached_value() {
        assert_problem(r#"ruby "ゆう""#, SYNTAX, 5, r#""ゆう""#, "`=` の後ろ");
        assert_problem(
            r#"ruby "a b""#,
            ATTRIBUTE_VALUE,
            5,
            r#""a b""#,
            "`=` の後ろ",
        );
    }

    #[test]
    fn tokens_that_start_no_item_are_syntax_errors() {
        assert_problem(r#"$p="a""#, SYNTAX, 0, "$", "空白で区切って");
        assert_problem(r#"ruby="a" | tcy"#, SYNTAX, 9, "|", "空白で区切って");
        assert_problem(r#"tcy ="a""#, ATTRIBUTE_VALUE, 5, r#""a""#, "`tcy` とだけ");
        assert_problem(r#"a="b"="c""#, SYNTAX, 5, "=", "空白で区切って");
        assert_problem(r#"class="a"$p"#, SYNTAX, 9, "$", "空白で区切って");
    }

    #[test]
    fn labels_are_returned_with_their_ranges_in_order() {
        let source = r#"ruby$年 class$q="tcy" "a b"$年="c" tcy"#;
        let read = parse_as("自分", source).unwrap();
        let targets: Vec<_> = read
            .content
            .items
            .iter()
            .map(|item| match item {
                ContentItem::Instruction { target, .. } | ContentItem::Info { target, .. } => {
                    target.as_ref().map(Name::as_str)
                }
                _ => panic!("{item:?}"),
            })
            .collect();
        assert_eq!(targets, [Some("年"), Some("q"), Some("年"), None]);
        let at = |start: usize, label: &str| {
            let start = PREFIX.len() + start;
            (name(label), start..start + label.len())
        };
        let last = source.rfind("年").unwrap();
        assert_eq!(read.labels, [at(5, "年"), at(15, "q"), at(last, "年")]);
    }

    #[test]
    fn broken_labels_are_reported() {
        assert_problem("ruby$", SYNTAX, 5, "", "`ruby$p`");
        assert_problem(r#"ruby$="a""#, SYNTAX, 5, "=", "`ruby$p`");
        assert_problem("ruby$a-b", NAME_INVALID, 6, "-", "名前に使えません");
        assert_problem("priority$p=1", SYNTAX, 8, "$", "ラベルは付けられません");
        assert_problem("tcy 自分$p", SYNTAX, 10, "$", "ラベルは付けられません");
    }

    #[test]
    fn priority_is_a_nonzero_32_bit_integer() {
        for (value, expected) in [
            ("10", 10),
            ("-1", -1),
            ("2147483647", i32::MAX),
            ("-2147483648", i32::MIN),
        ] {
            let source = format!("priority={value}");
            assert_eq!(items(&source), [ContentItem::Priority(expected)]);
        }
        for value in [
            "0",
            "-0",
            "01",
            "-01",
            "--1",
            "-",
            "1.5",
            "1a",
            "１",
            "2147483648",
            "-2147483649",
            "99999999999999999999",
            r#""10""#,
        ] {
            let source = format!("priority={value}");
            assert_problem(&source, ATTRIBUTE_VALUE, 9, value, "0 でない整数");
        }
        assert_problem("priority 10", ATTRIBUTE_VALUE, 0, "priority", "priority=10");
    }

    #[test]
    fn bare_definition_name_inherits_and_with_a_value_it_is_info() {
        let read = parse_as("reading", r#"tcy reading reading="a""#).unwrap();
        assert_eq!(
            read.content.items,
            [
                instruction(Instruction::Tcy),
                ContentItem::Inherit,
                info("reading", "a"),
            ]
        );
        let start = PREFIX.len() + 4;
        assert_eq!(read.inherit, Some(start..start + "reading".len()));
        assert_eq!(items("自分"), [ContentItem::Inherit]);
        assert_eq!(parse_as("自分", "tcy").unwrap().inherit, None);
    }

    #[test]
    fn same_name_twice_is_a_duplicate_at_the_second_name() {
        for (source, at, pointed) in [
            (r#"a="1" a="1""#, 6, "a"),
            (r#"a$p="1" b="1" a$q="2""#, 14, "a"),
            ("ruby$p tcy ruby$q", 11, "ruby"),
            ("priority=1 priority=2", 11, "priority"),
            (r#""a b"="1" "a b"="2""#, 10, r#""a b""#),
            ("自分 自分", 7, "自分"),
        ] {
            assert_problem(source, ATTRIBUTE_DUPLICATE, at, pointed, "2回");
        }
    }

    #[test]
    fn many_attributes_are_read_in_linear_time() {
        let count = 100_000;
        let source: String = (0..count).map(|i| format!("a{i}=\"\" ")).collect();
        assert_eq!(items(&source).len(), count);
    }
}
