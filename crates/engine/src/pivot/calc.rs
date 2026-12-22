//! Calculated fields and calculated items: a pivot formula over other
//! fields (`=Revenue - Cost`) or over items of one field (`=East + West`).
//!
//! Excel evaluates a calculated field on sums: in every cell, each field the
//! formula names is the SUM of that field over the cell's source rows, and
//! totals evaluate the formula on their own sums instead of adding the cells
//! above them ("Calculate values in a `PivotTable`",
//! <https://support.microsoft.com/en-us/excel/calculate-values-in-a-pivottable>).
//! A calculated item reads, in each cell, the values of the items it names
//! with the cell's other keys. [`CalcFormula`] parses either kind once,
//! resolving names through the caller, and evaluates it per cell on the
//! operands the caller reads.
//!
//! The formula language is the part of Excel's that a pivot formula allows:
//! numbers, text, `TRUE`/`FALSE`, field or item names (quoted as
//! `'Unit Price'` when they are not plain words), `+ - * / ^ & %`, the
//! comparisons, and the functions below. Cell references, names and arrays
//! have no meaning in a pivot and are refused.

use std::cmp::Ordering;
use std::ops::RangeInclusive;

use crate::convert::{excel_integer, f64_from_usize, u32_from_usize, usize_from_u32};
use crate::eval::number_format::{round_decimal, Rounding};
use crate::float_text::NumberText;
use crate::stack::family_low;
use crate::types::{FormulaError, Value};

/// Nested functions, brackets and signs a formula may have: 64, Excel's limit
/// for a formula in a cell. Operators and `%` don't nest.
const MAX_DEPTH: usize = 64;
/// The decimal places ROUND accepts, as the worksheet function does.
const ROUND_PLACES: RangeInclusive<f64> = -308.0..=308.0;
const PERCENT: f64 = 100.0;

/// Why a formula cannot be a pivot formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalcError {
    /// Not a formula: a stray character, a missing parenthesis or operand.
    Syntax,
    /// A name that is no field (item) or function, Excel's `#NAME?`.
    UnknownName,
    Arity,
    /// Nested past [`MAX_DEPTH`].
    TooDeep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Concat,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Function {
    Abs,
    And,
    Average,
    If,
    IfError,
    Int,
    Max,
    Min,
    Mod,
    Not,
    Or,
    Round,
    RoundDown,
    RoundUp,
    Sqrt,
    Sum,
}

impl Function {
    fn named(name: &str) -> Option<Self> {
        const NAMES: [(&str, Function); 16] = [
            ("ABS", Function::Abs),
            ("AND", Function::And),
            ("AVERAGE", Function::Average),
            ("IF", Function::If),
            ("IFERROR", Function::IfError),
            ("INT", Function::Int),
            ("MAX", Function::Max),
            ("MIN", Function::Min),
            ("MOD", Function::Mod),
            ("NOT", Function::Not),
            ("OR", Function::Or),
            ("ROUND", Function::Round),
            ("ROUNDDOWN", Function::RoundDown),
            ("ROUNDUP", Function::RoundUp),
            ("SQRT", Function::Sqrt),
            ("SUM", Function::Sum),
        ];
        NAMES
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|&(_, function)| function)
    }

    const fn arity(self) -> (usize, usize) {
        match self {
            Self::Abs | Self::Int | Self::Not | Self::Sqrt => (1, 1),
            Self::If => (2, 3),
            Self::IfError | Self::Mod | Self::Round | Self::RoundDown | Self::RoundUp => (2, 2),
            Self::And | Self::Average | Self::Max | Self::Min | Self::Or | Self::Sum => {
                (1, usize::MAX)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Constant(Value),
    /// Operand `n` of [`CalcFormula::operands`].
    Operand(u32),
    Negate(Box<Self>),
    /// A value and how many `%` follow it.
    Percent(Box<Self>, usize),
    /// Operators of one precedence, each with its right operand, applied
    /// left to right.
    Chain(Box<Self>, Vec<(Operator, Self)>),
    Call(Function, Vec<Self>),
}

/// A calculated field of a pivot definition: its name and formula text.
/// The cache parses the formula when it is built, against the source
/// field names of that build.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalculatedField {
    pub(crate) name: String,
    pub(crate) formula: String,
}

/// A parsed pivot formula and the fields or items it reads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CalcFormula {
    root: Node,
    /// What each operand names, as the resolver returned it, each once.
    operands: Vec<usize>,
}

