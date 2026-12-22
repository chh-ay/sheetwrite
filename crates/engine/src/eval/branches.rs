//! IF, IFERROR, IFNA, IFS, SWITCH and CHOOSE when an argument is an array.
//!
//! `eval_func_family` runs the scalar forms of these functions and evaluates only
//! the argument a call takes. This module serves a call that the shape
//! checks mark as an array ([`ast_produces_array`]). When every selecting
//! argument (the IF and IFS conditions, the value IFERROR and IFNA test, the
//! SWITCH expression and its cases, the CHOOSE index) is one value, the call
//! still evaluates only the argument it takes, which can be an array or a
//! range. When a selecting argument is an array and none before it decides, the
//! call is lifted as in Excel: every argument broadcasts to the largest row and column count, an
//! argument with more than one but fewer rows or columns than that gives
//! #N/A outside itself, and the scalar rule picks each element.

use std::cmp::Ordering;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, Value};

use super::array::{ast_produces_array, Shapes};
use super::lookup::positive_index;
use super::matrix::{add_text_bytes, EvalMatrix};
use super::operators::Operand;
use super::shape::SizeBound;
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

/// Whether a call of `func` returns one of its arguments for each element of an
/// array, so its result is an array of values.
pub(super) fn branches_are_lifted(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    Branching::of(func).is_some_and(|kind| kind.lifts(arguments, shapes))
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
        self.first_array(arguments, shapes).is_some()
    }

    /// The first selecting argument that is an array.
    fn first_array(self, arguments: &[Ast], shapes: Shapes<'_>) -> Option<usize> {
        let is_array = |&index: &usize| {
            arguments
                .get(index)
                .is_some_and(|argument| ast_produces_array(argument, shapes))
        };
        match self {
            Self::If | Self::IfError | Self::IfNa | Self::Choose => Some(0).filter(is_array),
            Self::Ifs => (0..arguments.len()).step_by(2).find(is_array),
            Self::Switch => Some(0).filter(is_array).or_else(|| {
                (1..switch_pairs_end(arguments.len()))
                    .step_by(2)
                    .find(is_array)
            }),
        }
    }

    /// What the selecting arguments before `first_array` decide: Excel goes
    /// through them in order and spreads the call only when none of them
    /// does.
    fn decided_before(
        self,
        first_array: usize,
        element: impl FnMut(usize) -> Value,
    ) -> Option<Pick> {
        match self {
            Self::Ifs => first_true(first_array, element),
            Self::Switch if first_array > 0 => first_equal(first_array, element),
            Self::If | Self::IfError | Self::IfNa | Self::Switch | Self::Choose => None,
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
fn pick_ifs(count: usize, element: impl FnMut(usize) -> Value) -> Pick {
    first_true(count, element).unwrap_or(Pick::Value(Value::Error(FormulaError::Na)))
}

/// What the conditions of an IFS before argument `end` decide.
fn first_true(end: usize, mut element: impl FnMut(usize) -> Value) -> Option<Pick> {
    (0..end)
        .step_by(2)
        .find_map(|condition| match bool_from_value(&element(condition)) {
            Ok(true) => Some(Pick::Argument(condition + 1)),
            Ok(false) => None,
            Err(error) => Some(Pick::Value(Value::Error(error))),
        })
}

/// SWITCH: the result after the first case equal to the expression, else
/// the default, else #N/A.
fn pick_switch(count: usize, element: impl FnMut(usize) -> Value) -> Pick {
    let pairs_end = switch_pairs_end(count);
    first_equal(pairs_end, element).unwrap_or(if pairs_end < count {
        Pick::Argument(pairs_end)
    } else {
        Pick::Value(Value::Error(FormulaError::Na))
    })
}

/// What the expression of a SWITCH and its cases before argument `end`
/// decide.
fn first_equal(end: usize, mut element: impl FnMut(usize) -> Value) -> Option<Pick> {
    let expression = element(0);
    if let Value::Error(error) = expression {
        return Some(Pick::Value(Value::Error(error)));
    }

    (1..end)
        .step_by(2)
        .find_map(|case| match compare_values(&expression, &element(case)) {
            Ok(Ordering::Equal) => Some(Pick::Argument(case + 1)),
            Ok(Ordering::Less | Ordering::Greater) => None,
            Err(error) => Some(Pick::Value(Value::Error(error))),
        })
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
        let first_array = kind.first_array(arguments, pass.shapes(self.name_scope(sheet)));
        let mut element = |index: usize| self.eval_ast(&arguments[index], sheet, pass, depth + 1);
        let picked = match first_array {
            Some(array) => match kind.decided_before(array, &mut element) {
                Some(decided) => decided,
                None => {
                    // The conditions of an IFS that were FALSE are done with,
                    // their results too; a SWITCH keeps the size of all.
                    let rest = if matches!(kind, Branching::Ifs) {
                        &arguments[array..]
                    } else {
                        arguments
                    };
                    let lifted = LiftedCall {
                        kind,
                        args: rest,
                        sheet,
                        depth,
                    };
                    return self.eval_lifted_branches(lifted, pass);
                }
            },
            None => kind.pick(arguments, element),
        };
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

    pub(super) fn branches_bound(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        let Some(kind) = Branching::of(func) else {
            return SizeBound::UNKNOWN;
        };

        match kind.first_array(arguments, Shapes::top(self.name_scope(sheet))) {
            Some(0) => return self.broadcast_bound(arguments, sheet),
            // An argument before the array can decide alone.
            Some(_) => return self.broadcast_bound(arguments, sheet).or_smaller(),
            None => {}
        }

        let returned = arguments
            .iter()
            .enumerate()
            .filter(|(index, _)| kind.returns_argument(*index, arguments.len()))
            .map(|(_, argument)| argument);
        self.broadcast_bound(returned, sheet).or_smaller()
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
#[inline(always)]
pub(super) fn stack_low_at(pass: &EvalPass<'_>, depth: usize) -> bool {
    depth & STACK_CHECK_MASK == 0 && stack_low(pass)
}

/// Whether a LAMBDA call is in progress with too little stack left to go
/// deeper.
#[inline(always)]
pub(super) fn stack_low(pass: &EvalPass<'_>) -> bool {
    super::analysis::stack_low(pass)
}
