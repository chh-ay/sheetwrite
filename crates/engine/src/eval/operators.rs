//! Shared scalar semantics for scalar and element-wise operators.

use std::cmp::Ordering;

use crate::calc::{Ast, BinaryOperator, ChainStep, CmpOp, Op, OperatorChain};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::math::excel_power;
use super::matrix::{add_text_bytes, EvalMatrix};
use super::past_end::rest_of_result;
use super::value::{compare_operands, number_from_value, text_from_value};
use super::EvalPass;

#[derive(Clone, Copy)]
pub(super) enum UnaryOp {
    Neg,
    Percent,
}

impl UnaryOp {
    #[inline]
    fn of_number(self, number: f64) -> Value {
        Value::number(match self {
            Self::Neg => -number,
            Self::Percent => number / 100.0,
        })
    }
}

#[inline]
pub(super) fn unary(op: UnaryOp, value: &Value) -> Value {
    match number_from_value(value) {
        Ok(number) => op.of_number(number),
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
        Op::Pow => excel_power(left, right).map_or_else(Value::Error, Value::number),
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
    /// `op` applied to every element.
    fn with_unary(mut self, op: UnaryOp) -> FormulaResult<Self> {
        let past_end = rest_of_result(std::slice::from_mut(&mut self), &|rest, row, column| {
            rest[0].at(row, column).map(|value| unary(op, value))
        })?;

        Ok(match self {
            Self::Scalar(value) => Self::Scalar(unary(op, &value)),
            Self::Array(mut matrix) => {
                for value in &mut matrix.values {
                    // Most arrays hold numbers, and `unary` has too many callers
                    // for the compiler to inline it here.
                    *value = match value {
                        Value::Number(number) if number.is_finite() => op.of_number(*number),
                        Value::Number(_)
                        | Value::Text(_)
                        | Value::Bool(_)
                        | Value::Blank
                        | Value::Error(_) => unary(op, value),
                    };
                }
                matrix.past_end = past_end;
                Self::Array(matrix)
            }
        })
    }

    pub(super) fn into_matrix(self) -> EvalMatrix {
        match self {
            Self::Scalar(value) => EvalMatrix::new(1, 1, vec![value]),
            Self::Array(matrix) => matrix,
        }
    }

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

    /// The elements for a result of `rows` × `columns`, in its order.
    fn elements(&self, rows: usize, columns: usize) -> Elements<'_> {
        let step = match self {
            Self::Scalar(_) => Some(0),
            Self::Array(_) => (self.shape() == (rows, columns)).then_some(1),
        };
        Elements {
            operand: self,
            values: self.values(),
            step,
        }
    }

    /// The element at `row`, `column` of the broadcast shape: a single row or
    /// column repeats along its axis, and `None` lies outside the operand.
    pub(super) fn at(&self, row: usize, column: usize) -> Option<&Value> {
        match self {
            Self::Scalar(value) => Some(value),
            Self::Array(matrix) => {
                let own_row = if matrix.rows == 1 { 0 } else { row };
                let own_column = if matrix.columns == 1 { 0 } else { column };
                matrix
                    .get(own_row, own_column)
                    .or_else(|| matrix.element_past(own_row, own_column))
            }
        }
    }
}

/// An [`Operand`] read in the order of a result that may be larger.
struct Elements<'a> {
    operand: &'a Operand,
    values: &'a [Value],
    /// From one element to the next in `values`: 0 for one value, 1 for an
    /// array of the result's shape. `None` for an array of another shape.
    step: Option<usize>,
}

impl<'a> Elements<'a> {
    /// The element for the result's element `index`, which is at `row` and
    /// `column`, as [`Operand::at`] gives.
    #[inline]
    fn at(&self, index: usize, row: usize, column: usize) -> Option<&'a Value> {
        match self.step {
            Some(step) => self.values.get(index * step),
            None => self.operand.at(row, column),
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
        self.eval_array(ast, sheet, pass, depth + 1)
            .unwrap_or_else(|| Ok(Operand::Scalar(self.eval_ast(ast, sheet, pass, depth + 1))))
    }

