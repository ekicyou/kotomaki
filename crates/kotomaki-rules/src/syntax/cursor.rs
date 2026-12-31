//! 1つの欄の字句を先頭から読み進め、名前と属性の条件を読む。

use std::ops::Range;

use super::LineProblem;
use super::lexer::{Token, TokenKind};
use crate::codes::{NAME_INVALID, RuleCode, SYNTAX};
use crate::model::{AttributeName, AttributeTest, Name, NameError};

const FILTER_FORM: &str = "属性の条件は、`[分類=\"人物\" reading]` のように、\
    名前か `名前=\"値\"` を1つ以上、空白で区切って `[` と `]` のあいだに書いてください";

/// 1つの欄の、まだ読んでいない字句。
#[derive(Clone, Copy, Debug)]
pub(super) struct Cursor<'a> {
    rest: &'a [Token<'a>],
    end: usize,
}

impl<'a> Cursor<'a> {
    /// `end` は、欄の終わりの、行の中のバイトの位置。足りないものを報告するときに使う。
    pub(super) fn new(tokens: &'a [Token<'a>], end: usize) -> Self {
        Self { rest: tokens, end }
    }

    pub(super) fn peek(&self) -> Option<&'a TokenKind<'a>> {
        self.rest.first().map(|token| &token.kind)
    }

    /// 次の字句の範囲。残っていなければ、欄の終わりの幅のない範囲。
    pub(super) fn range(&self) -> Range<usize> {
        self.rest
            .first()
            .map_or(self.end..self.end, |token| token.range.clone())
    }

    pub(super) fn bump(&mut self) {
        self.rest = self.rest.get(1..).unwrap_or_default();
    }

    pub(super) fn at(&self, symbol: char) -> bool {
        self.peek() == Some(&TokenKind::Symbol(symbol))
    }

    /// 次が `キー=` の形か。
    pub(super) fn at_key(&self) -> bool {
        matches!(
            self.rest,
            [
                Token {
                    kind: TokenKind::Word(_),
                    ..
                },
                Token {
                    kind: TokenKind::Symbol('='),
                    ..
                },
                ..
            ]
        )
    }

    /// 次がこの記号なら読み進める。
    pub(super) fn eat(&mut self, symbol: char) -> bool {
        let found = self.at(symbol);
        if found {
            self.bump();
        }
        found
    }

    pub(super) fn expect(&mut self, symbol: char, message: &str) -> Result<(), LineProblem> {
        if self.eat(symbol) {
            Ok(())
        } else {
            Err(self.problem(SYNTAX, message))
        }
    }

    /// 次の字句の範囲を指す誤り。
    pub(super) fn problem(&self, code: RuleCode, message: impl Into<String>) -> LineProblem {
        LineProblem {
            code,
            range: self.range(),
            message: message.into(),
        }
    }

    /// 文字列。空でもよい。
    pub(super) fn text(&mut self, missing: &str) -> Result<String, LineProblem> {
        let Some(TokenKind::Text(text)) = self.peek() else {
            return Err(self.problem(SYNTAX, missing));
        };
        self.bump();
        Ok(text.clone())
    }

    /// 定義名かラベル。予約語は断らない。
    pub(super) fn name(&mut self, missing: &str) -> Result<Name, LineProblem> {
        let Some(TokenKind::Word(word)) = self.peek() else {
            return Err(self.problem(SYNTAX, missing));
        };
        let name = Name::new(word).map_err(|error| self.name_problem(word, error))?;
        self.bump();
        Ok(name)
    }

    fn name_problem(&self, word: &str, error: NameError) -> LineProblem {
        let mut problem = self.problem(NAME_INVALID, "");
        problem.message = match error {
            NameError::InvalidCharacter { at } => {
                let c = word[at..].chars().next().unwrap_or_default();
                problem.range.start += at;
                problem.range.end = problem.range.start + c.len_utf8();
                format!(
                    "「{c}」は名前に使えません。使えるのは、文字、数字、`_`、`.` です。\
                     文法の記号は半角で書いてください"
                )
            }
            NameError::InvalidStart | NameError::Empty => {
                format!("「{word}」は名前として読めません。名前は、文字か `_` で始めてください")
            }
            NameError::NotNfc => format!(
                "名前「{word}」に、濁点などを分けた文字があります。\
                 1文字にまとめた形（NFC）で書いてください"
            ),
        };
        problem
    }

    /// 属性の名前。名前の形に合わないときだけ、文字列で書ける。
    pub(super) fn attribute_name(&mut self, missing: &str) -> Result<AttributeName, LineProblem> {
        let (text, quoted) = match self.peek() {
            Some(TokenKind::Word(word)) => (*word, false),
            Some(TokenKind::Text(text)) => (text.as_str(), true),
            _ => return Err(self.problem(SYNTAX, missing)),
        };
        match Name::new(text) {
            Ok(_) if quoted => {
                return Err(self.problem(
                    SYNTAX,
                    format!(
                        "属性の名前「{text}」は、`\"` で囲まずに書いてください。\
                         囲むのは、空白や記号を含む名前だけです"
                    ),
                ));
            }
            Err(error) if !quoted => return Err(self.name_problem(text, error)),
            _ => {}
        }
        let name = AttributeName::new(text).map_err(|_| {
            self.problem(
                SYNTAX,
                "属性の名前が空です。`\"` の中に、1文字以上の名前を書いてください",
            )
        })?;
        self.bump();
        Ok(name)
    }

    /// 属性の条件の並び：`[名前 名前="値"]`。
    pub(super) fn filter(&mut self) -> Result<Vec<AttributeTest>, LineProblem> {
        self.expect('[', FILTER_FORM)?;
        let mut tests = Vec::new();
        while tests.is_empty() || !self.eat(']') {
            let name = self.attribute_name(FILTER_FORM)?;
            let value = if self.eat('=') {
                Some(self.text(FILTER_FORM)?)
            } else {
                None
            };
            tests.push(AttributeTest { name, value });
        }
        Ok(tests)
    }
}

/// 符号のない整数。誤りのときは説明を返す。
pub(super) fn uint(word: &str) -> Result<u32, String> {
    let digits = word.bytes().all(|byte| byte.is_ascii_digit());
    if !digits || word.is_empty() || (word.starts_with('0') && word != "0") {
        return Err(format!(
            "「{word}」は 0 以上の整数ではありません。\
             半角の数字で、先頭に 0 や符号を付けずに書いてください"
        ));
    }
    word.parse().map_err(|_| {
        format!(
            "{word} は大きすぎます。{} 以下の数を書いてください",
            u32::MAX
        )
    })
}
