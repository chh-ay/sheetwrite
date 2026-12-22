//! A bounded lexer and parser for the M expression subset that saved queries use,
//! following the M language specification:
//! <https://learn.microsoft.com/powerquery-m/m-spec-lexical-structure>
//! <https://learn.microsoft.com/powerquery-m/m-spec-consolidated-grammar>
//!
//! The parser builds a syntax tree and nothing else. Forms outside the subset
//! (functions, `if`, `try`, `meta`, and others) are syntax the importer reports
//! as unsupported; they are never evaluated.

use std::ops::Range;

use super::expr::{Expr, Junction, Kind};
use crate::convert::f64_from_u64;
use crate::plan::{CompareOp, MAX_PREDICATE_DEPTH};

/// A tree deeper than this is rejected, so hostile text cannot exhaust the stack: every
/// recursion over the tree, dropping it included, goes at most this deep. Each level of an
/// exported condition takes two (its parentheses, and `not` or the parentheses of a junction),
/// and the rest is room for the `let`, the call and `each` around it.
const MAX_DEPTH: usize = 2 * MAX_PREDICATE_DEPTH + 16;
/// Bounds the work for one section document.
const MAX_TOKENS: usize = 1 << 20;
const HEX_RADIX: u32 = 16;
const SHORT_ESCAPE_DIGITS: usize = 4;
const LONG_ESCAPE_DIGITS: usize = 8;

/// Reserved words, which are names only when quoted as `#"..."` or inside field brackets.
const KEYWORDS: [&str; 32] = [
    "and",
    "as",
    "each",
    "else",
    "error",
    "false",
    "if",
    "in",
    "is",
    "let",
    "meta",
    "not",
    "null",
    "or",
    "otherwise",
    "section",
    "shared",
    "then",
    "true",
    "try",
    "type",
    "#binary",
    "#date",
    "#datetime",
    "#datetimezone",
    "#duration",
    "#infinity",
    "#nan",
    "#sections",
    "#shared",
    "#table",
    "#time",
];

/// Operators and punctuators; one that starts with another comes before it.
const SYMBOLS: [&str; 26] = [
    "...", "<>", "<=", ">=", "=>", "..", "??", "=", "<", ">", "(", ")", "{", "}", "[", "]", ",",
    ";", "&", "+", "-", "*", "/", "?", "@", "!",
];

#[derive(Debug)]
enum Token {
    /// A name, regular or quoted. A quoted name is never a keyword, whatever it says.
    Identifier(String),
    Keyword(&'static str),
    Text(String),
    Number(f64),
    Symbol(&'static str),
}

/// A token and its byte range in the section text.
type Spanned = (Token, Range<usize>);

/// One section member with the byte range of its text.
#[derive(Debug)]
pub(crate) struct Member {
    pub name: String,
    /// Whether the member carries literal attributes, such as the description Excel keeps.
    pub has_attributes: bool,
    pub body: Result<Expr, &'static str>,
    pub span: Range<usize>,
}

struct Lexer<'a> {
    text: &'a str,
    offset: usize,
}

/// Letters by the specification. Every character outside ASCII that is not blank counts as one:
/// M has no operator there, and names need the combining marks that `is_alphabetic` leaves out.
const fn is_identifier_start(character: char) -> bool {
    character == '_'
        || character.is_ascii_alphabetic()
        || !character.is_ascii() && !character.is_whitespace()
}

const fn is_identifier_part(character: char) -> bool {
    is_identifier_start(character) || character.is_ascii_digit()
}

/// The characters that end a line, and with it a `//` comment.
const fn is_line_end(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.text.get(self.offset..)?.chars().next()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.text.get(self.offset..)?.chars().nth(ahead)
    }

    fn advance(&mut self) -> Option<char> {
        let character = self.peek()?;
        self.offset += character.len_utf8();
        Some(character)
    }

