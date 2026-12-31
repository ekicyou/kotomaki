//! 注釈ファイルを行ごとに読み、構文木と報告を返す。

use std::ops::Range;
use std::sync::Arc;

use kotomaki_core::model::INSTRUCTIONS;
use kotomaki_core::report::{LineIndex, ProjectPath, Report, TextRange, sort_reports};

use self::content::parse_content;
use self::cursor::Cursor;
use self::directive::{Directive, parse_directive};
use self::lexer::{Token, TokenKind, lex};
pub(crate) use self::matching::MAX_DEPTH;
use self::matching::{Match, parse_match};
use crate::codes::{EMPTY_MATCH, INVALID_UTF8, LABEL_UNKNOWN, NAME_RESERVED, RuleCode, SYNTAX};
use crate::model::{Definition, Name, RESERVED};
use crate::render;

mod content;
mod cursor;
mod directive;
mod lexer;
mod matching;

const BOM: char = '\u{feff}';

/// 1つの注釈ファイルを読んだ結果。
#[derive(Clone, PartialEq, Debug)]
pub struct RuleFile {
    /// 先頭の BOM を含む、ファイルの中身。UTF-8 として読めなかったときは空。
    pub text: String,
    /// ファイルの行。書かれた順。ファイルの終わりの改行の後ろは、行に数えない。
    pub lines: Vec<ParsedLine>,
    /// 誤りの報告。`sort_reports` の順。
    pub reports: Vec<Report>,
    /// ファイルの最後の改行。改行がなければ LF。
    pub newline: Newline,
    /// ファイルが改行で終わるか。
    pub ends_with_newline: bool,
}

/// 注釈ファイルの1行。
#[derive(Clone, PartialEq, Debug)]
pub struct ParsedLine {
    /// 1 から数える行の番号。
    pub number: usize,
    /// ファイルの中の範囲。先頭の BOM と、行の終わりの改行は含まない。
    pub range: TextRange,
    /// 行の種類。
    pub kind: LineKind,
}

/// 行の種類と中身。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LineKind {
    /// 空の行。
    Blank,
    /// コメントの行。
    Comment,
    /// 取り込みの指定。
    Include(IncludeLine),
    /// 継承を止める指定。
    NoInherit,
    /// 定義の行。
    Definition(Arc<DefinitionLine>),
    /// 誤りのある行。`parse_line` は、代わりに誤りを返す。
    Invalid,
}

/// 取り込みの指定の行。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IncludeLine {
    /// エスケープを解いたパス。書いたとおりで、形は確かめていない。
    pub path: String,
    /// パスの文字列の、行の中のバイトの範囲。両端の `"` を含む。
    pub path_range: Range<usize>,
}

/// 定義の行。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DefinitionLine {
    /// 読んだ定義。
    pub definition: Definition,
    /// 欄の範囲。
    pub fields: FieldRanges,
    /// 使っている定義名の、行の中のバイトの範囲。`Definition::references` と同じ順。
    pub uses: Vec<Range<usize>>,
    /// 正規化した書き出しと1文字も違わないか。
    pub canonical: bool,
}

/// 3つの欄の、行の中のバイトの範囲。前後の空白は含まない。空の欄は、欄の終わりの幅のない範囲。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FieldRanges {
    /// 定義名。
    pub name: Range<usize>,
    /// マッチ。部品と条件の全体。
    pub pattern: Range<usize>,
    /// 注釈内容。
    pub content: Range<usize>,
}

/// 1行の中の誤り。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LineProblem {
    /// 報告の種類。
    pub code: RuleCode,
    /// 行の中のバイトの範囲。
    pub range: Range<usize>,
    /// 何が誤りかと、書ける形。
    pub message: String,
}

/// 改行の種類。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Newline {
    /// LF。
    Lf,
    /// CR と LF の組。
    CrLf,
    /// 単独の CR。
    Cr,
}

impl Newline {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Newline::Lf => "\n",
            Newline::CrLf => "\r\n",
            Newline::Cr => "\r",
        }
    }
}

/// 注釈ファイルを読む。誤りのある行の後も読み続け、UTF-8 として読めなければ行を1つも返さない。
pub fn parse_file(path: &ProjectPath, bytes: &[u8]) -> RuleFile {
    let text = match str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => return invalid_utf8(path, bytes, error.valid_up_to()),
    };
    let index = LineIndex::new(text);
    let mut lines = Vec::new();
    let mut reports = Vec::new();
    let mut newline = Newline::Lf;
    let mut ends_with_newline = false;
    for (range, found) in split_lines(text) {
        let start = range.start;
        let kind = parse_line(&text[range.clone()]).unwrap_or_else(|problems| {
            reports.extend(problems.into_iter().map(|problem| {
                let range = start + problem.range.start..start + problem.range.end;
                let report = problem.code.report(path.clone(), problem.message);
                report.with_range(index.range(range))
            }));
            LineKind::Invalid
        });
        lines.push(ParsedLine {
            number: lines.len() + 1,
            range: index.range(range),
            kind,
        });
        ends_with_newline = found.is_some();
        newline = found.unwrap_or(newline);
    }
    sort_reports(&mut reports);
    RuleFile {
        text: text.to_owned(),
        lines,
        reports,
        newline,
        ends_with_newline,
    }
}

