//! Splits a DAX formula into tokens, following the DAX syntax reference:
//! `'Table Name'` and bare table names, `[Column]` and `[Measure]` names,
//! double-quoted text with `""` for a quote, numbers, the operators and
//! the `--`, `//` and `/* */` comments.

use super::DaxError;

/// One operator of the DAX syntax.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Operator {
    Plus,
    Minus,
    Times,
    Divide,
    Power,
    Concatenate,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    And,
    Or,
}

/// One token of a DAX formula.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Token {
    Number(f64),
    Text(Box<str>),
    /// A bare word: a function, table, variable or keyword name.
    Word(Box<str>),
    /// A `'quoted'` table name.
    QuotedTable(Box<str>),
    /// A `[bracketed]` column or measure name.
    Bracketed(Box<str>),
    Operator(Operator),
    OpenParen,
    CloseParen,
    OpenBrace,
    CloseBrace,
    Comma,
}

const BLOCK_COMMENT_OPEN: &str = "/*";
const BLOCK_COMMENT_CLOSE: &str = "*/";

/// One token with its byte span in the formula text.
#[derive(Clone, Debug)]
pub(crate) struct Spanned {
    pub(crate) token: Token,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// The tokens of `text`, without a leading `=`.
pub(crate) fn tokens(text: &str) -> Result<Vec<Token>, DaxError> {
    Ok(spanned_tokens(text)?
        .into_iter()
        .map(|spanned| spanned.token)
        .collect())
}

/// The tokens of `text` with their spans in `text`; a leading `=` is
/// skipped.
pub(crate) fn spanned_tokens(text: &str) -> Result<Vec<Spanned>, DaxError> {
    let trimmed = text.trim_start();
    let body = trimmed.strip_prefix('=').unwrap_or(trimmed);
    let mut lexer = Lexer {
        text: body,
        position: 0,
        tokens: Vec::new(),
    };
    while lexer.skip_space_and_comments()? {
        lexer.token()?;
    }
    let offset = text.len() - body.len();
    for spanned in &mut lexer.tokens {
        spanned.start += offset;
        spanned.end += offset;
    }
    Ok(lexer.tokens)
}

struct Lexer<'a> {
    text: &'a str,
    position: usize,
    tokens: Vec<Spanned>,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.position..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Skips white space and comments; `false` at the end of the text.
    fn skip_space_and_comments(&mut self) -> Result<bool, DaxError> {
        loop {
            let rest = self.rest();
            let skipped = rest.len() - rest.trim_start().len();
            self.position += skipped;
            let trimmed = self.rest();
            let step = if trimmed.starts_with("--") || trimmed.starts_with("//") {
                trimmed.find('\n').unwrap_or(trimmed.len())
            } else if let Some(comment) = trimmed.strip_prefix(BLOCK_COMMENT_OPEN) {
                let end = comment.find(BLOCK_COMMENT_CLOSE).ok_or(DaxError::Syntax)?;
                BLOCK_COMMENT_OPEN.len() + end + BLOCK_COMMENT_CLOSE.len()
            } else {
                return Ok(!trimmed.is_empty());
            };
            self.position += step;
        }
    }

    fn token(&mut self) -> Result<(), DaxError> {
        let Some(first) = self.peek() else {
            return Err(DaxError::Syntax);
        };
        let start = self.position;
        let token = match first {
            '"' => Token::Text(self.quoted('"')?.into()),
            '\'' => Token::QuotedTable(self.quoted('\'')?.into()),
            '[' => Token::Bracketed(self.bracketed()?.into()),
            '0'..='9' | '.' => Token::Number(self.number()?),
            '(' => self.punctuation(Token::OpenParen),
            ')' => self.punctuation(Token::CloseParen),
            '{' => self.punctuation(Token::OpenBrace),
            '}' => self.punctuation(Token::CloseBrace),
            ',' => self.punctuation(Token::Comma),
            letter if letter.is_alphabetic() || letter == '_' => Token::Word(self.word().into()),
            _ => Token::Operator(self.operator()?),
        };
        self.tokens.push(Spanned {
            token,
            start,
            end: self.position,
        });
        Ok(())
    }

    /// A one-character token.
    const fn punctuation(&mut self, token: Token) -> Token {
        self.position += 1;
        token
    }

    /// Text between `quote`s, where a doubled quote stands for one.
    fn quoted(&mut self, quote: char) -> Result<String, DaxError> {
        let mut text = String::new();
        let mut chars = self.rest().char_indices().skip(1);
        while let Some((offset, character)) = chars.next() {
            if character != quote {
                text.push(character);
                continue;
            }
            if self.rest()[offset + 1..].starts_with(quote) {
                text.push(quote);
                chars.next();
                continue;
            }
            self.position += offset + 1;
            return Ok(text);
        }
        Err(DaxError::Syntax)
    }

    /// The name inside `[...]`, where `]]` stands for `]`.
    fn bracketed(&mut self) -> Result<String, DaxError> {
        let mut name = String::new();
        let mut chars = self.rest().char_indices().skip(1);
        while let Some((offset, character)) = chars.next() {
            if character != ']' {
                name.push(character);
                continue;
            }
            if self.rest()[offset + 1..].starts_with(']') {
                name.push(']');
                chars.next();
                continue;
            }
            self.position += offset + 1;
            return if name.trim().is_empty() {
                Err(DaxError::Syntax)
            } else {
                Ok(name)
            };
        }
        Err(DaxError::Syntax)
    }

    fn number(&mut self) -> Result<f64, DaxError> {
        let rest = self.rest();
        let mut end = rest
            .find(|character: char| !(character.is_ascii_digit() || character == '.'))
            .unwrap_or(rest.len());
        // An exponent: `1E3`, `2.5e-4`.
        if let Some(exponent) = rest[end..].strip_prefix(['e', 'E']) {
            let signed = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
            let digits = signed
                .find(|character: char| !character.is_ascii_digit())
                .unwrap_or(signed.len());
            if digits > 0 {
                end = rest.len() - signed.len() + digits;
            }
        }
        let number = rest[..end].parse().map_err(|_ignored| DaxError::Syntax)?;
        self.position += end;
        Ok(number)
    }

    fn word(&mut self) -> &str {
        let start = self.position;
        let rest = self.rest();
        let end = rest
            .find(|character: char| {
                !(character.is_alphanumeric() || character == '_' || character == '.')
            })
            .unwrap_or(rest.len());
        self.position += end;
        &self.text[start..start + end]
    }

    fn operator(&mut self) -> Result<Operator, DaxError> {
        const OPERATORS: [(&str, Operator); 14] = [
            ("<>", Operator::NotEqual),
            ("<=", Operator::LessOrEqual),
            (">=", Operator::GreaterOrEqual),
            ("&&", Operator::And),
            ("||", Operator::Or),
            ("+", Operator::Plus),
            ("-", Operator::Minus),
            ("*", Operator::Times),
            ("/", Operator::Divide),
            ("^", Operator::Power),
            ("&", Operator::Concatenate),
            ("=", Operator::Equal),
            ("<", Operator::Less),
            (">", Operator::Greater),
        ];
        let rest = self.rest();
        let (spelling, operator) = OPERATORS
            .iter()
            .find(|(spelling, _)| rest.starts_with(spelling))
            .ok_or(DaxError::Syntax)?;
        self.position += spelling.len();
        Ok(*operator)
    }
}