    fn skip_trivia(&mut self) -> Result<(), &'static str> {
        loop {
            match (self.peek(), self.peek_at(1)) {
                (Some(character), _) if character.is_whitespace() => {
                    self.advance();
                }
                (Some('/'), Some('/')) => self.skip_line_comment(),
                (Some('/'), Some('*')) => {
                    self.offset += 2;
                    let end = self
                        .text
                        .get(self.offset..)
                        .and_then(|rest| rest.find("*/"))
                        .ok_or("syntax")?;
                    self.offset += end + 2;
                }
                _ => return Ok(()),
            }
        }
    }

    /// Moves to the end of a `//` comment's line, leaving the line end.
    fn skip_line_comment(&mut self) {
        while self.peek().is_some_and(|character| !is_line_end(character)) {
            self.advance();
        }
    }

    /// Moves past the rest of an identifier: its parts and the dots between
    /// parts, as in `Table.SelectRows`.
    fn identifier_rest(&mut self) {
        loop {
            match (self.peek(), self.peek_at(1)) {
                (Some(part), _) if is_identifier_part(part) => {
                    self.advance();
                }
                (Some('.'), Some(next)) if is_identifier_start(next) => {
                    self.advance();
                }
                _ => break,
            }
        }
    }

    /// Text after the opening quote, up to the closing quote, with escapes decoded.
    fn text_literal(&mut self) -> Result<String, &'static str> {
        let mut value = String::new();

        loop {
            match self.advance().ok_or("syntax")? {
                '"' if self.peek() == Some('"') => {
                    self.advance();
                    value.push('"');
                }
                '"' => return Ok(value),
                '#' if self.peek() == Some('(') => {
                    self.advance();
                    self.escape(&mut value)?;
                }
                other => value.push(other),
            }
        }
    }

    fn escape(&mut self, value: &mut String) -> Result<(), &'static str> {
        let rest = self.text.get(self.offset..).ok_or("syntax")?;
        let end = rest.find(')').ok_or("syntax")?;
        let body = rest.get(..end).ok_or("syntax")?;

        for part in body.split(',') {
            match part {
                "cr" => value.push('\r'),
                "lf" => value.push('\n'),
                "tab" => value.push('\t'),
                "#" => value.push('#'),
                hex if hex.len() == SHORT_ESCAPE_DIGITS || hex.len() == LONG_ESCAPE_DIGITS => {
                    let code = u32::from_str_radix(hex, HEX_RADIX).ok().ok_or("syntax")?;
                    value.push(char::from_u32(code).ok_or("syntax")?);
                }
                _ => return Err("syntax"),
            }
        }

        self.offset += end + 1;
        Ok(())
    }

    fn number(&mut self) -> Result<f64, &'static str> {
        let start = self.offset;
        if self.peek() == Some('0')
            && matches!(self.peek_at(1), Some('x' | 'X'))
            && self
                .peek_at(2)
                .is_some_and(|character| character.is_ascii_hexdigit())
        {
            self.offset += 2;
            let digits = self.offset;
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_hexdigit())
            {
                self.advance();
            }

            let hex = self.text.get(digits..self.offset).ok_or("syntax")?;
            return u64::from_str_radix(hex, HEX_RADIX)
                .map(f64_from_u64)
                .ok()
                .ok_or("syntax");
        }

        while self
            .peek()
            .is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
        }

        if self.peek() == Some('.')
            && self
                .peek_at(1)
                .is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_digit())
            {
                self.advance();
            }
        }

        // Without digits, an `e` starts a name, as in the field `[2East]`.
        let exponent_digit = if matches!(self.peek_at(1), Some('+' | '-')) {
            self.peek_at(2)
        } else {
            self.peek_at(1)
        };
        if matches!(self.peek(), Some('e' | 'E'))
            && exponent_digit.is_some_and(|character| character.is_ascii_digit())
        {
            self.advance();
            if matches!(self.peek(), Some('+' | '-')) {
                self.advance();
            }
            while self
                .peek()
                .is_some_and(|character| character.is_ascii_digit())
            {
                self.advance();
            }
        }

        let token = self.text.get(start..self.offset).ok_or("syntax")?;
        token
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or("syntax")
    }

    fn next(&mut self) -> Result<Option<Spanned>, &'static str> {
        self.skip_trivia()?;
        let start = self.offset;
        let Some(character) = self.peek() else {
            return Ok(None);
        };

        let token = if character == '"' {
            self.advance();
            Token::Text(self.text_literal()?)
        } else if character == '#' && self.peek_at(1) == Some('"') {
            self.offset += 2;
            Token::Identifier(self.text_literal()?)
        } else if character == '#' || is_identifier_start(character) {
            self.advance();
            self.identifier_rest();

            let word = self.text.get(start..self.offset).ok_or("syntax")?;
            match KEYWORDS.iter().find(|keyword| **keyword == word) {
                Some(keyword) => Token::Keyword(keyword),
                None if character == '#' => return Err("syntax"),
                None => Token::Identifier(word.to_owned()),
            }
        } else if character.is_ascii_digit()
            || (character == '.' && self.peek_at(1).is_some_and(|next| next.is_ascii_digit()))
        {
            Token::Number(self.number()?)
        } else {
            let rest = self.text.get(self.offset..).ok_or("syntax")?;
            let symbol = SYMBOLS
                .iter()
                .find(|symbol| rest.starts_with(**symbol))
                .copied()
                .ok_or("syntax")?;
            self.offset += symbol.len();
            Token::Symbol(symbol)
        };

        Ok(Some((token, start..self.offset)))
    }
}