/// 行ごとに、先頭の BOM と改行を除いた範囲と、行の終わりの改行を返す。ファイルの終わりの改行の後ろは、行に数えない。
pub(crate) fn split_lines(text: &str) -> impl Iterator<Item = (Range<usize>, Option<Newline>)> {
    let mut start = if text.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    std::iter::from_fn(move || {
        let rest = text.get(start..).filter(|rest| !rest.is_empty())?;
        let length = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let newline = [Newline::CrLf, Newline::Cr, Newline::Lf]
            .into_iter()
            .find(|newline| rest[length..].starts_with(newline.as_str()));
        let line = start..start + length;
        start = line.end + newline.map_or(0, |newline| newline.as_str().len());
        Some((line, newline))
    })
}

fn invalid_utf8(path: &ProjectPath, bytes: &[u8], valid_up_to: usize) -> RuleFile {
    let readable = str::from_utf8(&bytes[..valid_up_to]).unwrap_or_default();
    let report = INVALID_UTF8
        .report(
            path.clone(),
            "ここから UTF-8 として読めないので、このファイルの定義を1つも使いません。\
             文字コードを UTF-8 にして保存し直してください",
        )
        .with_range(LineIndex::new(readable).range(valid_up_to..valid_up_to));
    RuleFile {
        text: String::new(),
        lines: Vec::new(),
        reports: vec![report],
        newline: Newline::Lf,
        ends_with_newline: false,
    }
}

/// 1行を読む。`line` は改行と先頭の BOM を含まない。誤りは、定義の行では欄ごとに最初の1つを、書かれた順に返す。
pub fn parse_line(line: &str) -> Result<LineKind, Vec<LineProblem>> {
    match line.trim_start_matches([' ', '\t']).chars().next() {
        None => Ok(LineKind::Blank),
        Some('#') => Ok(LineKind::Comment),
        Some('@') => directive_line(line).map_err(|problem| vec![problem]),
        Some(_) => definition_line(line).map(|read| LineKind::Definition(Arc::new(read))),
    }
}

fn directive_line(line: &str) -> Result<LineKind, LineProblem> {
    let lexed = lex(line);
    if let Some(problem) = lexed.problems.into_iter().next() {
        return Err(problem);
    }
    Ok(match parse_directive(&lexed.tokens, line.len())? {
        Directive::Include(include) => LineKind::Include(include),
        Directive::NoInherit => LineKind::NoInherit,
    })
}

/// 定義の行の1つの欄。
struct Field<'a> {
    tokens: &'a [Token<'a>],
    /// 次の `:` の始まりか、行の終わり。
    end: usize,
    /// 最初の字句の誤り。
    problem: Option<LineProblem>,
}

impl<'a> Field<'a> {
    fn new(tokens: &'a [Token<'a>], end: usize) -> Self {
        Self {
            tokens,
            end,
            problem: None,
        }
    }

    fn range(&self) -> Range<usize> {
        match self.tokens {
            [first, .., last] => first.range.start..last.range.end,
            [only] => only.range.clone(),
            [] => self.end..self.end,
        }
    }

    /// 欄の始まり。字句の誤りがあれば、代わりにそれを返す。
    fn cursor(&mut self) -> Result<Cursor<'a>, LineProblem> {
        match self.problem.take() {
            Some(problem) => Err(problem),
            None => Ok(Cursor::new(self.tokens, self.end)),
        }
    }
}

fn definition_line(line: &str) -> Result<DefinitionLine, Vec<LineProblem>> {
    let lexed = lex(line);
    let tokens = lexed.tokens.as_slice();
    let mut problems = lexed.problems.into_iter();
    let colons: Vec<usize> = (0..tokens.len())
        .filter(|&at| tokens[at].kind == TokenKind::Symbol(':'))
        .collect();
    let &[first, second] = colons.as_slice() else {
        let problem = problems.next();
        return Err(vec![
            problem.unwrap_or_else(|| wrong_field_count(line, tokens, &colons)),
        ]);
    };
    let mut name = Field::new(&tokens[..first], tokens[first].range.start);
    let mut pattern = Field::new(&tokens[first + 1..second], tokens[second].range.start);
    let mut content = Field::new(&tokens[second + 1..], line.len());
    for problem in problems {
        let field = if problem.range.start < name.end {
            &mut name
        } else if problem.range.start < pattern.end {
            &mut pattern
        } else {
            &mut content
        };
        field.problem.get_or_insert(problem);
    }
    let fields = FieldRanges {
        name: name.range(),
        pattern: pattern.range(),
        content: content.range(),
    };

    let inherited = inherited_word(&name, &content);
    let name = name.cursor().and_then(definition_name);
    let matched = pattern.cursor().and_then(|cursor| {
        if cursor.peek().is_some() {
            parse_match(cursor).map(Some)
        } else if content.tokens.is_empty() {
            Ok(None)
        } else {
            Err(cursor.problem(
                EMPTY_MATCH,
                "注釈内容があるのに、マッチが空です。マッチに部品を書いてください。\
                 1つ前の定義と同じ所に付けるときは `人物 : 人物 : …` のように自分の定義名を、\
                 定義を無効にするときは `人物 : :` のように両方を空にして書いてください",
            ))
        }
    });
    let content = content.cursor().and_then(|cursor| {
        let parsed = parse_content(cursor, inherited)?;
        if let Ok(Some(matched)) = &matched {
            check_labels(&parsed.labels, matched)?;
        }
        Ok(parsed)
    });

    match (name, matched, content) {
        (Ok(name), Ok(matched), Ok(parsed)) => {
            let (pattern, conditions, mut uses) = match matched {
                Some(matched) => (Some(matched.pattern), matched.conditions, matched.uses),
                None => (None, Vec::new(), Vec::new()),
            };
            uses.extend(parsed.inherit);
            let definition = Definition {
                name,
                pattern,
                conditions,
                content: parsed.content,
            };
            Ok(DefinitionLine {
                canonical: render::definition(&definition) == line,
                definition,
                fields,
                uses,
            })
        }
        (name, matched, content) => Err([name.err(), matched.err(), content.err()]
            .into_iter()
            .flatten()
            .collect()),
    }
}

