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
use std::ops::Range;

use crate::calc::{Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{FormulaError, FormulaResult, Value};

use super::array::{ast_produces_array, Shapes};
use super::lookup::positive_index;
use super::matrix::{add_text_bytes, EvalMatrix};
use super::operators::Operand;
use super::past_end::rest_of_result;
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

    /// The kind of a call that returns one of its arguments as it is. IFERROR
    /// and IFNA test the value first, and return that.
    fn of_selecting(func: Func, count: usize) -> Option<Self> {
        Self::of(func)
            .filter(|kind| !matches!(kind, Self::IfError | Self::IfNa) && kind.takes(count))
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

/// The part of a lifted call's result to calculate.
struct Area {
    rows: Range<usize>,
    columns: Range<usize>,
}

/// The elements of a lifted call in `area`, row by row: `#N/A` outside an
/// operand with fewer rows or columns. `bytes` counts their texts.
#[inline(never)]
fn lifted_elements(
    kind: Branching,
    arguments: &[Ast],
    operands: &[Operand],
    area: Area,
    bytes: &mut usize,
) -> FormulaResult<Vec<Value>> {
    let element = |row: usize, column: usize, index: usize| {
        operands
            .get(index)
            .and_then(|operand| operand.at(row, column))
            .cloned()
            .unwrap_or(Value::Error(FormulaError::Na))
    };

    let mut values = Vec::with_capacity(area.rows.len() * area.columns.len());
    for row in area.rows {
        for column in area.columns.clone() {
            let value = match kind.pick(arguments, |index| element(row, column, index)) {
                Pick::Argument(index) => element(row, column, index),
                Pick::Value(value) => value,
            };
            add_text_bytes(bytes, &value)?;
            values.push(value);
        }
    }

    Ok(values)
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
        if !crate::families::is_resident(crate::families::Module::Array) {
            return Some(Err(FormulaError::Loading));
        }
        Some(self.eval_branches(call, sheet, pass, depth))
    }

    /// The argument that `argument` stands for: `A1` for `IF(TRUE,A1)`, through
    /// any number of nested calls. `Err` is the value of a call that returns none
    /// of its arguments, and `None` means that `argument` is no such call. For
    /// an argument that gives no array.
    pub(super) fn chosen_argument<'a>(
        &self,
        mut argument: &'a Ast,
        mut at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<Result<&'a Ast, Value>> {
        let mut chosen = None;
        while let Ast::Func(func, arguments, _) = argument {
            let Some(kind) = Branching::of_selecting(*func, arguments.len()) else {
                break;
            };

            match self.picked_argument(kind, arguments, at, pass) {
                Ok(picked) => argument = picked,
                Err(value) => return Some(Err(value)),
            }
            chosen = Some(Ok(argument));
            at = at.deeper();
        }

        chosen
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
        let kind = Branching::of_selecting(func, arguments.len())?;
        if kind.lifts(arguments, pass.shapes(self.name_scope(at.sheet))) {
            return None;
        }

        Some(self.picked_argument(kind, arguments, at, pass))
    }

    #[inline]
    fn picked_argument<'a>(
        &self,
        kind: Branching,
        arguments: &'a [Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<&'a Ast, Value> {
        let picked = kind.pick(arguments, |index| {
            self.eval_ast(&arguments[index], at.sheet, pass, at.depth + 1)
        });

        match picked {
            Pick::Argument(index) => Ok(&arguments[index]),
            Pick::Value(value) => Err(value),
        }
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

    pub(super) fn branches_bound(
        &self,
        func: Func,
        arguments: &[Ast],
        sheet: SheetHandle,
    ) -> SizeBound {
        let Some(kind) = Branching::of(func) else {
            return SizeBound::UNKNOWN;
        };

        if kind.lifts(arguments, Shapes::top(self.name_scope(sheet))) {
            return self.broadcast_bound(arguments, sheet);
        }

        let returned = arguments
            .iter()
            .enumerate()
            .filter(|(index, _)| kind.returns_argument(*index, arguments.len()))
            .map(|(_, argument)| argument);
        self.broadcast_bound(returned, sheet).or_smaller()
    }

    /// One argument of a branching call: an empty argument stays empty, and
    /// any other is its array or its value. An array that fails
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
            return Operand::Scalar(Value::Blank);
        }
        match self.eval_array(argument, sheet, pass, depth + 1) {
            Some(Ok(operand)) => operand,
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
        for argument in arguments {
            // Only a single result stays empty: `=IF({TRUE},)&"x"` is `0x`.
            let operand = if matches!(argument, Ast::Missing) {
                Operand::Scalar(Value::number(0.0))
            } else {
                self.branch_operand(argument, sheet, pass, depth)
            };
            operands.push(operand);
        }
        // A list has no element here, and #N/A shows that the rule read it.
        // IFERROR and IFNA would answer that #N/A.
        let past_end = rest_of_result(&mut operands, &|rest, row, column| {
            let is_answered = matches!(kind, Branching::IfError | Branching::IfNa);
            let has_list = rest.iter().any(|operand| operand.at(row, column).is_none());
            let cell = Area {
                rows: row..row + 1,
                columns: column..column + 1,
            };
            let value = lifted_elements(kind, arguments, rest, cell, &mut 0)
                .ok()?
                .pop()?;
            let reads_list =
                has_list && (is_answered || matches!(value, Value::Error(FormulaError::Na)));
            (!reads_list).then_some(value)
        })?;

        let (mut rows, mut columns, mut operand_bytes) = (1, 1, 0_usize);
        for operand in &operands {
            let (operand_rows, operand_cols) = operand.shape();
            rows = rows.max(operand_rows);
            columns = columns.max(operand_cols);
            operand_bytes = operand_bytes
                .checked_add(operand.bytes())
                .ok_or(FormulaError::Num)?;
        }

        let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;
        let mut bytes = operand_bytes + cells * size_of::<Value>();
        let area = Area {
            rows: 0..rows,
            columns: 0..columns,
        };
        let values = lifted_elements(kind, arguments, &operands, area, &mut bytes)?;

        Ok(EvalMatrix::new(rows, columns, values).with_past_end(past_end))
    }
}

/// `#NUM!` when too little stack is left to go deeper. Inlined, so a family's
/// code asks about its own stack.
#[inline(always)]
pub(super) fn check_stack(pass: &EvalPass<'_>) -> Result<(), FormulaError> {
    if super::analysis::stack_low(pass) {
        Err(FormulaError::Num)
    } else {
        Ok(())
    }
}

/// The evaluator asks how much stack is left at every fourth level: the
/// primary module keeps 128 KiB in reserve, far more than four frames, and
/// asking at every level cost the lambda-call and named-lambda rows 3%.
const STACK_CHECK_MASK: usize = 0b11;

/// Whether a LAMBDA call is in progress with too little stack left to go
/// deeper, for the evaluator at level `depth`, which asks only at every
/// fourth level.
#[inline(always)]
pub(super) fn stack_low_at(pass: &EvalPass<'_>, depth: usize) -> bool {
    depth & STACK_CHECK_MASK == 0 && super::analysis::call_stack_low(pass)
}