/// What a name in a formula stands for: a field (or item) index, or `None`
/// for a name that is none.
pub(crate) type Resolve<'r> = dyn FnMut(&str) -> Option<usize> + 'r;

impl CalcFormula {
    /// Parses `text`, with or without its leading `=`. `resolve` gives the
    /// field (or item) a name stands for, comparing without case.
    pub(crate) fn parse(text: &str, resolve: &mut Resolve<'_>) -> Result<Self, CalcError> {
        let body = text.trim_start().strip_prefix('=').unwrap_or(text);
        let mut parser = Parser {
            text: body,
            position: 0,
            depth: 0,
            resolve,
            operands: Vec::new(),
        };
        let root = parser.expression(0)?;
        parser.skip_space();
        if parser.position != parser.text.len() {
            return Err(CalcError::Syntax);
        }
        Ok(Self {
            root,
            operands: parser.operands,
        })
    }

    /// The fields or items the formula reads, in operand order.
    pub(crate) fn operands(&self) -> &[usize] {
        &self.operands
    }

    /// The formula's value, with operand `n` read by `operand(n)`: for a
    /// calculated field, the sum of field `operands()[n]` in the cell.
    pub(crate) fn evaluate(&self, operand: &dyn Fn(usize) -> Value) -> Value {
        evaluate(&self.root, operand)
    }
}

struct Parser<'a, 'r> {
    text: &'a str,
    position: usize,
    /// Nesting of the node being parsed, bounded by [`MAX_DEPTH`].
    depth: usize,
    resolve: &'r mut Resolve<'r>,
    operands: Vec<usize>,
}

/// The operators of one precedence level and their tokens.
type OperatorLevel = &'static [(&'static str, Operator)];
/// One step of the parser, run one level deeper by [`Parser::deeper`].
type ParseStep<'a, 'r> = fn(&mut Parser<'a, 'r>) -> Result<Node, CalcError>;

/// Binary operators by precedence, loosest first, as Excel binds them.
const LEVELS: [OperatorLevel; 5] = [
    &[
        ("<=", Operator::LessEqual),
        (">=", Operator::GreaterEqual),
        ("<>", Operator::NotEqual),
        ("=", Operator::Equal),
        ("<", Operator::Less),
        (">", Operator::Greater),
    ],
    &[("&", Operator::Concat)],
    &[("+", Operator::Add), ("-", Operator::Subtract)],
    &[("*", Operator::Multiply), ("/", Operator::Divide)],
    &[("^", Operator::Power)],
];

impl<'a, 'r> Parser<'a, 'r> {
    fn rest(&self) -> &str {
        self.text.get(self.position..).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.position += rest.len() - rest.trim_start().len();
    }

    fn eat(&mut self, token: &str) -> bool {
        self.skip_space();
        let found = self.rest().starts_with(token);
        if found {
            self.position += token.len();
        }
        found
    }

