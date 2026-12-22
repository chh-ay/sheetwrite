//! XPath 1.0 expressions, as FILTERXML reads them: the lexical rules of the
//! XPath 1.0 recommendation (§3.7) and a recursive-descent parser of its
//! grammar into [`Expr`]. Variables are refused, since FILTERXML binds none.

/// An axis of a location step.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    Itself,
}

impl Axis {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "ancestor" => Self::Ancestor,
            "ancestor-or-self" => Self::AncestorOrSelf,
            "attribute" => Self::Attribute,
            "child" => Self::Child,
            "descendant" => Self::Descendant,
            "descendant-or-self" => Self::DescendantOrSelf,
            "following" => Self::Following,
            "following-sibling" => Self::FollowingSibling,
            "namespace" => Self::Namespace,
            "parent" => Self::Parent,
            "preceding" => Self::Preceding,
            "preceding-sibling" => Self::PrecedingSibling,
            "self" => Self::Itself,
            _ => return None,
        })
    }
}

/// What a step keeps of the nodes on its axis.
pub(super) enum NodeTest {
    /// A qualified name, compared as written.
    Name(Box<str>),
    /// `*`.
    AnyName,
    /// `prefix:*`.
    Prefixed(Box<str>),
    Node,
    Text,
    Comment,
    /// `processing-instruction()`, with the target it names, if any.
    Instruction(Option<Box<str>>),
}

pub(super) struct Step {
    pub(super) axis: Axis,
    pub(super) test: NodeTest,
    pub(super) predicates: Vec<Expr>,
}

