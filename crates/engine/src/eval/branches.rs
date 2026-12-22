//! IF, IFERROR, IFNA, IFS, SWITCH and CHOOSE when an argument is an array.
//!
//! `eval_func_family` runs the scalar forms of these functions and evaluates only
//! the argument a call takes. This module serves a call that the shape
//! checks mark as an array ([`ast_produces_array`]). When every selecting
//! argument (the IF and IFS conditions, the value IFERROR and IFNA test, the
//! SWITCH expression and its cases, the CHOOSE index) is one value, the call
//! still evaluates only the argument it takes, which can be an array or a
//! range. When a selecting argument is an array, the call is lifted as in
//! Excel: every argument broadcasts to the largest row and column count, an
//! argument with more than one but fewer rows or columns than that gives
//! #N/A outside itself, and the scalar rule picks each element.

use std::cmp::Ordering;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::array::{ast_produces_array, Shapes};
use super::lookup::positive_index;
use super::matrix::{add_text_bytes, EvalMatrix, UNKNOWN_SIZE_PRECHARGE};
use super::operators::Operand;
use super::shape::ArrayShape;
use super::value::{bool_from_value, compare_values};
use super::{EvalAt, EvalPass};

/// A function that returns one of its arguments.
#[derive(Clone, Copy)]
enum Branching {
    If,
    IfError,
    IfNa,
    Ifs,
    Switch,
    Choose,
}

/// What a call returns for one element: the argument at an index, or a
/// value its rule computed (an error, FALSE for IF without
/// `value_if_false`, 0 for IFERROR without `value_if_error`, or the value
/// IFERROR and IFNA tested).
enum Pick {
    Argument(usize),
    Value(Value),
}

impl Branching {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function returns none of its arguments"
    )]
    const fn of(func: Func) -> Option<Self> {
        match func {
            Func::If => Some(Self::If),
            Func::IfError => Some(Self::IfError),
            Func::IfNa => Some(Self::IfNa),
            Func::Ifs => Some(Self::Ifs),
            Func::Switch => Some(Self::Switch),
            Func::Choose => Some(Self::Choose),
            _ => None,
        }
    }

    /// Whether a call takes `count` arguments, as the scalar forms check.
    const fn takes(self, count: usize) -> bool {
        match self {
            Self::If => matches!(count, 2 | 3),
            Self::IfError => matches!(count, 1 | 2),
            Self::IfNa => count == 2,
            Self::Ifs => count >= 2 && count.is_multiple_of(2),
            Self::Switch => count >= 3,
            Self::Choose => count >= 2,
        }
    }

    /// Whether a selecting argument is an array, so the call is lifted.
    fn lifts(self, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
        let is_array = |argument: &Ast| ast_produces_array(argument, shapes);
        match self {
            Self::If | Self::IfError | Self::IfNa | Self::Choose => {
                arguments.first().is_some_and(is_array)
            }
            Self::Ifs => arguments.iter().step_by(2).any(is_array),
            Self::Switch => {
                let cases = arguments
                    .get(1..switch_pairs_end(arguments.len()))
                    .unwrap_or_default();
                arguments.first().is_some_and(is_array) || cases.iter().step_by(2).any(is_array)
            }
        }
    }

    /// Whether an unlifted call of `count` arguments can return argument
    /// `index` as it is: a branch, a value, a result, a choice, or the value
    /// IFERROR and IFNA test.
    fn returns_argument(self, index: usize, count: usize) -> bool {
        match self {
            Self::If | Self::Choose => index > 0,
            Self::IfError | Self::IfNa => true,
            Self::Ifs => !index.is_multiple_of(2),
            Self::Switch => {
                let pairs_end = switch_pairs_end(count);
                ((2..pairs_end).contains(&index) && index.is_multiple_of(2)) || index == pairs_end
            }
        }
    }

    /// The scalar rule of the function. `element` gives the value of an
    /// argument; the rule asks only for the arguments it needs, in order.
    fn pick(self, arguments: &[Ast], mut element: impl FnMut(usize) -> Value) -> Pick {
        match self {
            Self::If => match bool_from_value(&element(0)) {
                Ok(true) => Pick::Argument(1),
                Ok(false) if arguments.len() > 2 => Pick::Argument(2),
                Ok(false) => Pick::Value(Value::Bool(false)),
                Err(error) => Pick::Value(Value::Error(error)),
            },
            Self::IfError => match element(0) {
                Value::Error(_) if arguments.len() > 1 => Pick::Argument(1),
                Value::Error(_) => Pick::Value(Value::Number(0.0)),
                value @ (Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank) => {
                    Pick::Value(value)
                }
            },
            Self::IfNa => match element(0) {
                Value::Error(FormulaError::Na) => Pick::Argument(1),
                value @ (Value::Number(_)
                | Value::Text(_)
                | Value::Bool(_)
                | Value::Blank
                | Value::Error(_)) => Pick::Value(value),
            },
            Self::Ifs => pick_ifs(arguments.len(), element),
            Self::Switch => pick_switch(arguments.len(), element),
            Self::Choose => match positive_index(&element(0)) {
                Ok(position) if position + 1 < arguments.len() => Pick::Argument(position + 1),
                Ok(_) => Pick::Value(Value::Error(FormulaError::Value)),
                Err(error) => Pick::Value(Value::Error(error)),
            },
        }
    }
}