    /// Binary operators of precedence `level` and tighter, left to right.
    fn expression(&mut self, level: usize) -> Result<Node, CalcError> {
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        let first = self.expression(level + 1)?;
        let mut rest = Vec::new();
        while let Some(&(_, operator)) = operators.iter().find(|(token, _)| self.peek(token)) {
            rest.push((operator, self.expression(level + 1)?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Node::Chain(Box::new(first), rest)
        })
    }

    /// Eats `token` unless it starts a longer operator (`<` of `<=`).
    fn peek(&mut self, token: &str) -> bool {
        self.skip_space();
        let rest = self.rest();
        let longer = token.len() == 1
            && (rest.starts_with("<=") || rest.starts_with(">=") || rest.starts_with("<>"));
        !longer && self.eat(token)
    }

    /// Runs `parse` one level deeper, refused past [`MAX_DEPTH`].
    fn deeper(&mut self, parse: ParseStep<'a, 'r>) -> Result<Node, CalcError> {
        if self.depth >= MAX_DEPTH || family_low() {
            return Err(CalcError::TooDeep);
        }
        self.depth += 1;
        let node = parse(self);
        self.depth -= 1;
        node
    }

    /// Signs bind tighter than `^` in Excel: `=-2^2` is 4.
    fn unary(&mut self) -> Result<Node, CalcError> {
        if self.eat("-") {
            return Ok(Node::Negate(Box::new(self.deeper(Self::unary)?)));
        }
        if self.eat("+") {
            return self.deeper(Self::unary);
        }
        let node = self.primary()?;
        let mut signs = 0;
        while self.eat("%") {
            signs += 1;
        }
        Ok(if signs == 0 {
            node
        } else {
            Node::Percent(Box::new(node), signs)
        })
    }

    fn primary(&mut self) -> Result<Node, CalcError> {
        self.skip_space();
        let first = self.rest().chars().next().ok_or(CalcError::Syntax)?;
        match first {
            '(' => {
                self.position += 1;
                let inner = self.deeper(|parser| parser.expression(0))?;
                if self.eat(")") {
                    Ok(inner)
                } else {
                    Err(CalcError::Syntax)
                }
            }
            '"' => self.string(),
            '\'' => {
                let name = self.quoted()?;
                self.operand(&name)
            }
            '0'..='9' | '.' => self.number(),
            _ if is_name_start(first) => self.word(),
            _ => Err(CalcError::Syntax),
        }
    }

    fn number(&mut self) -> Result<Node, CalcError> {
        let rest = self.rest();
        let mut end = rest
            .find(|character: char| !(character.is_ascii_digit() || character == '.'))
            .unwrap_or(rest.len());
        // An exponent: digits, `E`, an optional sign, digits.
        if let Some(exponent) = rest.get(end..).filter(|tail| tail.starts_with(['e', 'E'])) {
            let signed = usize::from(exponent[1..].starts_with(['+', '-']));
            let digits = exponent[1 + signed..]
                .find(|character: char| !character.is_ascii_digit())
                .unwrap_or(exponent.len() - 1 - signed);
            if digits > 0 {
                end += 1 + signed + digits;
            }
        }
        let number: f64 = rest[..end].parse().ok().ok_or(CalcError::Syntax)?;
        self.position += end;
        Ok(Node::Constant(Value::number(number)))
    }

    fn string(&mut self) -> Result<Node, CalcError> {
        let text = self.delimited('"')?;
        Ok(Node::Constant(Value::text(text)))
    }

    fn quoted(&mut self) -> Result<String, CalcError> {
        self.delimited('\'')
    }

    /// Text between two `quote`s, a doubled quote standing for one.
    fn delimited(&mut self, quote: char) -> Result<String, CalcError> {
        let rest = self.rest();
        let mut text = String::new();
        let mut characters = rest.char_indices().skip(1).peekable();
        while let Some((index, character)) = characters.next() {
            if character != quote {
                text.push(character);
                continue;
            }
            if characters.peek().is_some_and(|&(_, next)| next == quote) {
                characters.next();
                text.push(quote);
                continue;
            }
            self.position += index + 1;
            return Ok(text);
        }
        Err(CalcError::Syntax)
    }

    /// A function call, `TRUE`, `FALSE`, or a field name.
    fn word(&mut self) -> Result<Node, CalcError> {
        let rest = self.rest();
        let end = rest
            .find(|character: char| !is_name_part(character))
            .unwrap_or(rest.len());
        let word = rest[..end].to_owned();
        self.position += end;
        if self.eat("(") {
            let function = Function::named(&word).ok_or(CalcError::UnknownName)?;
            return self.call(function);
        }
        if word.eq_ignore_ascii_case("TRUE") {
            return Ok(Node::Constant(Value::Bool(true)));
        }
        if word.eq_ignore_ascii_case("FALSE") {
            return Ok(Node::Constant(Value::Bool(false)));
        }
        self.operand(&word)
    }

    fn call(&mut self, function: Function) -> Result<Node, CalcError> {
        let mut arguments = Vec::new();
        let mut closed = self.eat(")");
        while !closed {
            arguments.push(self.deeper(|parser| parser.expression(0))?);
            closed = self.eat(")");
            if !closed && !self.eat(",") {
                return Err(CalcError::Syntax);
            }
        }
        let (fewest, most) = function.arity();
        if !(fewest..=most).contains(&arguments.len()) {
            return Err(CalcError::Arity);
        }
        Ok(Node::Call(function, arguments))
    }

    fn operand(&mut self, name: &str) -> Result<Node, CalcError> {
        let target = (self.resolve)(name.trim()).ok_or(CalcError::UnknownName)?;
        let index = self
            .operands
            .iter()
            .position(|&known| known == target)
            .unwrap_or_else(|| {
                self.operands.push(target);
                self.operands.len() - 1
            });
        Ok(Node::Operand(u32_from_usize(index)))
    }
}

fn is_name_start(character: char) -> bool {
    character.is_alphabetic() || character == '_' || character == '\\'
}

fn is_name_part(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '.'
}

fn evaluate(node: &Node, operand: &dyn Fn(usize) -> Value) -> Value {
    match node {
        Node::Constant(value) => value.clone(),
        Node::Operand(index) => operand(usize_from_u32(*index)),
        Node::Negate(inner) => map_number(evaluate(inner, operand), |number| -number),
        Node::Percent(inner, signs) => map_number(evaluate(inner, operand), |number| {
            (0..*signs).fold(number, |value, _| value / PERCENT)
        }),
        Node::Chain(first, rest) => chain(evaluate(first, operand), rest, operand),
        Node::Call(function, arguments) => call(*function, arguments, operand),
    }
}

/// `value` with the operators of `rest` applied in order. A constant is read
/// where it is: a copy of each made calculated fields up to 8% slower.
fn chain(mut value: Value, rest: &[(Operator, Node)], operand: &dyn Fn(usize) -> Value) -> Value {
    for (operator, right) in rest {
        value = if let Node::Constant(constant) = right {
            binary(*operator, &value, constant)
        } else {
            binary(*operator, &value, &evaluate(right, operand))
        };
    }
    value
}

/// A value as a number, as arithmetic reads it: blank is 0, `TRUE` 1, and
/// text must be a number.
fn number_of(value: &Value) -> Result<f64, FormulaError> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Blank => Ok(0.0),
        Value::Bool(boolean) => Ok(f64::from(u8::from(*boolean))),
        Value::Text(text) => text.trim().parse().ok().ok_or(FormulaError::Value),
        Value::Error(error) => Err(*error),
    }
}