/// Where a path starts.
pub(super) enum Start {
    Root,
    Context,
    /// A filter expression: a primary expression and its predicates.
    Filter(Box<Expr>, Vec<Expr>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Compare {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
}

/// A function of the XPath 1.0 core library.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Function {
    Last,
    Position,
    Count,
    Id,
    LocalName,
    NamespaceUri,
    Name,
    String,
    Concat,
    StartsWith,
    Contains,
    SubstringBefore,
    SubstringAfter,
    Substring,
    StringLength,
    NormalizeSpace,
    Translate,
    Boolean,
    Not,
    True,
    False,
    Lang,
    Number,
    Sum,
    Floor,
    Ceiling,
    Round,
}

/// A function and the fewest and most arguments it takes.
type Signature = (Function, usize, usize);

impl Function {
    fn named(name: &str) -> Option<Signature> {
        const MANY: usize = usize::MAX;
        Some(match name {
            "last" => (Self::Last, 0, 0),
            "position" => (Self::Position, 0, 0),
            "count" => (Self::Count, 1, 1),
            "id" => (Self::Id, 1, 1),
            "local-name" => (Self::LocalName, 0, 1),
            "namespace-uri" => (Self::NamespaceUri, 0, 1),
            "name" => (Self::Name, 0, 1),
            "string" => (Self::String, 0, 1),
            "concat" => (Self::Concat, 2, MANY),
            "starts-with" => (Self::StartsWith, 2, 2),
            "contains" => (Self::Contains, 2, 2),
            "substring-before" => (Self::SubstringBefore, 2, 2),
            "substring-after" => (Self::SubstringAfter, 2, 2),
            "substring" => (Self::Substring, 2, 3),
            "string-length" => (Self::StringLength, 0, 1),
            "normalize-space" => (Self::NormalizeSpace, 0, 1),
            "translate" => (Self::Translate, 3, 3),
            "boolean" => (Self::Boolean, 1, 1),
            "not" => (Self::Not, 1, 1),
            "true" => (Self::True, 0, 0),
            "false" => (Self::False, 0, 0),
            "lang" => (Self::Lang, 1, 1),
            "number" => (Self::Number, 0, 1),
            "sum" => (Self::Sum, 1, 1),
            "floor" => (Self::Floor, 1, 1),
            "ceiling" => (Self::Ceiling, 1, 1),
            "round" => (Self::Round, 1, 1),
            _ => return None,
        })
    }
}

/// A chain of one operator level (`1+2-3`) is one flat node: as a nested tree
/// it would be as deep as the chain is long, and walking it would overflow
/// the engine's stack.
pub(super) enum Expr {
    Or(Vec<Self>),
    And(Vec<Self>),
    Compare(Box<Self>, Vec<(Compare, Self)>),
    Arithmetic(Box<Self>, Vec<(Arithmetic, Self)>),
    Negate(Box<Self>),
    Union(Vec<Self>),
    Literal(Box<str>),
    Number(f64),
    Call(Function, Vec<Self>),
    Path(Start, Vec<Step>),
}

/// An expression FILTERXML cannot read; it shows `#VALUE!`.
pub(super) struct Invalid;

type Parsed<T> = Result<T, Invalid>;

/// Nesting deeper than this is refused, so parsing and evaluation recurse a
/// bounded number of levels.
const MAX_NESTING: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Token<'a> {
    Slash,
    DoubleSlash,
    LeftBracket,
    RightBracket,
    LeftParen,
    RightParen,
    At,
    Comma,
    Pipe,
    Dot,
    DotDot,
    DoubleColon,
    Plus,
    Minus,
    Multiply,
    Compare(Compare),
    Operator(&'a str),
    Literal(&'a str),
    Number(f64),
    NameTest(&'a str),
    FunctionName(&'a str),
    AxisName(&'a str),
}

impl Token<'_> {
    /// Whether a `*` or a name after this token is an operator (§3.7).
    const fn precedes_operator(self) -> bool {
        !matches!(
            self,
            Self::At
                | Self::DoubleColon
                | Self::LeftParen
                | Self::LeftBracket
                | Self::Comma
                | Self::Slash
                | Self::DoubleSlash
                | Self::Pipe
                | Self::Plus
                | Self::Minus
                | Self::Multiply
                | Self::Compare(_)
                | Self::Operator(_)
        )
    }
}

/// An XML name character other than the `:` that separates a prefix.
const fn is_ncname_start(character: char) -> bool {
    character != ':' && super::xml::is_name_start(character)
}

const fn is_ncname_char(character: char) -> bool {
    character != ':' && super::xml::is_name_char(character)
}

/// The NCName at the start of `text`, and its length in bytes.
fn ncname(text: &str) -> usize {
    let mut characters = text.char_indices();
    match characters.next() {
        Some((_, first)) if is_ncname_start(first) => characters
            .find(|&(_, character)| !is_ncname_char(character))
            .map_or(text.len(), |(index, _)| index),
        Some(_) | None => 0,
    }
}

fn lex(source: &str) -> Parsed<Vec<Token<'_>>> {
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut rest = source.trim_start_matches(super::xml::is_xml_space);
    while let Some(first) = rest.chars().next() {
        let operator_position = tokens.last().is_some_and(|last| last.precedes_operator());
        let (token, length) = match first {
            '/' if rest.starts_with("//") => (Token::DoubleSlash, 2),
            '/' => (Token::Slash, 1),
            '[' => (Token::LeftBracket, 1),
            ']' => (Token::RightBracket, 1),
            '(' => (Token::LeftParen, 1),
            ')' => (Token::RightParen, 1),
            '@' => (Token::At, 1),
            ',' => (Token::Comma, 1),
            '|' => (Token::Pipe, 1),
            '+' => (Token::Plus, 1),
            '-' => (Token::Minus, 1),
            '=' => (Token::Compare(Compare::Equal), 1),
            '!' if rest.starts_with("!=") => (Token::Compare(Compare::NotEqual), 2),
            '<' if rest.starts_with("<=") => (Token::Compare(Compare::LessEqual), 2),
            '<' => (Token::Compare(Compare::Less), 1),
            '>' if rest.starts_with(">=") => (Token::Compare(Compare::GreaterEqual), 2),
            '>' => (Token::Compare(Compare::Greater), 1),
            ':' if rest.starts_with("::") => (Token::DoubleColon, 2),
            '*' if operator_position => (Token::Multiply, 1),
            '*' => (Token::NameTest("*"), 1),
            '"' | '\'' => {
                let end = rest
                    .get(1..)
                    .and_then(|tail| tail.find(first))
                    .ok_or(Invalid)?;
                (Token::Literal(rest.get(1..=end).ok_or(Invalid)?), end + 2)
            }
            '.' if rest.starts_with("..") => (Token::DotDot, 2),
            '.' | '0'..='9' => number_token(rest)?,
            _ => name_token(rest, operator_position)?,
        };
        tokens.push(token);
        rest = rest
            .get(length..)
            .ok_or(Invalid)?
            .trim_start_matches(super::xml::is_xml_space);
    }
    Ok(tokens)
}

/// A number, or `.` alone.
fn number_token(text: &str) -> Parsed<(Token<'_>, usize)> {
    let digits = |from: usize| {
        text.get(from..).map_or(0, |tail| {
            tail.len()
                - tail
                    .trim_start_matches(|character: char| character.is_ascii_digit())
                    .len()
        })
    };
    let whole = digits(0);
    let mut length = whole;
    if text.get(length..).is_some_and(|tail| tail.starts_with('.')) {
        length += 1 + digits(length + 1);
    }
    if length == 1 && whole == 0 {
        return Ok((Token::Dot, 1));
    }
    let number = text
        .get(..length)
        .ok_or(Invalid)?
        .parse()
        .ok()
        .ok_or(Invalid)?;
    Ok((Token::Number(number), length))
}

/// A name: an operator name in an operator position, else a function name,
/// node type, axis name or name test, told apart by what follows it.
fn name_token(text: &str, operator_position: bool) -> Parsed<(Token<'_>, usize)> {
    let mut length = ncname(text);
    if length == 0 {
        return Err(Invalid);
    }
    if operator_position {
        let name = text.get(..length).ok_or(Invalid)?;
        return match name {
            "and" | "or" | "div" | "mod" => Ok((Token::Operator(name), length)),
            _ => Err(Invalid),
        };
    }
    let tail = text.get(length..).unwrap_or_default();
    if tail.starts_with(':') && !tail.starts_with("::") {
        let local = tail.get(1..).unwrap_or_default();
        length += 1 + if local.starts_with('*') {
            1
        } else {
            ncname(local)
        };
        if length == ncname(text) + 1 {
            return Err(Invalid);
        }
    }
    let name = text.get(..length).ok_or(Invalid)?;
    let after = text
        .get(length..)
        .unwrap_or_default()
        .trim_start_matches(super::xml::is_xml_space);
    if after.starts_with("::") {
        return Ok((Token::AxisName(name), length));
    }
    if after.starts_with('(') {
        return Ok((Token::FunctionName(name), length));
    }
    Ok((Token::NameTest(name), length))
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    next: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<Token<'a>> {
        self.tokens.get(self.next).copied()
    }

    fn advance(&mut self) -> Option<Token<'a>> {
        let token = self.peek();
        self.next += 1;
        token
    }

    fn eat(&mut self, token: Token<'_>) -> bool {
        let found = self.peek() == Some(token);
        if found {
            self.next += 1;
        }
        found
    }

    fn expect(&mut self, token: Token<'_>) -> Parsed<()> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(Invalid)
        }
    }

