//! Shared scalar semantics for scalar and element-wise operators.

use std::cmp::Ordering;

use crate::calc::{Ast, CmpOp, Op};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, Value, FORMULA_RECURSION_LIMIT};

use super::matrix::{add_text_bytes, EvalMatrix};
use super::value::{compare_operands, number_from_value, text_from_value};
use super::EvalPass;

#[derive(Clone, Copy)]
pub(super) enum UnaryOp {
    Neg,
    Percent,
}

#[inline]
pub(super) fn unary(op: UnaryOp, value: &Value) -> Value {
    match number_from_value(value) {
        Ok(number) => Value::number(match op {
            UnaryOp::Neg => -number,
            UnaryOp::Percent => number / 100.0,
        }),
        Err(error) => Value::Error(error),
    }
}

#[inline]
pub(super) fn binary<Right: std::borrow::Borrow<Value>>(
    op: Op,
    left_value: &Value,
    right_operand: impl FnOnce() -> Right,
) -> Value {
    if op == Op::Concat {
        let left = match text_from_value(left_value) {
            Ok(text) => text,
            Err(error) => return Value::Error(error),
        };
        let right_value = right_operand();
        return match text_from_value(right_value.borrow()) {
            Ok(right_text) => {
                let mut output = String::with_capacity(left.len() + right_text.len());
                output.push_str(&left);
                output.push_str(&right_text);
                super::text::truncated_text(output)
            }
            Err(error) => Value::Error(error),
        };
    }
    let left = match number_from_value(left_value) {
        Ok(number) => number,
        Err(error) => return Value::Error(error),
    };
    let right = match number_from_value(right_operand().borrow()) {
        Ok(number) => number,
        Err(error) => return Value::Error(error),
    };
    match op {
        Op::Add => Value::number(left + right),
        Op::Sub => Value::number(left - right),
        Op::Mul => Value::number(left * right),
        Op::Div if right == 0.0 => Value::Error(FormulaError::DivZero),
        Op::Div => Value::number(left / right),
        Op::Pow if left == 0.0 && right < 0.0 => Value::Error(FormulaError::DivZero),
        Op::Pow => Value::number(left.powf(right)),
        Op::Concat => unreachable!("concatenation returned before numeric coercion"),
    }
}

#[inline]
pub(crate) fn comparison(op: CmpOp, left: &Value, right: &Value) -> Value {
    let ordering = match compare_operands(left, right) {
        Ok(ordering) => ordering,
        Err(error) => return Value::Error(error),
    };
    Value::Bool(match op {
        CmpOp::Eq => ordering == Ordering::Equal,
        CmpOp::Ne => ordering != Ordering::Equal,
        CmpOp::Lt => ordering == Ordering::Less,
        CmpOp::Gt => ordering == Ordering::Greater,
        CmpOp::Le => matches!(ordering, Ordering::Less | Ordering::Equal),
        CmpOp::Ge => matches!(ordering, Ordering::Greater | Ordering::Equal),
    })
}

/// An element-wise argument: one value, or an array that broadcasts to the
/// shape of the whole call (operators and the lifted branch functions).
pub(super) enum Operand {
    /// One value, the same in every element.
    Scalar(Value),
    /// An array, read through [`Operand::at`].
    Array(EvalMatrix),
}

impl Operand {
    /// The bytes the operand holds, charged against the array byte budget.
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Scalar(Value::Text(text)) => text.len(),
            Self::Scalar(_) => 0,
            Self::Array(matrix) => {
                matrix.values.capacity() * size_of::<Value>()
                    + matrix
                        .values
                        .iter()
                        .map(|value| match value {
                            Value::Text(text) => text.len(),
                            Value::Number(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => 0,
                        })
                        .sum::<usize>()
            }
        }
    }

    /// The values in row-major order.
    pub(super) fn values(&self) -> &[Value] {
        match self {
            Self::Scalar(value) => std::slice::from_ref(value),
            Self::Array(matrix) => &matrix.values,
        }
    }

    /// Rows and columns; a value is one cell.
    pub(super) const fn shape(&self) -> (usize, usize) {
        match self {
            Self::Scalar(_) => (1, 1),
            Self::Array(matrix) => (matrix.rows, matrix.columns),
        }
    }

    /// The element at `row`, `column` of the broadcast shape: a single row or
    /// column repeats along its axis, and `None` lies outside the operand.
    pub(super) fn at(&self, row: usize, column: usize) -> Option<&Value> {
        match self {
            Self::Scalar(value) => Some(value),
            Self::Array(matrix) => matrix.get(
                if matrix.rows == 1 { 0 } else { row },
                if matrix.columns == 1 { 0 } else { column },
            ),
        }
    }
}