fn map_number(value: Value, map: impl FnOnce(f64) -> f64) -> Value {
    match number_of(&value) {
        Ok(number) => Value::number(map(number)),
        Err(error) => Value::Error(error),
    }
}

type Arithmetic = fn(f64, f64) -> Value;

fn binary(operator: Operator, left: &Value, right: &Value) -> Value {
    if let Value::Error(error) = left {
        return Value::Error(*error);
    }
    if let Value::Error(error) = right {
        return Value::Error(*error);
    }
    let (left_number, right_number) = (number_of(left), number_of(right));
    let arithmetic = |apply: Arithmetic| match (left_number, right_number) {
        (Ok(left), Ok(right)) => apply(left, right),
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
    };
    match operator {
        Operator::Add => arithmetic(|left, right| Value::number(left + right)),
        Operator::Subtract => arithmetic(|left, right| Value::number(left - right)),
        Operator::Multiply => arithmetic(|left, right| Value::number(left * right)),
        Operator::Divide => arithmetic(|left, right| {
            if right == 0.0 {
                Value::Error(FormulaError::DivZero)
            } else {
                Value::number(left / right)
            }
        }),
        Operator::Power => arithmetic(|left, right| {
            if left == 0.0 && right == 0.0 {
                Value::Error(FormulaError::Num)
            } else {
                Value::number(left.powf(right))
            }
        }),
        Operator::Concat => Value::text(format!("{}{}", text_of(left), text_of(right))),
        Operator::Equal
        | Operator::NotEqual
        | Operator::Less
        | Operator::LessEqual
        | Operator::Greater
        | Operator::GreaterEqual => {
            let order = compare(left, right);
            Value::Bool(match operator {
                Operator::Equal => order.is_eq(),
                Operator::NotEqual => order.is_ne(),
                Operator::Less => order.is_lt(),
                Operator::LessEqual => order.is_le(),
                Operator::Greater => order.is_gt(),
                Operator::GreaterEqual
                | Operator::Add
                | Operator::Subtract
                | Operator::Multiply
                | Operator::Divide
                | Operator::Power
                | Operator::Concat => order.is_ge(),
            })
        }
    }
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Text(text) => text.to_string(),
        Value::Number(number) => NumberText::of(*number).as_str().to_owned(),
        Value::Bool(true) => "TRUE".to_owned(),
        Value::Bool(false) => "FALSE".to_owned(),
        Value::Blank | Value::Error(_) => String::new(),
    }
}

