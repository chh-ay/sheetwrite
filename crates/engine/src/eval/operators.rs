//! Shared scalar semantics for scalar and element-wise operators.

use std::cmp::Ordering;

use crate::calc::{Ast, BinaryOperator, ChainStep, CmpOp, Op, OperatorChain};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value, FORMULA_RECURSION_LIMIT};

use super::array::ast_produces_array;
use super::cells::{
    calculate_pairs, Elements, NumberRule, OfNumbers, OtherOperand, PairRule, Repeats,
    ShortOperand, Source, SHORT_CELLS,
};
use super::math::excel_power;
use super::matrix::{add_text_bytes, range_from_ast, EvalMatrix};
use super::shape::Extent;
use super::value::{compare_operands, number_from_value, text_from_value};
use super::{near_zero, EvalAt, EvalPass};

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
    arithmetic(op, left, right)
}

/// Always inlined, so that a loop over numbers asks once which operator it is.
#[inline(always)]
fn arithmetic(op: Op, left: f64, right: f64) -> Value {
    match op {
        Op::Add => Value::number(left + right),
        Op::Sub => Value::number(left - right),
        Op::LastAdd => near_zero::last_sum(left, left + right),
        Op::LastSub => near_zero::last_sum(left, left - right),
        Op::Mul => Value::number(left * right),
        Op::Div if right == 0.0 => Value::Error(FormulaError::DivZero),
        Op::Div => Value::number(left / right),
        Op::Pow => excel_power(left, right).map_or_else(Value::Error, Value::number),
        Op::Concat => unreachable!("concatenation reads texts"),
    }
}

/// `left operator right` for any two values. Out of line, so that the loops of
/// all operators share it.
#[inline(never)]
fn pair_result(operator: BinaryOperator, left: &Value, right: &Value) -> Value {
    match operator {
        BinaryOperator::Arithmetic(op) => binary(op, left, || right),
        BinaryOperator::Comparison(op) => comparison(op, left, right),
    }
}

#[inline]
pub(super) fn comparison(op: CmpOp, left: &Value, right: &Value) -> Value {
    let ordering = match compare_operands(left, right) {
        Ok(ordering) => ordering,
        Err(error) => return Value::Error(error),
    };
    Value::Bool(ordering_passes(op, ordering))
}

#[inline]
pub(crate) const fn ordering_passes(op: CmpOp, ordering: Ordering) -> bool {
    match op {
        CmpOp::Eq => ordering.is_eq(),
        CmpOp::Ne => ordering.is_ne(),
        CmpOp::Lt => ordering.is_lt(),
        CmpOp::Gt => ordering.is_gt(),
        CmpOp::Le => ordering.is_le(),
        CmpOp::Ge => ordering.is_ge(),
    }
}

/// An element-wise argument: one value, or an array that broadcasts to the
/// shape of the whole call (operators and the lifted branch functions).
pub(super) enum Operand {
    /// One value, the same in every element.
    Scalar(Value),
    /// An array, read through [`Operand::at`].
    Array(EvalMatrix),
}

impl From<Operand> for EvalMatrix {
    fn from(operand: Operand) -> Self {
        match operand {
            Operand::Scalar(value) => Self::one_value(value),
            Operand::Array(matrix) => matrix,
        }
    }
}

impl From<EvalMatrix> for Operand {
    fn from(matrix: EvalMatrix) -> Self {
        if matrix.is_one_value() {
            Self::Scalar(matrix.into_first())
        } else {
            Self::Array(matrix)
        }
    }
}

impl Operand {
    /// The value at a place of the result: one row repeats down, one column
    /// across, and outside a smaller array there is `#N/A`.
    pub(super) fn shown_at(&self, row: usize, column: usize) -> Value {
        let Self::Array(matrix) = self else {
            return self.first();
        };
        let own_row = if matrix.rows == 1 { 0 } else { row };
        let own_column = if matrix.columns == 1 { 0 } else { column };
        matrix
            .get(own_row, own_column)
            .unwrap_or(Value::Error(FormulaError::Na))
    }

    pub(super) const fn is_one_value(&self) -> bool {
        matches!(self, Self::Scalar(_))
    }

    /// `op` applied to every element.
    fn with_unary(mut self, op: UnaryOp) -> FormulaResult<Self> {
        if let Self::Scalar(value) = &self {
            return Ok(Self::Scalar(unary(op, value)));
        }

        let of_value = |value: &Value| match value {
            Value::Number(number) if number.is_finite() => op.of_number(*number),
            Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) => {
                unary(op, value)
            }
        };
        if let Some(values) = self.short_values_mut() {
            for value in values {
                *value = of_value(value);
            }
            return Ok(self);
        }

