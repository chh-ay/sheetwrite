//! DAX's rules for scalar values, which differ from the grid's: BLANK is
//! its own value in arithmetic (`BLANK()+1` is 1, `BLANK()*1` is BLANK),
//! division by zero gives an infinity instead of `#DIV/0!`, text compares
//! without case, and comparing text with a number is an error. See "DAX
//! operators" and "Handling blanks" in Microsoft's DAX reference.

use std::cmp::Ordering;

use super::lexer::Operator;
use crate::eval::{number_from_text, text_from_value};
use crate::types::{FormulaError, Value};

/// A number operand: `None` for BLANK.
fn number(value: &Value) -> Result<Option<f64>, FormulaError> {
    match value {
        Value::Number(number) => Ok(Some(*number)),
        Value::Bool(flag) => Ok(Some(if *flag { 1.0 } else { 0.0 })),
        Value::Blank => Ok(None),
        Value::Text(text) => number_from_text(text).map(Some),
        Value::Error(error) => Err(*error),
    }
}

/// `left op right` for `+ - * / ^`.
pub(crate) fn arithmetic(operator: Operator, left: &Value, right: &Value) -> Value {
    let operands = number(left).and_then(|first| Ok((first, number(right)?)));
    let (first, second) = match operands {
        Ok(pair) => pair,
        Err(error) => return Value::Error(error),
    };
    let result = match (operator, first, second) {
        (_, None, None) => return Value::Blank,
        (Operator::Plus, _, _) => first.unwrap_or(0.0) + second.unwrap_or(0.0),
        (Operator::Minus, _, _) => first.unwrap_or(0.0) - second.unwrap_or(0.0),
        (Operator::Times, Some(multiplicand), Some(multiplier)) => multiplicand * multiplier,
        (Operator::Divide | Operator::Power, None, Some(_)) | (Operator::Times, _, _) => {
            return Value::Blank
        }
        (Operator::Divide, Some(dividend), divisor) => dividend / divisor.unwrap_or(0.0),
        (Operator::Power, Some(base), exponent) => base.powf(exponent.unwrap_or(0.0)),
        (
            Operator::Concatenate
            | Operator::Equal
            | Operator::NotEqual
            | Operator::Less
            | Operator::LessOrEqual
            | Operator::Greater
            | Operator::GreaterOrEqual
            | Operator::And
            | Operator::Or,
            _,
            _,
        ) => return Value::Error(FormulaError::Value),
    };
    Value::Number(result)
}

/// `left & right`: both as text, BLANK as empty text.
pub(crate) fn concatenate(left: &Value, right: &Value) -> Value {
    match (text_from_value(left), text_from_value(right)) {
        (Ok(first), Ok(second)) => Value::text(format!("{first}{second}")),
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
    }
}

/// The order of two values as DAX compares them: BLANK as the other side's
/// zero (0, empty text or FALSE), text without case. Text against a number
/// or a boolean is `#VALUE!`.
pub(crate) fn order(left: &Value, right: &Value) -> Result<Ordering, FormulaError> {
    match (left, right) {
        (Value::Error(error), _) | (_, Value::Error(error)) => Err(*error),
        (Value::Blank, Value::Blank) => Ok(Ordering::Equal),
        (Value::Text(first), Value::Text(second)) => Ok(compare_ignoring_case(first, second)),
        (Value::Text(text), Value::Blank) => Ok(compare_ignoring_case(text, "")),
        (Value::Blank, Value::Text(text)) => Ok(compare_ignoring_case("", text)),
        (Value::Text(_), Value::Number(_) | Value::Bool(_))
        | (Value::Number(_) | Value::Bool(_), Value::Text(_)) => Err(FormulaError::Value),
        (
            Value::Number(_) | Value::Bool(_) | Value::Blank,
            Value::Number(_) | Value::Bool(_) | Value::Blank,
        ) => {
            let first = number(left)?.unwrap_or(0.0);
            let second = number(right)?.unwrap_or(0.0);
            Ok(first.partial_cmp(&second).unwrap_or(Ordering::Equal))
        }
    }
}

/// The Data Model has a text order of its own, which isn't known to be the
/// sheet's: by the codes of the small letters.
fn compare_ignoring_case(left: &str, right: &str) -> Ordering {
    left.to_lowercase().cmp(&right.to_lowercase())
}

pub(crate) fn compare(operator: Operator, left: &Value, right: &Value) -> Value {
    let ordering = match order(left, right) {
        Ok(ordering) => ordering,
        Err(error) => return Value::Error(error),
    };
    Value::Bool(match operator {
        Operator::Equal => ordering == Ordering::Equal,
        Operator::NotEqual => ordering != Ordering::Equal,
        Operator::Less => ordering == Ordering::Less,
        Operator::LessOrEqual => ordering != Ordering::Greater,
        Operator::Greater => ordering == Ordering::Greater,
        Operator::GreaterOrEqual => ordering != Ordering::Less,
        Operator::Plus
        | Operator::Minus
        | Operator::Times
        | Operator::Divide
        | Operator::Power
        | Operator::Concatenate
        | Operator::And
        | Operator::Or => return Value::Error(FormulaError::Value),
    })
}

/// Whether two values are one key, as `IN` matches them: equal as
/// [`order`] compares them, except that BLANK equals only BLANK.
pub(crate) fn same_key(left: &Value, right: &Value) -> bool {
    (*left == Value::Blank) == (*right == Value::Blank)
        && order(left, right).is_ok_and(|ordering| ordering == Ordering::Equal)
}

/// Two-argument `MIN` (`wanted` is `Less`) or `MAX`: the value that
/// compares first, BLANK as zero, so `MIN(BLANK(), 3)` is BLANK.
pub(crate) fn extreme_pair(wanted: Ordering, left: Value, right: Value) -> Value {
    match order(&right, &left) {
        Ok(ordering) if ordering == wanted => right,
        Ok(_) => left,
        Err(error) => Value::Error(error),
    }
}

/// `&&`, or `||` for [`Operator::Or`]. DAX evaluates both sides.
pub(super) fn logic(operator: Operator, first: &Value, second: &Value) -> Value {
    match (truth(first), truth(second)) {
        (Ok(left), Ok(right)) => Value::Bool(if operator == Operator::Or {
            left || right
        } else {
            left && right
        }),
        (Err(error), _) | (_, Err(error)) => Value::Error(error),
    }
}

/// A value as a condition: numbers are true when not zero, BLANK is false.
pub(crate) fn truth(value: &Value) -> Result<bool, FormulaError> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Blank => Ok(false),
        Value::Text(text) => {
            if text.eq_ignore_ascii_case("TRUE") {
                Ok(true)
            } else if text.eq_ignore_ascii_case("FALSE") || text.is_empty() {
                Ok(false)
            } else {
                Err(FormulaError::Value)
            }
        }
        Value::Error(error) => Err(*error),
    }
}