    fn expr(&mut self) -> Parsed<Expr> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(Invalid);
        }
        let expression = self.or_expr();
        self.depth -= 1;
        expression
    }

    /// Operands joined by `operator`, as `join` makes them one expression; a
    /// single operand stands for itself.
    ///
    /// The parameters are generic, not `fn` pointers: a pointer's target is in
    /// the function table, which would put the parser in the primary module.
    fn joined(
        &mut self,
        operator: Token<'_>,
        operand: impl Fn(&mut Self) -> Parsed<Expr>,
        join: impl FnOnce(Vec<Expr>) -> Expr,
    ) -> Parsed<Expr> {
        let first = operand(self)?;
        if self.peek() != Some(operator) {
            return Ok(first);
        }
        let mut operands = vec![first];
        while self.eat(operator) {
            operands.push(operand(self)?);
        }
        Ok(join(operands))
    }

    fn or_expr(&mut self) -> Parsed<Expr> {
        self.joined(Token::Operator("or"), Self::and_expr, Expr::Or)
    }

    fn and_expr(&mut self) -> Parsed<Expr> {
        self.joined(
            Token::Operator("and"),
            |parser| parser.compare_expr(true),
            Expr::And,
        )
    }

    /// An equality expression, or with `equality` false a relational one.
    fn compare_expr(&mut self, equality: bool) -> Parsed<Expr> {
        let operand = |parser: &mut Self| {
            if equality {
                parser.compare_expr(false)
            } else {
                parser.additive_expr()
            }
        };
        let first = operand(self)?;
        let mut rest = Vec::new();
        while let Some(Token::Compare(compare)) = self.peek() {
            let is_equality = matches!(compare, Compare::Equal | Compare::NotEqual);
            if is_equality != equality {
                break;
            }
            self.next += 1;
            rest.push((compare, operand(self)?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Expr::Compare(Box::new(first), rest)
        })
    }

    /// Operands joined by the operators `operation` knows, which apply from
    /// left to right.
    fn calculated(
        &mut self,
        operand: impl Fn(&mut Self) -> Parsed<Expr>,
        operation: impl Fn(Option<Token<'_>>) -> Option<Arithmetic>,
    ) -> Parsed<Expr> {
        let first = operand(self)?;
        let mut rest = Vec::new();
        while let Some(found) = operation(self.peek()) {
            self.next += 1;
            rest.push((found, operand(self)?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Expr::Arithmetic(Box::new(first), rest)
        })
    }

    fn additive_expr(&mut self) -> Parsed<Expr> {
        self.calculated(Self::multiplicative_expr, |token| match token {
            Some(Token::Plus) => Some(Arithmetic::Add),
            Some(Token::Minus) => Some(Arithmetic::Subtract),
            _ => None,
        })
    }

    fn multiplicative_expr(&mut self) -> Parsed<Expr> {
        self.calculated(Self::unary_expr, |token| match token {
            Some(Token::Multiply) => Some(Arithmetic::Multiply),
            Some(Token::Operator("div")) => Some(Arithmetic::Divide),
            Some(Token::Operator("mod")) => Some(Arithmetic::Modulo),
            _ => None,
        })
    }

    fn unary_expr(&mut self) -> Parsed<Expr> {
        if self.eat(Token::Minus) {
            self.depth += 1;
            if self.depth > MAX_NESTING {
                return Err(Invalid);
            }
            let operand = self.unary_expr();
            self.depth -= 1;
            return Ok(Expr::Negate(Box::new(operand?)));
        }
        self.joined(Token::Pipe, Self::path_expr, Expr::Union)
    }

    fn path_expr(&mut self) -> Parsed<Expr> {
        let start = match self.peek() {
            Some(Token::Slash) => {
                self.next += 1;
                let mut steps = Vec::new();
                if self.starts_step() {
                    self.relative_path(&mut steps)?;
                }
                return Ok(Expr::Path(Start::Root, steps));
            }
            Some(Token::DoubleSlash) => {
                self.next += 1;
                let mut steps = vec![descendant_or_self()];
                self.relative_path(&mut steps)?;
                return Ok(Expr::Path(Start::Root, steps));
            }
            Some(
                Token::LeftParen | Token::Literal(_) | Token::Number(_) | Token::FunctionName(_),
            ) if !self.is_node_type() => {
                let primary = self.primary_expr()?;
                let predicates = self.predicates()?;
                Start::Filter(Box::new(primary), predicates)
            }
            _ => Start::Context,
        };
        let mut steps = Vec::new();
        let Start::Filter(primary, predicates) = start else {
            self.relative_path(&mut steps)?;
            return Ok(Expr::Path(Start::Context, steps));
        };
        let descendants = self.eat(Token::DoubleSlash);
        if !descendants && !self.eat(Token::Slash) {
            if predicates.is_empty() {
                return Ok(*primary);
            }
            return Ok(Expr::Path(Start::Filter(primary, predicates), steps));
        }
        if descendants {
            steps.push(descendant_or_self());
        }
        self.relative_path(&mut steps)?;
        Ok(Expr::Path(Start::Filter(primary, predicates), steps))
    }

    fn is_node_type(&self) -> bool {
        matches!(
            self.peek(),
            Some(Token::FunctionName(
                "node" | "text" | "comment" | "processing-instruction"
            ))
        )
    }

    fn starts_step(&self) -> bool {
        matches!(
            self.peek(),
            Some(Token::NameTest(_) | Token::AxisName(_) | Token::At | Token::Dot | Token::DotDot)
        ) || self.is_node_type()
    }

    fn relative_path(&mut self, steps: &mut Vec<Step>) -> Parsed<()> {
        steps.push(self.step()?);
        loop {
            let descendants = self.eat(Token::DoubleSlash);
            if !descendants && !self.eat(Token::Slash) {
                return Ok(());
            }
            if descendants {
                steps.push(descendant_or_self());
            }
            steps.push(self.step()?);
        }
    }

    fn step(&mut self) -> Parsed<Step> {
        if self.eat(Token::Dot) {
            return Ok(Step {
                axis: Axis::Itself,
                test: NodeTest::Node,
                predicates: Vec::new(),
            });
        }
        if self.eat(Token::DotDot) {
            return Ok(Step {
                axis: Axis::Parent,
                test: NodeTest::Node,
                predicates: Vec::new(),
            });
        }
        let axis = match self.peek() {
            Some(Token::At) => {
                self.next += 1;
                Axis::Attribute
            }
            Some(Token::AxisName(name)) => {
                self.next += 1;
                self.expect(Token::DoubleColon)?;
                Axis::named(name).ok_or(Invalid)?
            }
            _ => Axis::Child,
        };
        let test = self.node_test()?;
        Ok(Step {
            axis,
            test,
            predicates: self.predicates()?,
        })
    }

    fn node_test(&mut self) -> Parsed<NodeTest> {
        match self.advance() {
            Some(Token::NameTest("*")) => Ok(NodeTest::AnyName),
            Some(Token::NameTest(name)) => Ok(match name.strip_suffix(":*") {
                Some(prefix) => NodeTest::Prefixed(prefix.into()),
                None => NodeTest::Name(name.into()),
            }),
            Some(Token::FunctionName(kind)) => {
                self.expect(Token::LeftParen)?;
                let test = match kind {
                    "node" => NodeTest::Node,
                    "text" => NodeTest::Text,
                    "comment" => NodeTest::Comment,
                    "processing-instruction" => match self.peek() {
                        Some(Token::Literal(target)) => {
                            self.next += 1;
                            NodeTest::Instruction(Some(target.into()))
                        }
                        _ => NodeTest::Instruction(None),
                    },
                    _ => return Err(Invalid),
                };
                self.expect(Token::RightParen)?;
                Ok(test)
            }
            _ => Err(Invalid),
        }
    }

    fn predicates(&mut self) -> Parsed<Vec<Expr>> {
        let mut predicates = Vec::new();
        while self.eat(Token::LeftBracket) {
            predicates.push(self.expr()?);
            self.expect(Token::RightBracket)?;
        }
        Ok(predicates)
    }

    fn primary_expr(&mut self) -> Parsed<Expr> {
        match self.advance() {
            Some(Token::LeftParen) => {
                let inner = self.expr()?;
                self.expect(Token::RightParen)?;
                Ok(inner)
            }
            Some(Token::Literal(text)) => Ok(Expr::Literal(text.into())),
            Some(Token::Number(number)) => Ok(Expr::Number(number)),
            Some(Token::FunctionName(name)) => {
                let (function, fewest, most) = Function::named(name).ok_or(Invalid)?;
                self.expect(Token::LeftParen)?;
                let arguments = self.arguments()?;
                if !(fewest..=most).contains(&arguments.len()) {
                    return Err(Invalid);
                }
                Ok(Expr::Call(function, arguments))
            }
            _ => Err(Invalid),
        }
    }

    /// A call's arguments, after its `(` and through its `)`.
    fn arguments(&mut self) -> Parsed<Vec<Expr>> {
        let mut arguments = Vec::new();
        if self.eat(Token::RightParen) {
            return Ok(arguments);
        }
        loop {
            arguments.push(self.expr()?);
            if self.eat(Token::RightParen) {
                return Ok(arguments);
            }
            self.expect(Token::Comma)?;
        }
    }
}

/// The step `//` stands for: `/descendant-or-self::node()/`.
const fn descendant_or_self() -> Step {
    Step {
        axis: Axis::DescendantOrSelf,
        test: NodeTest::Node,
        predicates: Vec::new(),
    }
}

/// Parses a whole XPath expression.
pub(super) fn parse(source: &str) -> Parsed<Expr> {
    let mut parser = Parser {
        tokens: lex(source)?,
        next: 0,
        depth: 0,
    };
    let expression = parser.expr()?;
    if parser.next == parser.tokens.len() {
        Ok(expression)
    } else {
        Err(Invalid)
    }
}