/// The end of SWITCH's case and result pairs; an even argument count ends
/// with a default.
const fn switch_pairs_end(count: usize) -> usize {
    if count.is_multiple_of(2) {
        count - 1
    } else {
        count
    }
}

/// IFS: the value after the first TRUE condition, #N/A when none is TRUE.
fn pick_ifs(count: usize, mut element: impl FnMut(usize) -> Value) -> Pick {
    for condition in (0..count).step_by(2) {
        match bool_from_value(&element(condition)) {
            Ok(true) => return Pick::Argument(condition + 1),
            Ok(false) => {}
            Err(error) => return Pick::Value(Value::Error(error)),
        }
    }
    Pick::Value(Value::Error(FormulaError::Na))
}

/// SWITCH: the result after the first case equal to the expression, else
/// the default, else #N/A.
fn pick_switch(count: usize, mut element: impl FnMut(usize) -> Value) -> Pick {
    let expression = element(0);
    if let Value::Error(error) = expression {
        return Pick::Value(Value::Error(error));
    }
    let pairs_end = switch_pairs_end(count);
    for case in (1..pairs_end).step_by(2) {
        match compare_values(&expression, &element(case)) {
            Ok(Ordering::Equal) => return Pick::Argument(case + 1),
            Ok(Ordering::Less | Ordering::Greater) => {}
            Err(error) => return Pick::Value(Value::Error(error)),
        }
    }
    if pairs_end < count {
        Pick::Argument(pairs_end)
    } else {
        Pick::Value(Value::Error(FormulaError::Na))
    }
}

#[derive(Clone, Copy)]
struct LiftedCall<'a> {
    kind: Branching,
    args: &'a [Ast],
    sheet: SheetHandle,
    depth: usize,
}

impl CellStore {
    /// An IF, IFERROR, IFNA, IFS, SWITCH or CHOOSE `call` as an array, or
    /// `None` when it is a scalar expression. CHOOSE always answers, so
    /// `ROWS(CHOOSE(1,5))` is 1. Out of line, like every `*_family` handler,
    /// so neither the shape check nor the array path adds to the evaluator
    /// the array dispatch is inlined into.
    #[inline(never)]
    pub(super) fn eval_branches_family(
        &self,
        call: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        if !matches!(call, Ast::Func(Func::Choose, ..))
            && !ast_produces_array(call, pass.shapes(self.name_scope(sheet)))
        {
            return None;
        }
        // The array path is part of the array family; see `families.json`.
        #[cfg(feature = "analysis")]
        if !crate::families::is_resident(crate::families::Module::Array) {
            return Some(Err(FormulaError::Loading));
        }
        Some(self.eval_branches(call, sheet, pass, depth))
    }