fn tokenize(text: &str) -> Result<Vec<Spanned>, &'static str> {
    let mut lexer = Lexer { text, offset: 0 };
    let mut tokens = Vec::new();

    while let Some(token) = lexer.next()? {
        if tokens.len() >= MAX_TOKENS {
            return Err("limit");
        }

        tokens.push(token);
    }

    Ok(tokens)
}

/// How tightly an operator binds; a higher level binds tighter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Or,
    And,
    Equality,
    Relation,
    Sum,
    Product,
    Unary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operator {
    Junction(Junction),
    Compare(CompareOp),
    Arithmetic,
}

impl Operator {
    const fn of(token: &Token) -> Option<Self> {
        let (Token::Symbol(word) | Token::Keyword(word)) = token else {
            return None;
        };
        Some(match word.as_bytes() {
            b"or" => Self::Junction(Junction::Or),
            b"and" => Self::Junction(Junction::And),
            b"=" => Self::Compare(CompareOp::Eq),
            b"<>" => Self::Compare(CompareOp::Neq),
            b"<" => Self::Compare(CompareOp::Lt),
            b"<=" => Self::Compare(CompareOp::Lte),
            b">" => Self::Compare(CompareOp::Gt),
            b">=" => Self::Compare(CompareOp::Gte),
            b"+" | b"-" | b"&" | b"*" | b"/" => Self::Arithmetic,
            _ => return None,
        })
    }
}