/// Excel's comparison order: numbers, then text without case, then
/// booleans; a blank compares as the other side's empty value.
fn compare(first: &Value, second: &Value) -> Ordering {
    const fn type_rank(value: &Value) -> u8 {
        match value {
            Value::Number(_) | Value::Blank => 0,
            Value::Text(_) => 1,
            Value::Bool(_) | Value::Error(_) => 2,
        }
    }
    match (first, second) {
        (Value::Number(left), Value::Number(right)) => left.total_cmp(right),
        (Value::Number(left), Value::Blank) => left.total_cmp(&0.0),
        (Value::Blank, Value::Number(right)) => 0.0f64.total_cmp(right),
        (Value::Text(left), Value::Text(right)) => left.to_lowercase().cmp(&right.to_lowercase()),
        (Value::Text(text), Value::Blank) => text.as_ref().cmp(""),
        (Value::Blank, Value::Text(text)) => "".cmp(text.as_ref()),
        (Value::Bool(left), Value::Bool(right)) => left.cmp(right),
        (Value::Bool(boolean), Value::Blank) => boolean.cmp(&false),
        (Value::Blank, Value::Bool(boolean)) => false.cmp(boolean),
        _ => type_rank(first).cmp(&type_rank(second)),
    }
}

fn truth(value: &Value) -> Result<bool, FormulaError> {
    match value {
        Value::Bool(boolean) => Ok(*boolean),
        Value::Text(_) => Err(FormulaError::Value),
        Value::Number(_) | Value::Blank | Value::Error(_) => {
            number_of(value).map(|number| number != 0.0)
        }
    }
}