/// `:` が2つでない行の誤り。字句の誤りがない行で呼ぶ。
fn wrong_field_count(line: &str, tokens: &[Token<'_>], colons: &[usize]) -> LineProblem {
    let full_width = tokens.iter().find_map(|token| match token.kind {
        TokenKind::Word(word) => word.find('：').map(|at| token.range.start + at),
        _ => None,
    });
    let (range, message) = if let Some(&extra) = colons.get(2) {
        (
            tokens[extra].range.clone(),
            "欄の区切りの `:` が多すぎます。`定義名 : マッチ : 注釈内容` のように、ちょうど2つ書いてください。\
             文字として書くときは `\":\"` のように囲んでください"
                .to_owned(),
        )
    } else if let Some(at) = full_width {
        (
            at..at + '：'.len_utf8(),
            "全角の「：」は、欄の区切りになりません。\
             `定義名 : マッチ : 注釈内容` のように、半角の `:` で書いてください"
                .to_owned(),
        )
    } else {
        (
            line.len()..line.len(),
            format!(
                "欄の区切りの `:` が{}つ足りません。`定義名 : マッチ : 注釈内容` のように、\
                 注釈内容が空でも、ちょうど2つ書いてください",
                2 - colons.len()
            ),
        )
    };
    LineProblem {
        code: SYNTAX,
        range,
        message,
    }
}

fn definition_name(mut cursor: Cursor<'_>) -> Result<Name, LineProblem> {
    let at_name = cursor;
    let name = cursor.name(
        "行の最初に定義名がありません。`人物 : \"岡本\" :` のように、\
         定義名を `\"` で囲まずに書いてください",
    )?;
    if cursor.peek().is_some() {
        return Err(cursor.problem(
            SYNTAX,
            "定義名の後ろには、欄の区切りの `:` を書いてください。定義名に空白と記号は使えません。\
             語をつなぐときは、`人物.勇者` のように `.` か `_` を使ってください",
        ));
    }
    if RESERVED.contains(&name.as_str()) {
        return Err(at_name.problem(
            NAME_RESERVED,
            format!(
                "「{}」は文法が使う語なので、定義名に使えません。別の名前を付けてください",
                name.as_str()
            ),
        ));
    }
    Ok(name)
}

/// 注釈内容で引き継ぎとして読む語。
///
/// 定義名を読めない行では、裸の語のうち最初のものを定義名とみなす。定義名の誤りから、引き継ぎの誤りを重ねて出さないためである。
fn inherited_word<'a>(name: &Field<'a>, content: &Field<'a>) -> &'a str {
    let attribute = |word: &str| INSTRUCTIONS.contains(&word) || word == "priority";
    match name.tokens {
        [
            Token {
                kind: TokenKind::Word(word),
                ..
            },
        ] if name.problem.is_none() && (attribute(word) || Name::new(word).is_ok()) => {
            if attribute(word) { "" } else { word }
        }
        _ => {
            let joins = |at: Option<usize>| {
                let token = at.and_then(|at| content.tokens.get(at));
                token.is_some_and(|token| matches!(token.kind, TokenKind::Symbol('=' | '$')))
            };
            let bare = content.tokens.iter().enumerate().find_map(|(at, token)| {
                let TokenKind::Word(word) = token.kind else {
                    return None;
                };
                let alone = !joins(at.checked_sub(1)) && !joins(Some(at + 1));
                (alone && !attribute(word)).then_some(word)
            });
            bare.unwrap_or_default()
        }
    }
}

fn check_labels(labels: &[(Name, Range<usize>)], matched: &Match) -> Result<(), LineProblem> {
    match labels
        .iter()
        .find(|(label, _)| !matched.labels.contains(label))
    {
        None => Ok(()),
        Some((label, range)) => {
            let label = label.as_str();
            Err(LineProblem {
                code: LABEL_UNKNOWN,
                range: range.clone(),
                message: format!(
                    "ラベル「{label}」が、この行のマッチにありません。マッチの部品に \
                     `人物${label}` のように付けるか、注釈内容の `${label}` を消してください"
                ),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use kotomaki_core::report::Severity;

    use super::*;
    use crate::codes::{
        ATTRIBUTE_DUPLICATE, ATTRIBUTE_VALUE, CONDITION_VALUE, DIRECTIVE_SYNTAX, NAME_INVALID,
        REGEX_UNSUPPORTED, UNKNOWN_CONDITION,
    };
    use crate::model::{Atom, ContentItem, Instruction};

    const EXAMPLE: &str = r##"# 情報を与える定義と、それをまとめる定義
人物.勇者岡本 : "勇者岡本" | "岡本" group=term : reading="ゆうしゃおかもと" 分類="人物"
人物.賢者ミナ : "賢者ミナ" | "ミナ" group=term : reading="けんじゃみな" 分類="人物"
人物 : 人物.勇者岡本 : 分類="人物"
# 章の初出にだけルビを出す。読みは領域の情報から取る
ルビ.人物初出 : 人物 scope=chapter nth=1 : ruby
# ラベルを付けた部品にだけ効果を付ける
年号 : digit{4,4}$n "年" : class$n="tcy"
# 上の層の定義に足す、絞る、無効にする
人物 : 人物 | 人物.賢者ミナ : 人物
line_start_prohibited : line_start_prohibited not-in=("ー" | "ッ") :
索引.人物 : :
# 1か所だけ抑止する
上書き.0001 : <"" "岡本" "太郎"> suppress=ルビ.人物初出 :
@include "人物.rules"
"##;

    fn file(text: &str) -> RuleFile {
        parse_file(&ProjectPath::new("用語/人物.rules"), text.as_bytes())
    }

    fn definition(line: &str) -> Arc<DefinitionLine> {
        match parse_line(line) {
            Ok(LineKind::Definition(definition)) => definition,
            other => panic!("{line}: {other:?}"),
        }
    }

    /// 誤りごとの種別と、範囲が指す文字列と、範囲の始まり。
    fn problems(line: &str) -> Vec<(RuleCode, &str, usize)> {
        parse_line(line)
            .expect_err(line)
            .into_iter()
            .map(|problem| {
                assert!(!problem.message.is_empty(), "{line}");
                let start = problem.range.start;
                (problem.code, &line[problem.range], start)
            })
            .collect()
    }

    fn assert_only_problem(line: &str, code: RuleCode, pointed: &str, at: usize, hint: &str) {
        assert_eq!(problems(line), [(code, pointed, at)], "{line}");
        let message = &parse_line(line).unwrap_err()[0].message;
        assert!(message.contains(hint), "{line}: {message}");
    }

    fn used<'a>(line: &'a str, definition: &DefinitionLine) -> Vec<&'a str> {
        let uses = definition.uses.iter();
        uses.map(|range| &line[range.clone()]).collect()
    }

    fn referenced(definition: &DefinitionLine) -> Vec<&str> {
        let references = definition.definition.references().into_iter();
        references.map(|used| used.name.as_str()).collect()
    }

    /// 行の中身。
    fn content<'a>(file: &'a RuleFile, line: &ParsedLine) -> &'a str {
        &file.text[line.range.start.offset..line.range.end.offset]
    }

    #[test]
    fn the_whole_example_is_read_without_reports() {
        let file = file(EXAMPLE);
        assert_eq!(file.reports, []);
        assert_eq!(file.text, EXAMPLE);
        let kinds: String = file
            .lines
            .iter()
            .map(|line| match &line.kind {
                LineKind::Comment => '#',
                LineKind::Definition(definition) => {
                    assert!(definition.canonical, "{}", content(&file, line));
                    'd'
                }
                LineKind::Include(include) => {
                    assert_eq!(include.path, "人物.rules");
                    '@'
                }
                LineKind::Blank | LineKind::NoInherit | LineKind::Invalid => '?',
            })
            .collect();
        assert_eq!(kinds, "#ddd#d#d#ddd#d@");
    }

    #[test]
    fn lines_are_told_apart_by_their_first_character() {
        for line in ["", " ", "\t \t"] {
            assert_eq!(parse_line(line), Ok(LineKind::Blank), "{line:?}");
        }
        for line in ["#", " \t# a : \"", "#@include"] {
            assert_eq!(parse_line(line), Ok(LineKind::Comment), "{line:?}");
        }
        assert_eq!(parse_line(" @no-inherit "), Ok(LineKind::NoInherit));
        let include = IncludeLine {
            path: "a.rules".to_owned(),
            path_range: 9..18,
        };
        assert_eq!(
            parse_line(r#"@include "a.rules""#),
            Ok(LineKind::Include(include))
        );
    }

    #[test]
    fn a_definition_has_three_fields_with_ranges() {
        for (line, fields) in [
            (
                "\t人物 :\"岡本\"  fold=kana: 人物  ruby ",
                ["人物", "\"岡本\"  fold=kana", "人物  ruby"],
            ),
            ("a:b:a", ["a", "b", "a"]),
            (r#"a : ":" : b=":""#, ["a", r#"":""#, r#"b=":""#]),
            ("a : /[:]/ : b=\"\"", ["a", "/[:]/", "b=\"\""]),
        ] {
            let ranges = definition(line).fields.clone();
            let written = [ranges.name, ranges.pattern, ranges.content].map(|range| &line[range]);
            assert_eq!(written, fields, "{line}");
        }
        let fields = definition("a :  : ").fields.clone();
        assert_eq!((fields.pattern, fields.content), (5..5, 7..7));
    }

    #[test]
    fn spaces_do_not_change_the_definition_but_make_it_not_canonical() {
        let canonical = r#"a : ("x" | b){1,2}$n not-in=c : a class$n="t""#;
        let expected = definition(canonical);
        assert!(expected.canonical);
        for line in [
            r#"a:("x"|b){1,2}$n not-in=c:a class$n="t""#,
            " a\t:  ( \"x\" | b ) { 1 , 2 } $ n  not-in = c :\ta  class $ n = \"t\"  ",
            r#"a : ("x" | b){1,2}$n not-in=c : a class$n="t" "#,
            r#" a : ("x" | b){1,2}$n not-in=c : a class$n="t""#,
            r#"a : ("\u{78}" | b){1,2}$n not-in=c : a class$n="t""#,
        ] {
            let read = definition(line);
            assert_eq!(read.definition, expected.definition, "{line}");
            assert!(!read.canonical, "{line}");
        }
        assert!(definition("a : :").canonical);
        assert!(!definition("a ::").canonical);
        assert_eq!(file("a ::\n").reports, []);
    }

    #[test]
    fn used_names_are_in_the_order_of_the_references() {
        for (line, names) in [
            (
                "人物 : (人物 | 敵[分類=\"魔\"]){1,2}$n digit not-in=(か | 人物) has=body.word[x] \
                 : 分類=\"人物\" 人物 class$n=\"tcy\"",
                vec!["人物", "敵", "digit", "か", "人物", "body.word", "人物"],
            ),
            (
                "a : <\"a\" \"b\" \"c\"> force=d in=e : a",
                vec!["d", "e", "a"],
            ),
            ("a : \"a\" : reading=\"a\"", vec![]),
        ] {
            let read = definition(line);
            assert_eq!(used(line, &read), names, "{line}");
            assert_eq!(referenced(&read), names, "{line}");
        }
    }

    #[test]
    fn an_empty_match_needs_empty_content() {
        assert!(definition("a : :").definition.is_disabling());
        let parts = definition(r#"a : "x" :"#);
        assert!(!parts.definition.is_disabling());
        assert_eq!(parts.definition.content.items, []);
        assert_only_problem("人物 : : ruby", EMPTY_MATCH, "", 9, "人物 : 人物 :");
        assert_only_problem("a :  : a", EMPTY_MATCH, "", 5, "無効");
        assert_only_problem("a : : ruby$n", EMPTY_MATCH, "", 4, "マッチ");
        assert_only_problem("a : : # x", SYNTAX, "# x", 6, "コメント");
        assert_eq!(
            problems("a : : class"),
            [(EMPTY_MATCH, "", 4), (ATTRIBUTE_VALUE, "class", 6)]
        );
        assert_only_problem("a : scope=chapter :", SYNTAX, "scope", 4, "部品");
    }

    #[test]
    fn a_definition_name_is_one_valid_word_that_is_not_reserved() {
        for name in RESERVED {
            let line = format!("{name} : \"a\" :");
            assert_only_problem(&line, NAME_RESERVED, name, 0, "別の名前");
        }
        assert_eq!(
            definition("scope : scope :").definition.name.as_str(),
            "scope"
        );
        assert_only_problem("a-b : \"a\" :", NAME_INVALID, "-", 1, "名前に使えません");
        assert_only_problem("1a : \"a\" :", NAME_INVALID, "1a", 0, "始めて");
        assert_only_problem(" : \"a\" :", SYNTAX, "", 1, "定義名");
        assert_only_problem("\"a\" : \"a\" :", SYNTAX, "\"a\"", 0, "定義名");
        assert_only_problem("勇者 岡本 : \"a\" :", SYNTAX, "岡本", 7, "`.`");
        assert_only_problem("a$n : \"a\" :", SYNTAX, "$", 1, "`:`");
    }

    #[test]
    fn a_label_must_be_in_the_match() {
        definition(r#"a : ("x"$n | "y"$m) : ruby$m="よ" class$n="t""#);
        assert_only_problem(
            r#"人物 : "x"$n : ruby$n 読み$m="よ" class$k="t""#,
            LABEL_UNKNOWN,
            "m",
            31,
            "$m",
        );
        assert_only_problem(r#"a : "x" : ruby$n"#, LABEL_UNKNOWN, "n", 15, "$n");
    }

    #[test]
    fn an_unread_match_does_not_make_labels_unknown() {
        assert_only_problem(r#"a : "x"$n ] : ruby$n"#, SYNTAX, "]", 10, "書けません");
        assert_only_problem(r#"a : 'x'$n : ruby$n"#, SYNTAX, "'", 4, "`\"…\"`");
        assert_only_problem(r#"a : !"x"$n : ruby$n"#, SYNTAX, "!", 4, "not-in");
    }

    #[test]
    fn each_field_has_its_first_problem_only() {
        assert_eq!(
            problems(r#"1a : /^a/ when=b : class class ! ?"#),
            [
                (NAME_INVALID, "1a", 0),
                (REGEX_UNSUPPORTED, "^", 6),
                (SYNTAX, "!", 31),
            ]
        );
        assert_eq!(
            problems(r#"when : a | ! b=c + : x="1" x="2""#),
            [
                (NAME_RESERVED, "when", 0),
                (SYNTAX, "!", 11),
                (ATTRIBUTE_DUPLICATE, "x", 27),
            ]
        );
    }

    #[test]
    fn an_unread_definition_name_does_not_make_the_inheritance_wrong() {
        assert_only_problem("人!物 : \"a\" : ruby 人物", SYNTAX, "!", 3, "文字列");
        assert_only_problem("勇者 岡本 : \"a\" : 勇者", SYNTAX, "岡本", 7, "定義名");
        assert_only_problem("「人物」 : \"a\" : 人物", NAME_INVALID, "「", 0, "名前");
        assert_only_problem("tcy : \"a\"$n : tcy$n", NAME_RESERVED, "tcy", 0, "別の名前");
        assert_only_problem("when : \"a\" : when", NAME_RESERVED, "when", 0, "別の名前");
        for content in ["よみ=\"a\" 人物", "ruby$n 人物", "人物 priority=1"] {
            let line = format!("人!物 : \"a\"$n : {content}");
            assert_only_problem(&line, SYNTAX, "!", 3, "文字列");
        }
        assert_eq!(
            problems("人!物 : \"a\" : class"),
            [(SYNTAX, "!", 3), (ATTRIBUTE_VALUE, "class", 16)]
        );
    }

    #[test]
    fn a_definition_has_exactly_two_colons() {
        for (line, missing) in [("人物", "2つ"), ("人物 : \"岡本\"", "1つ"), ("- a", "2つ")]
        {
            assert_only_problem(line, SYNTAX, "", line.len(), missing);
        }
        assert_only_problem("a : b : c : d : e", SYNTAX, ":", 10, "`\":\"`");
        assert_only_problem("人物：岡本 : ruby", SYNTAX, "：", 6, "半角");
        assert_only_problem("a : 人物：ruby", SYNTAX, "：", 10, "半角");
    }

    #[test]
    fn a_lexical_problem_hides_the_wrong_number_of_colons() {
        for (line, pointed, at) in [
            (r#"a : "岡本 : ruby"#, r#""岡本 : ruby"#, 4),
            ("a : /x : ruby", "/x : ruby", 4),
            ("a # b : c", "# b : c", 2),
            ("a : 'b:c' : d", "'", 4),
            ("\u{3000}", "\u{3000}", 0),
        ] {
            assert_eq!(problems(line), [(SYNTAX, pointed, at)], "{line}");
        }
    }

    #[test]
    fn a_directive_has_one_problem() {
        assert_only_problem("@include", DIRECTIVE_SYNTAX, "", 8, "@include");
        assert_only_problem("@include \"a", DIRECTIVE_SYNTAX, "\"a", 9, "閉じて");
        assert_only_problem("@no-inherit # a", DIRECTIVE_SYNTAX, "# a", 12, "コメント");
        assert_only_problem("@x ! ?", DIRECTIVE_SYNTAX, "!", 3, "書けません");
    }

    #[test]
    fn wrong_lines_are_reported_and_the_others_are_read() {
        let file = file(
            "人物 : \"岡本\" :\n敵 : /(?=a)/ :\n\n魔王 : \"魔王\" x=y :\nb : \"b\"\nc : c : d=\"\"",
        );
        let reports: Vec<_> = file
            .reports
            .iter()
            .map(|report| {
                assert_eq!(report.path, ProjectPath::new("用語/人物.rules"));
                assert_eq!(report.severity, Severity::Error);
                let range = report.range.unwrap();
                let written = &file.text[range.start.offset..range.end.offset];
                let (start, end) = (range.start, range.end);
                (report.code, written, start.line, start.column, end.column)
            })
            .collect();
        assert_eq!(
            reports,
            [
                (REGEX_UNSUPPORTED.code, "(?=", 2, 6, 9),
                (UNKNOWN_CONDITION.code, "x", 4, 11, 12),
                (SYNTAX.code, "", 5, 8, 8),
            ]
        );
        let names: Vec<_> = file
            .lines
            .iter()
            .map(|line| match &line.kind {
                LineKind::Definition(read) => read.definition.name.as_str(),
                LineKind::Invalid => "誤り",
                _ => "",
            })
            .collect();
        assert_eq!(names, ["人物", "誤り", "", "誤り", "誤り", "c"]);
    }

    #[test]
    fn reports_of_one_line_are_sorted() {
        let file = file("1a : a b=c : class\n! : :\n");
        let codes: Vec<_> = file.reports.iter().map(|report| report.code).collect();
        assert_eq!(
            codes,
            [NAME_INVALID, UNKNOWN_CONDITION, ATTRIBUTE_VALUE, SYNTAX].map(|rule| rule.code)
        );
        let mut sorted = file.reports.clone();
        sort_reports(&mut sorted);
        assert_eq!(file.reports, sorted);
    }

    #[test]
    fn lines_end_with_lf_crlf_or_a_lone_cr() {
        let expected = file("a : \"あ\" :\n\n# x\n@no-inherit");
        for (ending, newline) in [
            ("\n", Newline::Lf),
            ("\r\n", Newline::CrLf),
            ("\r", Newline::Cr),
        ] {
            let read = file(&["a : \"あ\" :", "", "# x", "@no-inherit"].join(ending));
            assert_eq!(read.reports, []);
            assert_eq!(read.newline, newline);
            assert!(!read.ends_with_newline);
            assert_eq!(read.lines.len(), 4);
            for (line, same) in read.lines.iter().zip(&expected.lines) {
                assert_eq!(line.kind, same.kind);
                assert_eq!(line.number, same.number);
                assert_eq!(line.range.start.line, line.number);
                assert_eq!(line.range.end.line, line.number);
                assert_eq!(line.range.start.column, 1);
                assert_eq!(content(&read, line), content(&expected, same));
            }
        }
    }

    #[test]
    fn the_last_line_ending_is_the_one_of_the_file() {
        for (text, newline, ends, lines) in [
            ("", Newline::Lf, false, 0),
            ("#", Newline::Lf, false, 1),
            ("\n", Newline::Lf, true, 1),
            ("#\n#\r\n", Newline::CrLf, true, 2),
            ("#\r\n#\n#", Newline::Lf, false, 3),
            ("\n\r", Newline::Cr, true, 2),
            ("\r\r\n", Newline::CrLf, true, 2),
            ("\u{feff}", Newline::Lf, false, 0),
            ("\u{feff}\r\n", Newline::CrLf, true, 1),
        ] {
            let read = file(text);
            assert_eq!(
                (read.newline, read.ends_with_newline, read.lines.len()),
                (newline, ends, lines),
                "{text:?}"
            );
            assert_eq!(read.reports, [], "{text:?}");
        }
    }

    #[test]
    fn a_leading_bom_is_not_part_of_the_first_line() {
        let text = "\u{feff}人物 : 敵 | 魔王 : 人物\r\n\u{feff}# x";
        let read = file(text);
        assert_eq!(read.text, text);
        let first = &read.lines[0];
        assert_eq!((first.range.start.offset, first.range.start.column), (3, 1));
        let LineKind::Definition(definition) = &first.kind else {
            panic!("{first:?}");
        };
        assert!(definition.canonical);
        let index = LineIndex::new(&read.text);
        let uses: Vec<_> = definition
            .uses
            .iter()
            .map(|range| {
                let start = first.range.start.offset;
                let range = index.range(start + range.start..start + range.end);
                let written = &read.text[range.start.offset..range.end.offset];
                (written, range.start.column)
            })
            .collect();
        assert_eq!(uses, [("敵", 6), ("魔王", 10), ("人物", 15)]);

        assert_eq!(read.lines[1].kind, LineKind::Invalid);
        assert_eq!(read.reports.len(), 1);

        let wrong = file("\u{feff}1a : \"a\" :")
            .reports
            .remove(0)
            .range
            .unwrap();
        assert_eq!((wrong.start.offset, wrong.start.column), (3, 1));
    }

    #[test]
    fn a_file_that_is_not_utf8_has_one_report_and_nothing_else() {
        let path = ProjectPath::new("a.rules");
        let read = parse_file(&path, b"a : \"a\" :\n1 : 2 : 3\nb \xE3\x81 : :\n\xFF");
        assert_eq!((read.text.as_str(), read.lines.as_slice()), ("", &[][..]));
        assert_eq!((read.newline, read.ends_with_newline), (Newline::Lf, false));
        let [report] = read.reports.as_slice() else {
            panic!("{:?}", read.reports);
        };
        assert_eq!((report.code, &report.path), (INVALID_UTF8.code, &path));
        assert!(report.message.contains("UTF-8"));
        let range = report.range.unwrap();
        assert_eq!((range.start.line, range.start.column), (3, 3));
        assert_eq!(range.start, range.end);
    }

    #[test]
    fn the_same_bytes_give_the_same_result() {
        for text in [EXAMPLE, "1 : a when=b : class\r\n!"] {
            assert_eq!(file(text), file(text));
        }
    }

    #[test]
    fn parentheses_nest_up_to_250_levels_in_a_line() {
        let nested = |levels: usize| {
            let (open, close) = ("(".repeat(levels), ")".repeat(levels));
            format!("a : {open}b{close} : a")
        };
        let line = nested(250);
        let read = definition(&line);
        assert!(read.canonical);
        assert_eq!(used(&line, &read), ["b", "a"]);
        assert_eq!(referenced(&read), ["b", "a"]);
        assert_eq!(read.definition.clone(), read.definition);
        assert_only_problem(&nested(251), SYNTAX, "(", 254, "250");
        assert_only_problem(&nested(100_000), SYNTAX, "(", 254, "250");
        let value = nested(251).replace(": (", ": a in=(");
        assert_only_problem(&value, CONDITION_VALUE, "(", 259, "250");
    }

    #[test]
    fn instructions_and_parts_reach_the_definition() {
        let read = definition("a : \"x\" : tcy");
        let pattern = read.definition.pattern.as_ref().unwrap();
        assert_eq!(pattern.branches[0].items[0].atom, Atom::Text("x".into()));
        assert_eq!(
            read.definition.content.items,
            [ContentItem::Instruction {
                instruction: Instruction::Tcy,
                target: None
            }]
        );
    }

    #[test]
    fn reading_time_grows_with_the_length_only() {
        const LIMIT: Duration = Duration::from_secs(60);
        let long_line = format!("a : {} : {}", "b ".repeat(200_000), "1 ".repeat(200_000));
        let long_file = "人物 : 敵 : ruby\n1 : 2 : 3\n".repeat(50_000);
        let start = Instant::now();
        assert_eq!(file(&long_line).reports.len(), 1);
        let read = file(&long_file);
        assert_eq!(read.lines.len(), 100_000);
        assert_eq!(read.reports.len(), 150_000);
        assert!(start.elapsed() < LIMIT, "{:?}", start.elapsed());
    }

    const LINE_FRAGMENTS: &[&str] = &[
        "\n",
        "\n",
        "\r\n",
        "\r",
        " ",
        "\t",
        "\u{3000}",
        "\u{feff}",
        ":",
        ":",
        " : ",
        "：",
        "#",
        "@",
        "@include ",
        "@no-inherit",
        "\"",
        "\"a\"",
        "\"\\",
        "\\u{3042}",
        "\\u{",
        "/",
        "/a/",
        "/[",
        "|",
        "(",
        ")",
        "{1,2}",
        "{",
        "}",
        ",",
        "$",
        "$n",
        "[",
        "]",
        "[a=\"b\"]",
        "=",
        "<",
        ">",
        "a",
        "人物",
        "か\u{3099}",
        "1",
        "-",
        "..",
        "when=",
        "in=",
        "nth=1",
        "class",
        "priority",
        "!",
        "\0",
        "\u{85}",
        "\u{2028}",
        "𠮷",
    ];
    const MATCH_FRAGMENTS: &[&str] = &[
        "\"岡本\" ",
        "/[0-9]+/ ",
        "a ",
        "人物 ",
        "人物[分類=\"敵\"] ",
        "(a | \"b\"){1,2} ",
        "| ",
        "敵$n ",
        "(a$m) ",
        "<\"\" \"a\" \"b\"> ",
        "fold=kana ",
        "not-in=(a | 人物) ",
        "has=敵 ",
        "suppress=a ",
        "scope=chapter ",
        "nth=2.. ",
    ];
    const CONTENT_FRAGMENTS: &[&str] = &[
        "人物 ",
        "ruby ",
        "ruby$n=\"よ|み\" ",
        "class$m=\"tcy\" ",
        "分類=\"\\t:\" ",
        "priority=-1 ",
        "\"a b\"=\"\" ",
        "tcy ",
    ];

    /// 同じ種からいつも同じ数の列を作る（SplitMix64）。
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut mixed = self.0;
            mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            mixed ^ (mixed >> 31)
        }

        fn below(&mut self, limit: usize) -> usize {
            (self.next() % limit as u64) as usize
        }

        fn fragments(&mut self, from: &[&str], most: usize) -> String {
            let count = self.below(most + 1);
            (0..count).map(|_| from[self.below(from.len())]).collect()
        }
    }

    fn input(seed: u64) -> Vec<u8> {
        let mut random = Random(seed);
        match random.below(4) {
            0 => (0..random.below(40)).map(|_| random.next() as u8).collect(),
            1 | 2 => random.fragments(LINE_FRAGMENTS, 14).into_bytes(),
            _ => {
                let parts = random.fragments(MATCH_FRAGMENTS, 3);
                let content = random.fragments(CONTENT_FRAGMENTS, 3);
                let mut bytes = format!("人物 : {parts}: {content}\n").into_bytes();
                if random.below(4) == 0 {
                    let at = random.below(bytes.len());
                    bytes[at] = random.next() as u8;
                }
                bytes
            }
        }
    }

    /// 読んだ結果どうしが食い違わないことを確かめ、定義の数を返す。
    fn check_consistency(bytes: &[u8]) -> usize {
        let path = ProjectPath::new("a.rules");
        let read = parse_file(&path, bytes);
        let Ok(text) = str::from_utf8(bytes) else {
            assert_eq!((read.text.as_str(), read.lines.len()), ("", 0));
            assert_eq!(read.reports.len(), 1);
            return 0;
        };
        assert_eq!(read.text, text);
        if let Err(problems) = parse_line(text) {
            assert!((1..=3).contains(&problems.len()));
            for problem in problems {
                assert!(text.get(problem.range).is_some());
            }
        }

        let mut definitions = 0;
        let mut end = if text.starts_with('\u{feff}') { 3 } else { 0 };
        for (index, line) in read.lines.iter().enumerate() {
            assert_eq!(line.number, index + 1);
            assert_eq!(line.range.start.line, line.number);
            let between = &text[end..line.range.start.offset];
            assert_eq!(index == 0, between.is_empty());
            assert!(["", "\n", "\r\n", "\r"].contains(&between));
            end = line.range.end.offset;
            let written = content(&read, line);
            assert!(!written.contains(['\n', '\r']));
            let in_line = |report: &&Report| report.range.unwrap().start.line == line.number;
            let reports = read.reports.iter().filter(in_line).count();
            assert_eq!(line.kind == LineKind::Invalid, reports > 0);
            match (&line.kind, parse_line(written)) {
                (LineKind::Invalid, Err(problems)) => assert_eq!(problems.len(), reports),
                (kind, alone) => assert_eq!(alone.as_ref(), Ok(kind)),
            }
            if let LineKind::Definition(line) = &line.kind {
                definitions += 1;
                assert_eq!(used(written, line), referenced(line));
                let canonical = render::definition(&line.definition);
                assert_eq!(line.canonical, canonical == written);
                let again = definition(&canonical);
                assert!(again.canonical, "{canonical}");
                assert_eq!(again.definition, line.definition, "{canonical}");
            }
        }
        assert_eq!(read.ends_with_newline, text.ends_with(['\n', '\r']));
        assert!(["", "\n", "\r\n", "\r"].contains(&&text[end..]));
        definitions
    }

    #[test]
    fn any_bytes_are_read_consistently() {
        const SEEDS: u64 = 20_000;
        let mut definitions = 0;
        for seed in 0..SEEDS {
            let bytes = input(seed);
            definitions += std::panic::catch_unwind(|| check_consistency(&bytes))
                .unwrap_or_else(|_| panic!("種 {seed}: {:?}", String::from_utf8_lossy(&bytes)));
        }
        assert!(definitions > 500, "{definitions}");
    }
}