struct Parser<'a> {
    text: &'a str,
    tokens: &'a [Spanned],
    position: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.position).map(|entry| &entry.0)
    }

    fn peek_at(&self, ahead: usize) -> Option<&'a Token> {
        self.tokens.get(self.position + ahead).map(|entry| &entry.0)
    }

    fn is_symbol(&self, symbol: &str) -> bool {
        matches!(self.peek(), Some(Token::Symbol(found)) if *found == symbol)
    }

    fn is_keyword(&self, keyword: &str) -> bool {
        matches!(self.peek(), Some(Token::Keyword(found)) if *found == keyword)
    }

    /// Moves past the tokens of a member that does not parse, to its
    /// terminating `;` at bracket depth zero.
    fn skip_to_member_end(&mut self) {
        let mut nesting = 0usize;
        while let Some(token) = self.peek() {
            match token {
                Token::Symbol("(" | "[" | "{") => nesting += 1,
                Token::Symbol(")" | "]" | "}") => nesting = nesting.saturating_sub(1),
                Token::Symbol(";") if nesting == 0 => break,
                Token::Symbol(_)
                | Token::Identifier(_)
                | Token::Keyword(_)
                | Token::Text(_)
                | Token::Number(_) => {}
            }
            self.position += 1;
        }
    }

    fn expect(&mut self, symbol: &str) -> Result<(), &'static str> {
        if self.is_symbol(symbol) {
            self.position += 1;
            Ok(())
        } else {
            Err("syntax")
        }
    }

    fn keyword(&mut self, keyword: &str) -> Result<(), &'static str> {
        if self.is_keyword(keyword) {
            self.position += 1;
            Ok(())
        } else {
            Err("syntax")
        }
    }

    const fn enter(&mut self) -> Result<(), &'static str> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err("limit")
        } else {
            Ok(())
        }
    }

    fn identifier(&mut self) -> Result<String, &'static str> {
        match self.peek() {
            Some(Token::Identifier(found)) => {
                let name = found.clone();
                self.position += 1;
                Ok(name)
            }
            _ => Err("syntax"),
        }
    }

    /// A generalized identifier: the source text up to `]`, `=` or `,`, with
    /// blanks between parts kept, as in `[First Name]`.
    fn generalized(&mut self) -> Result<String, &'static str> {
        if let (Some(Token::Identifier(found)), Some(Token::Symbol("]" | "=" | ","))) =
            (self.peek(), self.peek_at(1))
        {
            self.position += 1;
            return Ok(found.clone());
        }

        let start = self.tokens.get(self.position).ok_or("syntax")?.1.start;
        let mut end = start;
        while let Some((token, span)) = self.tokens.get(self.position) {
            if matches!(token, Token::Symbol("]" | "=" | ",")) {
                break;
            }

            let is_part = matches!(
                token,
                Token::Identifier(_) | Token::Keyword(_) | Token::Number(_)
            );
            let part = self.text.get(span.clone()).ok_or("syntax")?;
            // Only blanks may stand between parts; a comment there is not part of the name.
            let gap = self.text.get(end..span.start).ok_or("syntax")?;
            if !is_part || part.starts_with("#\"") || !gap.bytes().all(|byte| byte == b' ') {
                return Err("syntax");
            }

            end = span.end;
            self.position += 1;
        }

        let name = self.text.get(start..end).ok_or("syntax")?;
        if name.is_empty() {
            return Err("syntax");
        }

        Ok(name.to_owned())
    }

    fn expression(&mut self) -> Result<Expr, &'static str> {
        self.enter()?;
        let result = if self.is_keyword("let") {
            self.let_expression()
        } else if self.is_keyword("each") {
            self.position += 1;
            self.expression()
                .map(|body| Expr::new(Kind::Each(Box::new(body))))
        } else if self.is_keyword("error") {
            self.position += 1;
            self.expression()
                .map(|body| Expr::new(Kind::Error(Box::new(body))))
        } else {
            self.binary(Level::Or)
        };
        self.depth -= 1;
        result
    }

    fn let_expression(&mut self) -> Result<Expr, &'static str> {
        self.keyword("let")?;
        let mut bindings = Vec::new();

        loop {
            let name = self.identifier()?;
            self.expect("=")?;
            bindings.push((name, self.expression()?));

            if self.is_symbol(",") {
                self.position += 1;
                continue;
            }

            break;
        }

        self.keyword("in")?;
        let body = self.expression()?;
        Ok(Expr::new(Kind::Let(bindings, Box::new(body))))
    }

    /// The operator at this position and its level, by the M specification's precedence table.
    fn operator(&self) -> Option<(Level, Operator)> {
        let token = self.peek()?;
        let operator = Operator::of(token)?;
        let level = match operator {
            Operator::Junction(Junction::Or) => Level::Or,
            Operator::Junction(Junction::And) => Level::And,
            Operator::Compare(CompareOp::Eq | CompareOp::Neq) => Level::Equality,
            Operator::Compare(CompareOp::Lt | CompareOp::Lte | CompareOp::Gt | CompareOp::Gte) => {
                Level::Relation
            }
            Operator::Arithmetic if matches!(token, Token::Symbol("*" | "/")) => Level::Product,
            Operator::Arithmetic => Level::Sum,
        };
        Some((level, operator))
    }

    /// Operands joined by operators of `lowest` or a tighter level. The recursion for a right
    /// operand always asks for a tighter level, so it goes no deeper than there are levels.
    fn binary(&mut self, lowest: Level) -> Result<Expr, &'static str> {
        let depth = self.depth;
        let mut left = self.unary()?;

        while let Some((level, operator)) = self.operator().filter(|found| found.0 >= lowest) {
            let tighter = match level {
                Level::Or => Level::And,
                Level::And => Level::Equality,
                Level::Equality => Level::Relation,
                Level::Relation => Level::Sum,
                Level::Sum => Level::Product,
                Level::Product | Level::Unary => Level::Unary,
            };

            if let Operator::Junction(junction) = operator {
                left = self.junction(left, junction, tighter)?;
                continue;
            }

            // Each further link nests the chain so far one level deeper.
            self.enter()?;
            self.position += 1;
            let right = Box::new(self.binary(tighter)?);
            left = Expr::new(match operator {
                Operator::Compare(op) => Kind::Compare(op, Box::new(left), right),
                Operator::Junction(_) | Operator::Arithmetic => {
                    Kind::Arithmetic(Box::new(left), right)
                }
            });
        }

        self.depth = depth;
        Ok(left)
    }

    /// The rest of a chain of `junction` after its first operand, which is no deeper than one.
    fn junction(
        &mut self,
        first: Expr,
        junction: Junction,
        operand_level: Level,
    ) -> Result<Expr, &'static str> {
        let mut operands = vec![first];
        while self
            .operator()
            .is_some_and(|found| found.1 == Operator::Junction(junction))
        {
            self.position += 1;
            operands.push(self.binary(operand_level)?);
        }

        Ok(Expr::new(Kind::Junction(junction, operands)))
    }

    fn unary(&mut self) -> Result<Expr, &'static str> {
        let wrap = if self.is_keyword("not") {
            Kind::Not
        } else if self.is_symbol("-") {
            Kind::Negate
        } else {
            return self.postfix();
        };

        self.position += 1;
        self.enter()?;
        let operand = self.unary()?;
        self.depth -= 1;
        Ok(Expr::new(wrap(Box::new(operand))))
    }

    fn postfix(&mut self) -> Result<Expr, &'static str> {
        let depth = self.depth;
        let mut expression = self.primary()?;

        while let Some(Token::Symbol(symbol @ ("(" | "{" | "["))) = self.peek() {
            // Each access nests the chain so far one level deeper.
            self.enter()?;
            self.position += 1;
            let target = Box::new(expression);
            expression = Expr::new(match *symbol {
                "(" => Kind::Call(target, self.sequence(")")?),
                "{" => {
                    let selector = self.expression()?;
                    self.expect("}")?;
                    Kind::Item(target, Box::new(selector))
                }
                _ => {
                    let name = self.generalized()?;
                    self.expect("]")?;
                    Kind::Field(Some(target), name)
                }
            });
        }

        self.depth = depth;
        Ok(expression)
    }

    fn sequence(&mut self, close: &str) -> Result<Vec<Expr>, &'static str> {
        let mut items = Vec::new();
        if self.is_symbol(close) {
            self.position += 1;
            return Ok(items);
        }

        loop {
            items.push(self.expression()?);
            if self.is_symbol(",") {
                self.position += 1;
                continue;
            }

            self.expect(close)?;
            return Ok(items);
        }
    }

    /// `[` starts a record when a field name is followed by `=`, else a field access.
    fn bracket(&mut self) -> Result<Expr, &'static str> {
        let start = self.position;
        if self.is_symbol("]") {
            self.position += 1;
            return Ok(Expr::new(Kind::Record(Vec::new())));
        }

        let field = self.generalized()?;
        if self.is_symbol("]") {
            self.position += 1;
            return Ok(Expr::new(Kind::Field(None, field)));
        }

        self.position = start;
        let mut fields = Vec::new();
        loop {
            let name = self.generalized()?;
            self.expect("=")?;
            fields.push((name, self.expression()?));

            if self.is_symbol(",") {
                self.position += 1;
                continue;
            }

            self.expect("]")?;
            return Ok(Expr::new(Kind::Record(fields)));
        }
    }

    fn primary(&mut self) -> Result<Expr, &'static str> {
        let token = self.peek().ok_or("syntax")?;
        self.position += 1;

        Ok(Expr::new(match token {
            Token::Number(value) => Kind::Number(*value),
            Token::Text(value) => Kind::Text(value.clone()),
            Token::Identifier(name) => Kind::Identifier(name.clone()),
            Token::Keyword("null") => Kind::Null,
            Token::Keyword("true") => Kind::Logical(true),
            Token::Keyword("false") => Kind::Logical(false),
            Token::Keyword("type") => self.type_value()?,
            Token::Symbol("(") => {
                let inner = self.expression()?;
                self.expect(")")?;
                return Ok(inner);
            }
            Token::Symbol("{") => Kind::List(self.sequence("}")?),
            Token::Symbol("[") => return self.bracket(),
            // Other keywords and symbols start no form of the subset.
            Token::Keyword(_) | Token::Symbol(_) => return Err("syntax"),
        }))
    }

    /// The type after `type`. `nullable` is a name that only this place reads as a prefix.
    fn type_value(&mut self) -> Result<Kind, &'static str> {
        let name = self.identifier()?;
        if name == "nullable" {
            return self.identifier().map(Kind::Type);
        }

        Ok(Kind::Type(name))
    }

    /// Literal attributes, `[Description = "..."]`, which may stand before a member or section.
    fn attributes(&mut self) -> Result<bool, &'static str> {
        if !self.is_symbol("[") {
            return Ok(false);
        }

        self.position += 1;
        self.bracket()?;
        Ok(true)
    }
}