fn call(function: Function, arguments: &[Node], operand: &dyn Fn(usize) -> Value) -> Value {
    let argument = |index: usize| {
        arguments
            .get(index)
            .map_or(Value::Blank, |node| evaluate(node, operand))
    };
    match function {
        Function::If => match truth(&argument(0)) {
            Ok(true) => argument(1),
            Ok(false) if arguments.len() > 2 => argument(2),
            Ok(false) => Value::Bool(false),
            Err(error) => Value::Error(error),
        },
        Function::IfError => match argument(0) {
            Value::Error(_) => argument(1),
            value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => value,
        },
        Function::Not => match truth(&argument(0)) {
            Ok(value) => Value::Bool(!value),
            Err(error) => Value::Error(error),
        },
        Function::And => all_truths(arguments.len(), argument, true),
        Function::Or => all_truths(arguments.len(), argument, false),
        Function::Abs => map_number(argument(0), f64::abs),
        Function::Int => map_number(argument(0), f64::floor),
        Function::Sqrt => match number_of(&argument(0)) {
            Ok(number) if number < 0.0 => Value::Error(FormulaError::Num),
            Ok(number) => Value::number(number.sqrt()),
            Err(error) => Value::Error(error),
        },
        Function::Mod => modulo(&argument(0), &argument(1)),
        Function::Round => round_with(&argument(0), &argument(1), Rounding::Nearest),
        Function::RoundDown => round_with(&argument(0), &argument(1), Rounding::Toward),
        Function::RoundUp => round_with(&argument(0), &argument(1), Rounding::Away),
        Function::Sum => over_numbers(arguments.len(), argument, |numbers| numbers.iter().sum()),
        Function::Average => over_numbers(arguments.len(), argument, |numbers| {
            numbers.iter().sum::<f64>() / f64_from_usize(numbers.len())
        }),
        Function::Max => over_numbers(arguments.len(), argument, |numbers| {
            numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        }),
        Function::Min => over_numbers(arguments.len(), argument, |numbers| {
            numbers.iter().copied().fold(f64::INFINITY, f64::min)
        }),
    }
}

/// AND (`all` true) or OR of the arguments' truth values. `argument` is generic, not
/// `dyn`: a closure called through the function table would be an engine-split root
/// and keep the calculated-field evaluator in the primary module.
fn all_truths(count: usize, argument: impl Fn(usize) -> Value, all: bool) -> Value {
    for index in 0..count {
        match truth(&argument(index)) {
            Ok(value) if value != all => return Value::Bool(value),
            Ok(_) => {}
            Err(error) => return Value::Error(error),
        }
    }
    Value::Bool(all)
}

fn over_numbers(
    count: usize,
    argument: impl Fn(usize) -> Value,
    fold: impl FnOnce(&[f64]) -> f64,
) -> Value {
    let numbers: Result<Vec<f64>, FormulaError> = (0..count)
        .map(|index| number_of(&argument(index)))
        .collect();
    match numbers {
        Ok(found) => Value::number(fold(&found)),
        Err(error) => Value::Error(error),
    }
}

/// Excel's MOD, whose result takes the divisor's sign.
fn modulo(dividend: &Value, divisor: &Value) -> Value {
    match (number_of(dividend), number_of(divisor)) {
        (Ok(_), Ok(0.0)) => Value::Error(FormulaError::DivZero),
        (Ok(top), Ok(bottom)) => Value::number(top - bottom * (top / bottom).floor()),
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
    }
}