    /// The argument a call of `func` returns as it is, a reference too, as
    /// in `A1:IF(B1,A3,A4)`: the branch, choice or result the scalar rule
    /// takes. `None` when the call returns none of its arguments whole: a
    /// lifted call, IFERROR and IFNA, whose result is never a reference, and
    /// every other function. The value the call gives instead of an
    /// argument, such as IF's FALSE, is `Err`.
    pub(super) fn returned_argument<'a>(
        &self,
        func: Func,
        arguments: &'a [Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<&'a Ast, Value>> {
        let kind = Branching::of(func)?;
        if matches!(kind, Branching::IfError | Branching::IfNa)
            || !kind.takes(arguments.len())
            || kind.lifts(arguments, pass.shapes(self.name_scope(at.sheet)))
        {
            return None;
        }
        let picked = kind.pick(arguments, |index| {
            self.eval_ast(&arguments[index], at.sheet, pass, at.depth + 1)
        });
        Some(match picked {
            Pick::Argument(index) => Ok(&arguments[index]),
            Pick::Value(value) => Err(value),
        })
    }

    /// A branching `call` as an array: the argument it takes, or the lifted
    /// call when a selecting argument is an array. Any other node is
    /// #VALUE!.
    #[inline(never)]
    fn eval_branches(
        &self,
        call: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<EvalMatrix, FormulaError> {
        check_stack(pass)?;
        let Ast::Func(func, arguments, _) = call else {
            return Err(FormulaError::Value);
        };
        let kind = Branching::of(*func).ok_or(FormulaError::Value)?;
        if !kind.takes(arguments.len()) {
            return Err(FormulaError::Value);
        }
        if kind.lifts(arguments, pass.shapes(self.name_scope(sheet))) {
            let lifted = LiftedCall {
                kind,
                args: arguments,
                sheet,
                depth,
            };
            return self.eval_lifted_branches(lifted, pass);
        }

        let picked = kind.pick(arguments, |index| {
            self.eval_ast(&arguments[index], sheet, pass, depth + 1)
        });
        let value = match picked {
            Pick::Argument(index) => {
                match self.branch_operand(&arguments[index], sheet, pass, depth) {
                    Operand::Array(matrix) => return Ok(matrix),
                    Operand::Scalar(value) => value,
                }
            }
            Pick::Value(value) => value,
        };
        Ok(EvalMatrix::new(1, 1, vec![value]))
    }

    /// The array shape of a branching `call` before evaluation. A lifted
    /// call has the largest row and column count of its arguments. A call
    /// that returns one argument has the shape its candidates share: the
    /// arguments it can return, and FALSE for IF without `value_if_false`.
    /// Candidates of different shapes leave the shape unknown until the call
    /// runs (#VALUE!). An error result needs no shape: callers pass it on.
    pub(super) fn branches_shape(
        &self,
        call: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ArrayShape> {
        let Ast::Func(func, arguments, _) = call else {
            return Err(FormulaError::Value);
        };
        let kind = Branching::of(*func)
            .filter(|kind| kind.takes(arguments.len()))
            .ok_or(FormulaError::Value)?;
        let lifted = kind.lifts(arguments, pass.shapes(self.name_scope(formula_sheet)));

        let implicit_false = matches!(kind, Branching::If) && arguments.len() == 2;
        let mut first = implicit_false.then_some(ArrayShape::CELL);
        let mut same = true;
        let (mut rows, mut columns) = (1, 1);
        for (index, argument) in arguments.iter().enumerate() {
            if lifted || kind.returns_argument(index, arguments.len()) {
                let shape = self.argument_shape(argument, formula_sheet, pass)?;
                same &= *first.get_or_insert(shape) == shape;
                rows = rows.max(shape.rows);
                columns = columns.max(shape.columns);
            }
        }
        if !lifted && !same {
            return Err(FormulaError::Value);
        }
        ArrayShape::of(rows, columns)
    }

    /// The shape of one argument before evaluation; a value is one cell.
    pub(super) fn argument_shape(
        &self,
        argument: &Ast,
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ArrayShape> {
        if ast_produces_array(argument, pass.shapes(self.name_scope(formula_sheet))) {
            self.matrix_shape(argument, formula_sheet, pass)
        } else {
            Ok(ArrayShape::CELL)
        }
    }

    /// The spill budget a branching call charges before it runs: the largest
    /// bound among its arguments, or the unknown-size charge when none has
    /// one. Errors in an argument's bound belong to that argument, which the
    /// call may not take. A lifted row and column broadcast to a larger
    /// rectangle; the pending loop charges the rest after evaluation.
    pub(super) fn branches_bound(
        &self,
        arguments: &[Ast],
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> usize {
        arguments
            .iter()
            .filter_map(|argument| {
                self.dynamic_array_bound(argument, formula_sheet, pass)?
                    .ok()
            })
            .max()
            .unwrap_or(UNKNOWN_SIZE_PRECHARGE)
    }

    /// One argument of a branching call: an empty argument is 0, as in
    /// Excel, and any other is its array or its value. An array that fails
    /// is that error as a value, which IFERROR and IFNA test and the other
    /// functions return where they take it.
    fn branch_operand(
        &self,
        argument: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Operand {
        if matches!(argument, Ast::Missing) {
            return Operand::Scalar(Value::Number(0.0));
        }
        match self.eval_dynamic_array(argument, sheet, pass, depth + 1) {
            Some(Ok(matrix)) => Operand::Array(matrix),
            Some(Err(error)) => Operand::Scalar(Value::Error(error)),
            None => Operand::Scalar(self.eval_ast(argument, sheet, pass, depth + 1)),
        }
    }

    /// The lifted call: every argument evaluated and broadcast to one shape,
    /// each element picked by the function's scalar rule.
    fn eval_lifted_branches(
        &self,
        call: LiftedCall<'_>,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let LiftedCall {
            kind,
            args: arguments,
            sheet,
            depth,
        } = call;
        let mut operands = Vec::with_capacity(arguments.len());
        let (mut rows, mut columns, mut operand_bytes) = (1, 1, 0_usize);
        for argument in arguments {
            let operand = self.branch_operand(argument, sheet, pass, depth);
            let (operand_rows, operand_cols) = operand.shape();
            rows = rows.max(operand_rows);
            columns = columns.max(operand_cols);
            operand_bytes = operand_bytes
                .checked_add(operand.bytes())
                .ok_or(FormulaError::Num)?;
            operands.push(operand);
        }

        let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;
        let mut bytes = operand_bytes + cells * size_of::<Value>();
        let mut values = Vec::with_capacity(cells);
        // Argument `index` at (`row`, `column`); `#N/A` outside a smaller one.
        let element = |row: usize, column: usize, index: usize| {
            operands
                .get(index)
                .and_then(|operand| operand.at(row, column))
                .cloned()
                .unwrap_or(Value::Error(FormulaError::Na))
        };
        for row in 0..rows {
            for column in 0..columns {
                let value = match kind.pick(arguments, |index| element(row, column, index)) {
                    Pick::Argument(index) => element(row, column, index),
                    Pick::Value(value) => value,
                };
                add_text_bytes(&mut bytes, &value)?;
                values.push(value);
            }
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }
}

/// `#NUM!` when a LAMBDA call is in progress with too little stack left to
/// go deeper. Inlined, so a family's code asks about its own stack.
#[inline(always)]
#[cfg_attr(
    not(feature = "analysis"),
    expect(
        clippy::missing_const_for_fn,
        reason = "with LAMBDA, the check reads the stack, which a const fn cannot"
    )
)]
pub(super) fn check_stack(pass: &EvalPass<'_>) -> Result<(), FormulaError> {
    if stack_low(pass) {
        Err(FormulaError::Num)
    } else {
        Ok(())
    }
}

/// The evaluator asks how much stack is left at every fourth level: the
/// primary module keeps 128 KiB in reserve, far more than four frames, and
/// asking at every level cost the lambda-call and named-lambda rows 3%.
const STACK_CHECK_MASK: usize = 0b11;

/// [`stack_low`] for the evaluator at level `depth`, which asks only at
/// every fourth level.
#[cfg_attr(
    not(feature = "analysis"),
    expect(
        clippy::missing_const_for_fn,
        reason = "with LAMBDA, the check reads the stack, which a const fn cannot"
    )
)]
#[inline(always)]
pub(super) fn stack_low_at(pass: &EvalPass<'_>, depth: usize) -> bool {
    depth & STACK_CHECK_MASK == 0 && stack_low(pass)
}

/// Whether a LAMBDA call is in progress with too little stack left to go
/// deeper.
#[cfg(feature = "analysis")]
#[inline(always)]
pub(super) fn stack_low(pass: &EvalPass<'_>) -> bool {
    super::analysis::stack_low(pass)
}

/// Never: an engine without LAMBDA has no deep recursion.
#[cfg(not(feature = "analysis"))]
pub(super) const fn stack_low(_: &EvalPass<'_>) -> bool {
    false
}