/// Parses `section Section1;` and its members. A member whose expression is
/// outside the subset keeps its text span and a reason; a malformed section
/// header, member name or terminator, or text that does not tokenize, fails
/// the whole document.
pub(crate) fn parse_section(text: &str) -> Result<Vec<Member>, &'static str> {
    let tokens = tokenize(text)?;
    let mut parser = Parser {
        text,
        tokens: &tokens,
        position: 0,
        depth: 0,
    };

    // The attributes of the section itself say nothing about its queries.
    parser.attributes()?;
    parser.keyword("section")?;
    if parser.identifier()? != "Section1" {
        return Err("section");
    }
    parser.expect(";")?;

    let mut members = Vec::new();
    while parser.peek().is_some() {
        let start = tokens.get(parser.position).ok_or("syntax")?.1.start;
        let has_attributes = parser.attributes()?;
        if parser.is_keyword("shared") {
            parser.position += 1;
        }

        let name = parser.identifier()?;
        parser.expect("=")?;

        // A member that does not parse is skipped to its terminating `;` at depth zero.
        let body_start = parser.position;
        let body = parser.expression().and_then(|body| {
            if parser.is_symbol(";") {
                Ok(body)
            } else {
                Err("syntax")
            }
        });
        if body.is_err() {
            parser.position = body_start;
            parser.depth = 0;
            parser.skip_to_member_end();
        }

        let end = tokens.get(parser.position).ok_or("syntax")?.1.end;
        parser.expect(";")?;
        members.push(Member {
            name,
            has_attributes,
            body,
            span: start..end,
        });
    }

    Ok(members)
}