/// ROUND, ROUNDDOWN or ROUNDUP of `number` at `places` decimal places, on
/// the decimal value Excel shows, as the worksheet functions round.
fn round_with(number: &Value, places: &Value, rounding: Rounding) -> Value {
    match (number_of(number), number_of(places)) {
        (Ok(_), Ok(digits)) if !ROUND_PLACES.contains(&digits.trunc()) => {
            Value::Error(FormulaError::Num)
        }
        (Ok(rounded), Ok(digits)) => {
            // ROUND_PLACES bounds `digits`, so its whole part fits in i32.
            match excel_integer(digits).map(i32::try_from) {
                Ok(Ok(places)) => Value::number(round_decimal(rounded, places, rounding)),
                Ok(Err(_)) | Err(_) => Value::Error(FormulaError::Num),
            }
        }
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Source fields 0 Revenue, 1 Cost, 2 Unit Price, 3 Units.
    fn field(name: &str) -> Option<usize> {
        ["Revenue", "Cost", "Unit Price", "Units"]
            .iter()
            .position(|known| known.eq_ignore_ascii_case(name))
    }

    fn parse(text: &str) -> Result<CalcFormula, CalcError> {
        CalcFormula::parse(text, &mut field)
    }

    /// The formula over field sums `sums` (by field).
    fn value(text: &str, sums: [f64; 4]) -> Value {
        let formula = parse(text).expect("a pivot formula");
        let operands = formula.operands().to_vec();
        formula.evaluate(&|index| Value::Number(sums[operands[index]]))
    }

    #[test]
    fn a_calculated_field_divides_sums_not_rows() {
        // Excel's calculated fields evaluate on the sums of their fields: a
        // total margin is the total profit over the total revenue, not the
        // sum of the rows' margins.
        let margin = "=(Revenue - Cost) / Revenue";
        assert_eq!(value(margin, [200.0, 150.0, 0.0, 0.0]), Value::Number(0.25));
        assert_eq!(
            value(margin, [0.0, 10.0, 0.0, 0.0]),
            Value::Error(FormulaError::DivZero)
        );
    }

    #[test]
    fn names_resolve_without_case_and_quoted() {
        let formula = parse("='Unit Price' * units + 'unit price'").expect("a pivot formula");
        assert_eq!(formula.operands(), [2, 3]);
        assert_eq!(
            value("='Unit Price' * units", [0.0, 0.0, 2.5, 4.0]),
            Value::Number(10.0)
        );
    }

    #[test]
    fn operators_bind_as_excel_binds_them() {
        let sums = [0.0; 4];
        let cases = [
            ("=-2^2", Value::Number(4.0)),
            ("=2+3*4", Value::Number(14.0)),
            ("=2^3^2", Value::Number(64.0)),
            ("=50%*4", Value::Number(2.0)),
            ("=1+2&\"x\"", Value::text("3x")),
            ("=1+1=2", Value::Bool(true)),
            ("=3<=2", Value::Bool(false)),
            ("=IF(1>2, 1, 2)", Value::Number(2.0)),
            ("=ROUND(2.345, 2)", Value::Number(2.35)),
            ("=ROUNDUP(-2.341, 1)", Value::Number(-2.4)),
            ("=MOD(-3, 2)", Value::Number(1.0)),
            ("=IFERROR(1/0, 7)", Value::Number(7.0)),
            ("=MAX(1, 5, 3) + MIN(4, 2)", Value::Number(7.0)),
            ("=AND(TRUE, 1, NOT(FALSE))", Value::Bool(true)),
            ("=1.5E2 / 3", Value::Number(50.0)),
        ];
        for (text, expected) in cases {
            assert_eq!(value(text, sums), expected, "{text}");
        }
    }

    #[test]
    fn invalid_formulas_are_refused() {
        assert_eq!(parse("=Revenue +"), Err(CalcError::Syntax));
        assert_eq!(parse("=Profit * 2"), Err(CalcError::UnknownName));
        assert_eq!(parse("=VLOOKUP(1)"), Err(CalcError::UnknownName));
        assert_eq!(parse("=ABS(1, 2)"), Err(CalcError::Arity));
        assert_eq!(parse("=(Revenue"), Err(CalcError::Syntax));
        let deep = format!("={}1{}", "(".repeat(200), ")".repeat(200));
        assert_eq!(parse(&deep), Err(CalcError::TooDeep));
    }

    /// Only brackets, functions and signs nest; the rest may be as long as a
    /// formula.
    #[test]
    fn a_long_chain_of_operators_is_not_nesting() {
        crate::tests::support::on_a_small_stack(|| {
            for (text, expected) in [
                (format!("=1{}", "+1".repeat(4_000)), 4_001.0),
                (format!("=2{}", "-1*2/2".repeat(1_300)), -1_298.0),
                (format!("=1{}", "%".repeat(8_000)), 0.0),
                (
                    format!("={}1{}", "ABS(1+2*".repeat(60), ")".repeat(60)),
                    2.0_f64.powi(61),
                ),
            ] {
                assert_eq!(value(&text, [0.0; 4]), Value::Number(expected));
            }
        });
    }
}
