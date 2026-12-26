//! The arithmetic of a paste that calculates with the cells it meets.

use sheetwrite_document::{CellInput, CopyOperation, Operands};

use crate::calc::Op;
use crate::eval::{number_from_text, operator_result};
use crate::types::Value;

/// As a formula with only this operator gives it, with Excel's rule for a sum of which
/// almost nothing is left.
const fn operator(operation: CopyOperation) -> Op {
    match operation {
        CopyOperation::Add => Op::LastAdd,
        CopyOperation::Subtract => Op::LastSub,
        CopyOperation::Multiply => Op::Mul,
        CopyOperation::Divide => Op::Div,
    }
}

/// `None` when the right side is no number.
pub(super) fn calculated(
    operation: CopyOperation,
    operands: &Operands<'_>,
) -> Option<CellInput<'static>> {
    let right = match &operands.right {
        CellInput::Blank => 0.0,
        CellInput::Number(number) => *number,
        CellInput::Text(text) => number_from_text(text).ok()?,
        CellInput::Bool(_) | CellInput::Error(_) | CellInput::Formula(_) => return None,
    };
    let Some(left) = operands.left else {
        return Some(CellInput::Number(right));
    };

    let result = operator_result(operator(operation), &Value::Number(left), || {
        Value::Number(right)
    });
    match result {
        Value::Number(number) => Some(CellInput::Number(number)),
        Value::Error(error) => Some(CellInput::Error(error)),
        Value::Text(_) | Value::Bool(_) | Value::Blank => {
            unreachable!("arithmetic gives a number or an error")
        }
    }
}