    /// An operator node with an array operand, element by element.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no operator"
    )]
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

        let mut operand = |inner: &Ast| self.operator_operand(inner, sheet, pass, depth + 1);
        let result = match ast {
            Ast::Bin(op, left, right, _) => {
                self.operator_bound(left, right, sheet).refuse_too_large()?;
                let operator = BinaryOperator::Arithmetic(*op);
                combined(operator, operand(left)?, operand(right)?)?
            }
            Ast::Cmp(op, left, right, _) => {
                self.operator_bound(left, right, sheet).refuse_too_large()?;
                let operator = BinaryOperator::Comparison(*op);
                combined(operator, operand(left)?, operand(right)?)?
            }
            // Excel's unary plus returns its operand unchanged: text stays text.
            Ast::Pos(inner, _) => operand(inner)?,
            Ast::Neg(inner, _) => operand(inner)?.with_unary(UnaryOp::Neg)?,
            Ast::Percent(inner, _) => operand(inner)?.with_unary(UnaryOp::Percent)?,
            Ast::Chain(chain, _) => self.eval_chain_operand(chain, sheet, pass, depth)?,
            _ => return Err(FormulaError::Value),
        };

        Ok(result.into_matrix())
    }

    /// The steps of a chain with an array operand, one after another.
    fn eval_chain_operand(
        &self,
        chain: &OperatorChain,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Operand, FormulaError> {
        self.chain_bound(chain, sheet).refuse_too_large()?;

        let mut result = self.operator_operand(&chain.first, sheet, pass, depth + 1)?;
        for step in &chain.steps {
            result = match step {
                ChainStep::Binary(operator, operand) => {
                    let right = self.operator_operand(operand, sheet, pass, depth + 1)?;
                    combined(*operator, result, right)?
                }
                ChainStep::Neg => result.with_unary(UnaryOp::Neg)?,
                ChainStep::Pos => result,
                ChainStep::Percent => result.with_unary(UnaryOp::Percent)?,
            };
        }

        Ok(result)
    }

    /// The value of a chain of operators whose operands are single values.
    /// Out of line, so `eval_ast` stays small; the name's suffix keeps
    /// wasm-opt from inlining it back.
    #[inline(never)]
    pub(super) fn eval_chain_family(
        &self,
        chain: &OperatorChain,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Value {
        let mut value = self.eval_ast(&chain.first, sheet, pass, depth + 1);
        for step in &chain.steps {
            value = match step {
                ChainStep::Binary(BinaryOperator::Arithmetic(op), right) => {
                    binary(*op, &value, || self.eval_ast(right, sheet, pass, depth + 1))
                }
                ChainStep::Binary(BinaryOperator::Comparison(op), right) => {
                    let right_value = self.eval_ast(right, sheet, pass, depth + 1);
                    comparison(*op, &value, &right_value)
                }
                ChainStep::Neg => unary(UnaryOp::Neg, &value),
                ChainStep::Pos => value,
                ChainStep::Percent => unary(UnaryOp::Percent, &value),
            };
        }

        value
    }
}

/// `left operator right`, element by element. A single row, column or value
/// repeats to the other operand's shape; a cell outside an operand is `#N/A`.
fn combined(
    operator: BinaryOperator,
    left: Operand,
    right: Operand,
) -> Result<Operand, FormulaError> {
    if let (Operand::Scalar(left_value), Operand::Scalar(right_value)) = (&left, &right) {
        return Ok(Operand::Scalar(of_values(
            operator,
            left_value,
            right_value,
        )));
    }

    let mut operands = [left, right];
    let past_end = rest_of_result(&mut operands, &|rest, row, column| {
        let number = &Value::Number(1.0);
        let (left_value, right_value) = match (rest[0].at(row, column), rest[1].at(row, column)) {
            (Some(left_value), Some(right_value)) => (left_value, right_value),
            (Some(value), None) if ignores_number(operator, value) => (value, number),
            (None, Some(value)) if ignores_number(operator, value) => (number, value),
            _ => return None,
        };
        Some(of_values(operator, left_value, right_value))
    })?;
    let [left, right] = &operands;

    // One loop for each kind of operator, so that none asks for every element
    // which kind it is.
    match operator {
        BinaryOperator::Arithmetic(op) => {
            element_by_element(left, right, |left_cell, right_cell| {
                binary(op, left_cell, || right_cell)
            })
        }
        BinaryOperator::Comparison(op) => {
            element_by_element(left, right, |left_cell, right_cell| {
                comparison(op, left_cell, right_cell)
            })
        }
    }
    .map(|matrix| Operand::Array(matrix.with_past_end(past_end)))
}

/// `left operator right` for two values.
fn of_values(operator: BinaryOperator, left: &Value, right: &Value) -> Value {
    match operator {
        BinaryOperator::Arithmetic(op) => binary(op, left, || right),
        BinaryOperator::Comparison(op) => comparison(op, left, right),
    }
}

/// Whether `operator` gives the same result for `value` and any row number.
fn ignores_number(operator: BinaryOperator, value: &Value) -> bool {
    matches!(value, Value::Error(_))
        || (matches!(operator, BinaryOperator::Arithmetic(Op::Mul))
            && number_from_value(value) == Ok(0.0))
}

/// [`combined`] for an array operand and the operator `apply`. The loop holds
/// the only call of `apply`: with a second one, the compiler stops inlining it,
/// and array operators ran 8 to 12% slower.
fn element_by_element(
    left: &Operand,
    right: &Operand,
    apply: impl Fn(&Value, &Value) -> Value,
) -> Result<EvalMatrix, FormulaError> {
    let (left_rows, left_cols) = left.shape();
    let (right_rows, right_cols) = right.shape();
    let (rows, columns) = (left_rows.max(right_rows), left_cols.max(right_cols));
    let operand_bytes = left
        .bytes()
        .checked_add(right.bytes())
        .ok_or(FormulaError::Num)?;
    let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;

    let left_elements = left.elements(rows, columns);
    let right_elements = right.elements(rows, columns);
    let mut bytes = operand_bytes + cells * size_of::<Value>();
    let mut values = Vec::with_capacity(cells);
    let (mut row, mut column) = (0, 0);
    for index in 0..cells {
        let value = match (
            left_elements.at(index, row, column),
            right_elements.at(index, row, column),
        ) {
            (Some(left_cell), Some(right_cell)) => apply(left_cell, right_cell),
            _ => Value::Error(FormulaError::Na),
        };
        add_text_bytes(&mut bytes, &value)?;
        values.push(value);

        column += 1;
        if column == columns {
            column = 0;
            row += 1;
        }
    }

    Ok(EvalMatrix::new(rows, columns, values))
}