impl CellStore {
    pub(super) fn operator_operand(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Operand, FormulaError> {
        match self.eval_dynamic_array(ast, sheet, pass, depth + 1) {
            Some(matrix) => matrix.map(Operand::Array),
            None => Ok(Operand::Scalar(self.eval_ast(ast, sheet, pass, depth + 1))),
        }
    }

    pub(super) fn eval_operator_array(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }
        if let Ast::Pos(inner, _) = ast {
            // Excel's unary plus returns its operand unchanged: text stays text.
            return match self.operator_operand(inner, sheet, pass, depth + 1)? {
                Operand::Array(matrix) => Ok(matrix),
                Operand::Scalar(value) => Ok(EvalMatrix::new(1, 1, vec![value])),
            };
        }
        if let Some((op, inner)) = unary_parts(ast) {
            let mut matrix = match self.operator_operand(inner, sheet, pass, depth + 1)? {
                Operand::Array(matrix) => matrix,
                Operand::Scalar(value) => {
                    return Ok(EvalMatrix::new(1, 1, vec![unary(op, &value)]));
                }
            };
            for value in &mut matrix.values {
                *value = unary(op, value);
            }
            return Ok(matrix);
        }
        let Some((operator, left_ast, right_ast)) = binary_parts(ast) else {
            return Err(FormulaError::Value);
        };
        let left = self.operator_operand(left_ast, sheet, pass, depth + 1)?;
        let right = self.operator_operand(right_ast, sheet, pass, depth + 1)?;
        let (left_rows, left_cols) = left.shape();
        let (right_rows, right_cols) = right.shape();
        let rows = left_rows.max(right_rows);
        let columns = left_cols.max(right_cols);
        let operand_bytes = left
            .bytes()
            .checked_add(right.bytes())
            .ok_or(FormulaError::Num)?;
        let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;
        let mut bytes = operand_bytes + cells * size_of::<Value>();
        let mut values = Vec::with_capacity(cells);
        for row in 0..rows {
            for column in 0..columns {
                let value = match (left.at(row, column), right.at(row, column)) {
                    (Some(left_cell), Some(right_cell)) => match operator {
                        BinaryOperator::Arithmetic(op) => binary(op, left_cell, || right_cell),
                        BinaryOperator::Comparison(op) => comparison(op, left_cell, right_cell),
                    },
                    _ => Value::Error(FormulaError::Na),
                };
                add_text_bytes(&mut bytes, &value)?;
                values.push(value);
            }
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }
}

#[derive(Clone, Copy)]
enum BinaryOperator {
    Arithmetic(Op),
    Comparison(CmpOp),
}

fn unary_parts(ast: &Ast) -> Option<(UnaryOp, &Ast)> {
    match ast {
        Ast::Neg(inner, _) => Some((UnaryOp::Neg, inner.as_ref())),
        Ast::Percent(inner, _) => Some((UnaryOp::Percent, inner.as_ref())),
        Ast::Pos(..)
        | Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Bin(..)
        | Ast::Cmp(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. } => None,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => None,
    }
}

/// A binary operator node's operator and its left and right operands.
type BinaryParts<'a> = (BinaryOperator, &'a Ast, &'a Ast);

fn binary_parts(ast: &Ast) -> Option<BinaryParts<'_>> {
    match ast {
        Ast::Bin(op, left, right, _) => Some((
            BinaryOperator::Arithmetic(*op),
            left.as_ref(),
            right.as_ref(),
        )),
        Ast::Cmp(op, left, right, _) => Some((
            BinaryOperator::Comparison(*op),
            left.as_ref(),
            right.as_ref(),
        )),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
        | Ast::Name(_)
        | Ast::DefinedName(..)
        | Ast::UnresolvedStructured(_)
        | Ast::Structured(_)
        | Ast::Cell(..)
        | Ast::SheetCell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::SheetRange(..)
        | Ast::AbsRange(..)
        | Ast::SheetSpan(_)
        | Ast::InvalidRef
        | Ast::Func(..)
        | Ast::UnknownFunc(..)
        | Ast::Neg(..)
        | Ast::Pos(..)
        | Ast::Percent(..)
        | Ast::LetSlot { .. }
        | Ast::LetName { .. }
        | Ast::Array { .. } => None,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::Lambda(_) | Ast::RegexPattern(_) => None,
    }
}