        // The second operand is never read.
        let operands = [self.source(), Source::Value(&Value::Number(0.0))];
        let of_numbers = OfNumbers {
            apply: |number, _| op.of_number(number),
            reads_booleans: true,
        };
        calculate_pairs(
            &operands,
            self.source().size(),
            Repeats::Once,
            Some(&of_numbers),
            &mut |elements| Ok(of_value(&elements.value(0))),
        )
        .map(|cells| Self::Array(cells.into()))
    }

    /// The values of a short array, to be overwritten; `None` for one value.
    const fn short_values_mut(&mut self) -> Option<&mut [Value]> {
        match self {
            Self::Scalar(_) => None,
            Self::Array(matrix) => matrix.short_values_mut(),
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
            Self::Array(matrix) => matrix.written_out(),
        }
    }

    pub(super) const fn source(&self) -> Source<'_> {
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
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the array dispatch has something to choose only for every other node"
    )]
    pub(super) fn operator_operand(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Operand, FormulaError> {
        match ast {
            Ast::Range(..) | Ast::AbsRange(..) => {
                let range = range_from_ast(ast, self.name_scope(sheet)).ok_or(FormulaError::Ref)?;
                let matrix = self.eval_range_matrix(range, pass, depth + 1)?;
                matrix.validate_copies(1)?;
                return Ok(Operand::Array(matrix));
            }
            Ast::Bin(..)
            | Ast::Cmp(..)
            | Ast::Neg(..)
            | Ast::Pos(..)
            | Ast::Percent(..)
            | Ast::Chain(..)
                if ast_produces_array(ast, pass.shapes(self.name_scope(sheet))) =>
            {
                if super::analysis::stack_low(pass) {
                    return Err(FormulaError::Num);
                }
                return self.operator_result(ast, sheet, pass, depth + 1);
            }
            _ => {}
        }

        Ok(self.operand_beside_array(ast, sheet, pass, depth))
    }

    /// An array that fails is one error, which spreads over the elements of the
    /// others: `COLUMNS(FILTER(A1,FALSE)&{1,2})` is 2.
    pub(super) fn operand_beside_array(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Operand {
        match self.eval_dynamic_array(ast, sheet, pass, depth + 1) {
            // `OFFSET(A1,0,0)` is one value here, and `{1}` an array.
            Some(Ok(matrix))
                if matrix.cell_count() == 1
                    && self.gives_one_value(ast, EvalAt::new(sheet, depth + 1), pass) =>
            {
                Operand::Scalar(matrix.into_first())
            }
            Some(Ok(matrix)) => matrix.into(),
            Some(Err(error)) => Operand::Scalar(Value::Error(error)),
            None => Operand::Scalar(self.eval_ast(ast, sheet, pass, depth + 1)),
        }
    }

    /// An operator node with an array operand, element by element.
    #[inline(never)]
    pub(super) fn eval_operator_array_family(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        // The result covers each operand, so none inside is larger.
        if !reads_only_cells(ast) {
            self.size_bound(ast, sheet).refuse_too_large()?;
        }

        let result = self.operator_result(ast, sheet, pass, depth)?;
        if let Operand::Scalar(Value::Error(error)) = result {
            return Err(error);
        }
        Ok(EvalMatrix::from(result))
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other node is no operator"
    )]
    fn operator_result(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Operand, FormulaError> {
        if depth > FORMULA_RECURSION_LIMIT {
            return Err(FormulaError::Num);
        }

        let mut operand = |inner: &Ast| self.operator_operand(inner, sheet, pass, depth + 1);
        match ast {
            Ast::Bin(op, left, right, _) => {
                let operator = BinaryOperator::Arithmetic(*op);
                combined(operator, operand(left)?, operand(right)?)
            }
            Ast::Cmp(op, left, right, _) => {
                let operator = BinaryOperator::Comparison(*op);
                combined(operator, operand(left)?, operand(right)?)
            }
            // Excel's unary plus returns its operand unchanged: text stays text.
            Ast::Pos(inner, _) => operand(inner),
            Ast::Neg(inner, _) => operand(inner)?.with_unary(UnaryOp::Neg),
            Ast::Percent(inner, _) => operand(inner)?.with_unary(UnaryOp::Percent),
            Ast::Chain(chain, _) => self.eval_chain_operand(chain, sheet, pass, depth),
            _ => Err(FormulaError::Value),
        }
    }

    /// The steps of a chain with an array operand, one after another.
    fn eval_chain_operand(
        &self,
        chain: &OperatorChain,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Operand, FormulaError> {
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

/// Whether each operand holds no more than its sheet does. Their result can
/// still be too large, a tall range times a wide one; it is refused after they
/// are read.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other node can give an array of any size"
)]
pub(super) fn reads_only_cells(ast: &Ast) -> bool {
    match ast {
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Missing
        | Ast::Cell(..)
        | Ast::AbsCell(..)
        | Ast::Range(..)
        | Ast::AbsRange(..) => true,
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            reads_only_cells(left) && reads_only_cells(right)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => reads_only_cells(inner),
        Ast::Chain(chain, _) => chain.operands().all(reads_only_cells),
        _ => false,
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
        return Ok(Operand::Scalar(pair_result(
            operator,
            left_value,
            right_value,
        )));
    }

    // One loop over numbers for each kind of operator, so that none asks for
    // every element which kind it is. All else goes through one function.
    let pair =
        |left_value: &Value, right_value: &Value| pair_result(operator, left_value, right_value);
    match operator {
        BinaryOperator::Arithmetic(op) => {
            let of_numbers = OfNumbers {
                apply: |left_number, right_number| arithmetic(op, left_number, right_number),
                reads_booleans: true,
            };
            let rule: &dyn NumberRule = &of_numbers;
            let of_numbers_or_none = (op != Op::Concat).then_some(rule);
            element_by_element_family(left, right, of_numbers_or_none, &pair, op == Op::Mul)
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
            element_by_element_family(left, right, Some(&of_numbers), &pair, false)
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

/// [`combined`] for two short operands, or `None` for others. The result takes
/// the place of the operand that has its size, so a chain of operators needs no
/// new list for each step.
fn in_place(
    left: &mut Operand,
    right: &mut Operand,
    rule: &dyn NumberRule,
    pair: PairRule<'_>,
) -> Option<EvalMatrix> {
    let left_operand = ShortOperand::of(left.source())?;
    let right_operand = ShortOperand::of(right.source())?;
    let (left_size, right_size) = (left_operand.size(), right_operand.size());
    let size = Extent {
        rows: left_size.rows.max(right_size.rows),
        columns: left_size.columns.max(right_size.columns),
    };
    if size.cells() > SHORT_CELLS || !left_operand.covers(size) || !right_operand.covers(size) {
        return None;
    }

    let has_size =
        |operand: &Operand, own: Extent| own == size && matches!(operand, Operand::Array(_));
    let is_left = has_size(left, left_size) || !has_size(right, right_size);
    let (kept, other) = if is_left {
        (left, right)
    } else {
        (right, left)
    };
    if !has_size(kept, kept.source().size()) {
        let stretched = ShortOperand::of(kept.source())?.stretched(size);
        *kept = Operand::Array(stretched.into());
    }
    let read = ShortOperand::of(other.source())?;
    let other_operand = OtherOperand {
        values: read,
        is_right: is_left,
    };
    rule.in_place(kept.short_values_mut()?, size.columns, other_operand, pair);
    match std::mem::replace(kept, Operand::Scalar(Value::Blank)) {
        Operand::Array(matrix) => Some(matrix),
        Operand::Scalar(_) => None,
    }
}

/// [`combined`] for an array operand and the operator `pair`; `is_product` for
/// `*`, which needs only one of its operands where that is zero.
#[inline(never)]
fn element_by_element_family(
    mut left: Operand,
    mut right: Operand,
    of_numbers: Option<&dyn NumberRule>,
    pair: PairRule<'_>,
    is_product: bool,
) -> FormulaResult<EvalMatrix> {
    if let Some(rule) = of_numbers {
        if let Some(result) = in_place(&mut left, &mut right, rule, pair) {
            return Ok(result);
        }
    }

    let sources = [left.source(), right.source()];
    let [left_size, right_size] = sources.map(Source::size);
    let size = Extent {
        rows: left_size.rows.max(right_size.rows),
        columns: left_size.columns.max(right_size.columns),
    };
    // Outside a smaller operand the other one isn't read: `{1,2,"a"}*{1,2}` ends
    // in #N/A (Excel 16.0.20625).
    let result_of = |elements: &Elements<'_, '_>| {
        if elements.has_outside() {
            Value::Error(FormulaError::Na)
        } else if is_product {
            product(elements)
        } else {
            pair(&elements.value(0), &elements.value(1))
        }
    };
    // Even with the longest texts, short arrays are far below the byte limit.
    if size.cells() <= SHORT_CELLS {
        return calculate_pairs(&sources, size, Repeats::Once, of_numbers, &mut |elements| {
            Ok(result_of(elements))
        })
        .map(EvalMatrix::from);
    }

    let operand_bytes = left
        .bytes()
        .checked_add(right.bytes())
        .ok_or(FormulaError::Num)?;
    let mut bytes = operand_bytes;
    let result = calculate_pairs(&sources, size, Repeats::Once, of_numbers, &mut |elements| {
        let value = result_of(elements);
        add_text_bytes(&mut bytes, &value)?;
        Ok(value)
    })?;
    Ok(result.into())
}
