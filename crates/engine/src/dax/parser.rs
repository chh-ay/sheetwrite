//! Parses DAX tokens into a syntax tree, with the operator precedence of the
//! DAX syntax reference, from tightest: `^`, the sign, `*` and `/`, `+` and
//! `-`, `&`, the comparisons and `IN`, `NOT`, `&&`, then `||`.
//!
//! The tree is the parser's output only: names stay text until
//! [`super::bind`] resolves them against the model, so it may own strings.

use super::lexer::{tokens, Operator, Token};
use super::{too_deep, DaxError};
use crate::convert::u32_from_usize;

/// Index of a node in [`Syntax::nodes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NodeId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnaryOperator {
    Negate,
    Plus,
    Not,
}

/// An operator that takes two operands: an arithmetic, text or comparison
/// operator, or `IN` with a table on its right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BinaryOperator {
    Operator(Operator),
    In,
}

/// One `VAR name = value` of a [`Node::Variables`] block.
#[derive(Debug)]
pub(crate) struct Definition {
    pub(crate) name: Box<str>,
    pub(crate) value: NodeId,
}

#[derive(Debug)]
pub(crate) enum Node {
    Number(f64),
    Text(Box<str>),
    /// A bare word that is not a call: a table, a variable, `TRUE` or `FALSE`.
    Name(Box<str>),
    /// A `'quoted'` table name.
    QuotedTable(Box<str>),
    /// `Table[Column]` or `'Table'[Column]`.
    Column {
        table: Box<str>,
        column: Box<str>,
    },
    /// `[Name]`: a measure, or a column of the table in row context.
    Bracketed(Box<str>),
    Unary {
        operator: UnaryOperator,
        operand: NodeId,
    },
    Binary {
        operator: BinaryOperator,
        left: NodeId,
        right: NodeId,
    },
    Call {
        name: Box<str>,
        arguments: Vec<NodeId>,
    },
    /// `VAR … RETURN body`.
    Variables {
        definitions: Vec<Definition>,
        body: NodeId,
    },
    /// `{ … }`: each row lists one value per column.
    Constructor {
        rows: Vec<Vec<NodeId>>,
    },
}

/// A parsed DAX formula.
#[derive(Debug)]
pub(crate) struct Syntax {
    pub(crate) nodes: Vec<Node>,
    pub(crate) root: NodeId,
}

impl Syntax {
    /// The node `id` names. Ids come from this tree, so the lookup holds.
    pub(crate) fn node(&self, id: NodeId) -> &Node {
        &self.nodes[crate::convert::usize_from_u32(id.0)]
    }
}

/// Nesting deeper than this is refused, so parsing stays within the stack. A
/// chain of binary operators other than `^` doesn't nest: the parser reads it
/// in a loop, and so must everything that walks its left operands.
const MAX_DEPTH: u32 = 256;

/// One step of the parser, run one level deeper by [`Parser::deeper`].
type ParseStep = fn(&mut Parser) -> Result<NodeId, DaxError>;

/// Parses a DAX formula, with or without its leading `=`.
pub(crate) fn parse(text: &str) -> Result<Syntax, DaxError> {
    parse_inside(text, 0)
}

/// [`parse`] for a measure read while `outer` nested expressions of others
/// are being bound: all of them are on the stack together.
pub(super) fn parse_inside(text: &str, outer: u32) -> Result<Syntax, DaxError> {
    let mut parser = Parser {
        tokens: tokens(text)?,
        position: 0,
        nodes: Vec::new(),
        outer,
        depth: 0,
    };
    let root = parser.expression()?;
    if parser.position != parser.tokens.len() {
        return Err(DaxError::Syntax);
    }
    Ok(Syntax {
        nodes: parser.nodes,
        root,
    })
}

