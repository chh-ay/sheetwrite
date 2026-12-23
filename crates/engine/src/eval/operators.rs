//! Shared scalar semantics for scalar and element-wise operators.

use std::cmp::Ordering;

use crate::calc::{Ast, BinaryOperator, ChainStep, CmpOp, Op, OperatorChain};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::cells::{
    calculate_pairs, Elements, NumberRule, OfNumbers, Repeats, ShortArray, Source, SHORT_CELLS,
};
use super::math::excel_power;
use super::matrix::{add_text_bytes, EvalMatrix};
use super::shape::Extent;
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
    fn with_unary(self, op: UnaryOp) -> FormulaResult<Self> {
        if let Self::Scalar(value) = &self {
            return Ok(Self::Scalar(unary(op, value)));
        }

        // The second operand is never read.
        let of_numbers = OfNumbers {
            apply: |number, _| op.of_number(number),
            reads_booleans: true,
        };
        if self.is_short() {
            let values = self.into_short().ok_or(FormulaError::Value)?;
            let unread = ShortArray::one(Value::Number(0.0));
            let pair = |value: &Value, _: &Value| unary(op, value);
            let cells = ShortArray::combined(values, unread, &of_numbers, &pair);
            return Ok(Self::Array(cells.into()));
        }

        let operands = [self.source(), Source::Value(&Value::Number(0.0))];
        calculate_pairs(
            &operands,
            self.source().size(),
            Repeats::Once,
            Some(&of_numbers),
            &mut |elements| Ok(unary(op, &elements.value(0))),
        )
        .map(|cells| Self::Array(cells.into()))
    }

    fn is_short(&self) -> bool {
        match self {
            Self::Scalar(_) => true,
            Self::Array(matrix) => matrix.cells().short_values().is_some(),
        }
    }

    fn into_short(self) -> Option<ShortArray> {
        match self {
            Self::Scalar(value) => Some(ShortArray::one(value)),
            Self::Array(matrix) => matrix.into_short(),
        }
    }

    /// The bytes the operand holds, charged against the array byte budget.
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Scalar(Value::Text(text)) => text.len(),
            Self::Scalar(_) => 0,
            Self::Array(matrix) => matrix.bytes(),
        }
    }

    pub(super) fn first(&self) -> Value {
        match self {
            Self::Scalar(value) => value.clone(),
            Self::Array(matrix) => matrix.value(0, 0),
        }
    }

    pub(super) fn values(&self) -> Vec<Value> {
        match self {
            Self::Scalar(value) => vec![value.clone()],
            Self::Array(matrix) => matrix.values().collect(),
        }
    }

    pub(super) fn source(&self) -> Source<'_> {
        match self {
            Self::Scalar(value) => Source::Value(value),
            Self::Array(matrix) => Source::Cells(matrix.cells()),
        }
    }

    /// Rows and columns; a value is one cell.
    pub(super) const fn shape(&self) -> (usize, usize) {
        match self {
            Self::Scalar(_) => (1, 1),
            Self::Array(matrix) => (matrix.rows, matrix.columns),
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

        Ok(match result {
            Operand::Array(matrix) => matrix,
            Operand::Scalar(value) => EvalMatrix::new(1, 1, vec![value]),
        })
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
        return Ok(Operand::Scalar(match operator {
            BinaryOperator::Arithmetic(op) => binary(op, left_value, || right_value),
            BinaryOperator::Comparison(op) => comparison(op, left_value, right_value),
        }));
    }

    // One loop for each kind of operator, so that none asks for every element
    // which kind it is.
    match operator {
        BinaryOperator::Arithmetic(op) => {
            let of_numbers = OfNumbers {
                apply: |left_number, right_number| {
                    binary(op, &Value::Number(left_number), || {
                        Value::Number(right_number)
                    })
                },
                reads_booleans: true,
            };
            let pair =
                |left_value: &Value, right_value: &Value| binary(op, left_value, || right_value);
            let rule: &dyn NumberRule = &of_numbers;
            let of_numbers_or_none = (op != Op::Concat).then_some(rule);
            element_by_element(
                left,
                right,
                of_numbers_or_none,
                &pair,
                &|elements| match op {
                    Op::Mul => product(elements),
                    Op::Add | Op::Sub | Op::Div | Op::Pow | Op::Concat => {
                        binary(op, &elements.value(0), || elements.value(1))
                    }
                },
            )
        }
        BinaryOperator::Comparison(op) => {
            let of_numbers = OfNumbers {
                apply: |left_number, right_number| {
                    comparison(
                        op,
                        &Value::Number(left_number),
                        &Value::Number(right_number),
                    )
                },
                reads_booleans: false,
            };
            let pair =
                |left_value: &Value, right_value: &Value| comparison(op, left_value, right_value);
            element_by_element(left, right, Some(&of_numbers), &pair, &|elements| {
                comparison(op, &elements.value(0), &elements.value(1))
            })
        }
    }
    .map(Operand::Array)
}

/// Zero times any row number is zero, so `(A:A<>"")*ROW(A:A)` doesn't read a
/// million of them where column A is empty.
fn product(elements: &Elements<'_, '_>) -> Value {
    for (counting, other) in [(0, 1), (1, 0)] {
        if elements.counts(counting) && !elements.counts(other) {
            let factor = elements.value(other);
            if number_from_value(&factor) == Ok(0.0) {
                return Value::Number(0.0);
            }
        }
    }

    binary(Op::Mul, &elements.value(0), || elements.value(1))
}

/// [`combined`] for an array operand and the operator `apply`.
fn element_by_element(
    left: Operand,
    right: Operand,
    of_numbers: Option<&dyn NumberRule>,
    pair: &dyn Fn(&Value, &Value) -> Value,
    apply: &dyn Fn(&Elements<'_, '_>) -> Value,
) -> FormulaResult<EvalMatrix> {
    let sources = [left.source(), right.source()];
    let [left_size, right_size] = sources.map(Source::size);
    let size = Extent {
        rows: left_size.rows.max(right_size.rows),
        columns: left_size.columns.max(right_size.columns),
    };
    // Even with the longest texts, short arrays are far below the byte limit.
    if size.cells() <= SHORT_CELLS {
        if let (Some(rule), true, true) = (of_numbers, left.is_short(), right.is_short()) {
            let short = left.into_short().zip(right.into_short());
            let (kept, other) = short.ok_or(FormulaError::Value)?;
            return Ok(ShortArray::combined(kept, other, rule, pair).into());
        }

        return calculate_pairs(&sources, size, Repeats::Once, of_numbers, &mut |elements| {
            Ok(apply(elements))
        })
        .map(EvalMatrix::from);
    }

    let operand_bytes = left
        .bytes()
        .checked_add(right.bytes())
        .ok_or(FormulaError::Num)?;
    let mut bytes = operand_bytes;
    let result = calculate_pairs(&sources, size, Repeats::Once, of_numbers, &mut |elements| {
        let value = apply(elements);
        add_text_bytes(&mut bytes, &value)?;
        Ok(value)
    })?;
    Ok(result.into())
}