struct Parser {
    tokens: Vec<Token>,
    position: usize,
    nodes: Vec<Node>,
    outer: u32,
    depth: u32,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.position).cloned();
        self.position += 1;
        token
    }

    fn push(&mut self, node: Node) -> NodeId {
        self.nodes.push(node);
        NodeId(u32_from_usize(self.nodes.len() - 1))
    }

    fn expect(&mut self, wanted: &Token) -> Result<(), DaxError> {
        if self.peek() == Some(wanted) {
            self.position += 1;
            Ok(())
        } else {
            Err(DaxError::Syntax)
        }
    }

    /// Whether the next token is the keyword `word`, in any case.
    fn at_keyword(&self, word: &str) -> bool {
        matches!(self.peek(), Some(Token::Word(found)) if found.eq_ignore_ascii_case(word))
    }

    fn at_operator(&self, wanted: &[Operator]) -> Option<Operator> {
        match self.peek() {
            Some(Token::Operator(found)) if wanted.contains(found) => Some(*found),
            Some(_) | None => None,
        }
    }

    fn deeper(&mut self, parse: ParseStep) -> Result<NodeId, DaxError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH || too_deep(self.outer + self.depth) {
            return Err(DaxError::Nesting);
        }
        let parsed = parse(self);
        self.depth -= 1;
        parsed
    }

    fn expression(&mut self) -> Result<NodeId, DaxError> {
        self.deeper(|parser| parser.binary_level(0))
    }

    /// The operators of each binary precedence level, loosest first; `NOT`
    /// sits between `&&` and the comparisons.
    const LEVELS: [&'static [Operator]; 6] = [
        &[Operator::Or],
        &[Operator::And],
        &[
            Operator::Equal,
            Operator::NotEqual,
            Operator::Less,
            Operator::LessOrEqual,
            Operator::Greater,
            Operator::GreaterOrEqual,
        ],
        &[Operator::Concatenate],
        &[Operator::Plus, Operator::Minus],
        &[Operator::Times, Operator::Divide],
    ];
    const COMPARISON_LEVEL: usize = 2;

    fn binary_level(&mut self, level: usize) -> Result<NodeId, DaxError> {
        let Some(&operators) = Self::LEVELS.get(level) else {
            return self.signed();
        };
        let mut left = if level == Self::COMPARISON_LEVEL {
            self.not_operand()?
        } else {
            self.binary_level(level + 1)?
        };
        loop {
            let operator = if let Some(found) = self.at_operator(operators) {
                BinaryOperator::Operator(found)
            } else if level == Self::COMPARISON_LEVEL && self.at_keyword("IN") {
                BinaryOperator::In
            } else {
                return Ok(left);
            };
            self.position += 1;
            let right = self.binary_level(level + 1)?;
            left = self.push(Node::Binary {
                operator,
                left,
                right,
            });
        }
    }

    /// `NOT operand`, which binds looser than the comparisons, or a
    /// comparison operand.
    fn not_operand(&mut self) -> Result<NodeId, DaxError> {
        let is_not_operator =
            self.at_keyword("NOT") && self.tokens.get(self.position + 1) != Some(&Token::OpenParen);
        if !is_not_operator {
            return self.binary_level(Self::COMPARISON_LEVEL + 1);
        }
        self.position += 1;
        let operand = self.deeper(|parser| parser.binary_level(Self::COMPARISON_LEVEL))?;
        Ok(self.push(Node::Unary {
            operator: UnaryOperator::Not,
            operand,
        }))
    }

    /// A sign, which binds looser than `^`.
    fn signed(&mut self) -> Result<NodeId, DaxError> {
        let operator = if self.at_operator(&[Operator::Minus]).is_some() {
            UnaryOperator::Negate
        } else if self.at_operator(&[Operator::Plus]).is_some() {
            UnaryOperator::Plus
        } else {
            return self.power();
        };
        self.position += 1;
        let operand = self.deeper(Self::signed)?;
        Ok(self.push(Node::Unary { operator, operand }))
    }

    /// `base ^ exponent`; the exponent holds every `^` after it.
    fn power(&mut self) -> Result<NodeId, DaxError> {
        let left = self.primary()?;
        if self.at_operator(&[Operator::Power]).is_none() {
            return Ok(left);
        }
        self.position += 1;
        let right = self.deeper(Self::signed)?;
        Ok(self.push(Node::Binary {
            operator: BinaryOperator::Operator(Operator::Power),
            left,
            right,
        }))
    }

    fn primary(&mut self) -> Result<NodeId, DaxError> {
        let node = match self.next().ok_or(DaxError::Syntax)? {
            Token::Number(number) => Node::Number(number),
            Token::Text(text) => Node::Text(text),
            Token::Bracketed(name) => Node::Bracketed(name),
            Token::OpenParen => {
                let inner = self.expression()?;
                self.expect(&Token::CloseParen)?;
                return Ok(inner);
            }
            Token::OpenBrace => self.constructor()?,
            Token::QuotedTable(table) => self.table_or_column(table),
            Token::Word(word) => return self.word(word),
            Token::Operator(_) | Token::CloseParen | Token::CloseBrace | Token::Comma => {
                return Err(DaxError::Syntax)
            }
        };
        Ok(self.push(node))
    }

    fn table_or_column(&mut self, table: Box<str>) -> Node {
        if let Some(Token::Bracketed(name)) = self.peek() {
            let column = name.clone();
            self.position += 1;
            Node::Column { table, column }
        } else {
            Node::QuotedTable(table)
        }
    }

    fn word(&mut self, word: Box<str>) -> Result<NodeId, DaxError> {
        if word.eq_ignore_ascii_case("VAR") {
            return self.variables();
        }
        let node = match self.peek() {
            Some(Token::OpenParen) => {
                self.position += 1;
                Node::Call {
                    name: word,
                    arguments: self.arguments()?,
                }
            }
            Some(Token::Bracketed(_)) => self.table_or_column(word),
            Some(_) | None => Node::Name(word),
        };
        Ok(self.push(node))
    }

    /// Call arguments after the `(`, through the `)`.
    fn arguments(&mut self) -> Result<Vec<NodeId>, DaxError> {
        let mut arguments = Vec::new();
        if self.peek() == Some(&Token::CloseParen) {
            self.position += 1;
            return Ok(arguments);
        }
        loop {
            arguments.push(self.expression()?);
            match self.next() {
                Some(Token::Comma) => {}
                Some(Token::CloseParen) => return Ok(arguments),
                Some(_) | None => return Err(DaxError::Syntax),
            }
        }
    }

    /// `VAR name = value …` through `RETURN body`, after the first `VAR`.
    fn variables(&mut self) -> Result<NodeId, DaxError> {
        let mut definitions = Vec::new();
        loop {
            let Some(Token::Word(name)) = self.next() else {
                return Err(DaxError::Syntax);
            };
            if self.at_operator(&[Operator::Equal]).is_none() {
                return Err(DaxError::Syntax);
            }
            self.position += 1;
            let value = self.expression()?;
            definitions.push(Definition { name, value });
            if self.at_keyword("RETURN") {
                self.position += 1;
                break;
            }
            if !self.at_keyword("VAR") {
                return Err(DaxError::Syntax);
            }
            self.position += 1;
        }
        let body = self.expression()?;
        Ok(self.push(Node::Variables { definitions, body }))
    }

    /// A table constructor after the `{`, through the `}`: one-column rows
    /// `{1, 2}` or rows of several columns `{(1, "a"), (2, "b")}`.
    fn constructor(&mut self) -> Result<Node, DaxError> {
        let mut rows = Vec::new();
        loop {
            let row = if self.peek() == Some(&Token::OpenParen) && self.is_row_tuple() {
                self.position += 1;
                self.arguments()?
            } else {
                vec![self.expression()?]
            };
            if rows
                .first()
                .is_some_and(|first: &Vec<NodeId>| first.len() != row.len())
            {
                return Err(DaxError::Syntax);
            }
            rows.push(row);
            match self.next() {
                Some(Token::Comma) => {}
                Some(Token::CloseBrace) => return Ok(Node::Constructor { rows }),
                Some(_) | None => return Err(DaxError::Syntax),
            }
        }
    }

    /// Whether the `(` at the cursor opens a row of several values, not a
    /// parenthesized expression: a comma at its own nesting level.
    fn is_row_tuple(&self) -> bool {
        let mut depth = 0_usize;
        for token in self.tokens.iter().skip(self.position) {
            match token {
                Token::OpenParen | Token::OpenBrace => depth += 1,
                Token::CloseParen | Token::CloseBrace if depth <= 1 => return false,
                Token::CloseParen | Token::CloseBrace => depth -= 1,
                Token::Comma if depth == 1 => return true,
                Token::Comma
                | Token::Number(_)
                | Token::Text(_)
                | Token::Word(_)
                | Token::QuotedTable(_)
                | Token::Bracketed(_)
                | Token::Operator(_) => {}
            }
        }
        false
    }
}
