//! Functions that take one value, called with an array or a range: Excel runs
//! them once for each element. An argument that takes a range is never lifted.
//! Analysis ToolPak functions lift an array but refuse a range:
//! `EDATE(C1:C2,1)` is one `#VALUE!`, `EDATE(+C1:C2,1)` runs twice.

use std::rc::Rc;

use crate::calc::{Argument, ArrayLiteral, Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::array::{ast_produces_array, Shapes};
use super::index::index_selects_whole_axis;
use super::matrix::{add_text_bytes, range_from_ast, EvalMatrix};
use super::operators::Operand;
use super::reference::is_runtime_reference;
use super::shape::ArrayShape;
use super::{EvalAt, EvalPass, FORMULA_RECURSION_LIMIT};

/// Whether a call of `func` with `args` is lifted: an argument that takes
/// one value is an array. Most calls have no array argument, and this
/// answers them inline in the shape check, from the arguments' own checks
/// and without looking `func` up; the conditional-format rules ask it of
/// every nested call in every visible cell. Each argument is checked once.
#[inline]
pub(super) fn lifts(func: Func, arguments: &[Ast], shapes: Shapes<'_>) -> bool {
    arguments
        .iter()
        .position(|argument| ast_produces_array(argument, shapes))
        .is_some_and(|first| array_at_value_arg(func, arguments, first, shapes))
}

/// Whether an argument of `func` that takes one value is an array, given
/// that the argument at `first` is the first array argument. Out of line,
/// so the common case stays small.
#[inline(never)]
fn array_at_value_arg(func: Func, arguments: &[Ast], first: usize, shapes: Shapes<'_>) -> bool {
    func.argument(first).runs_once_for_each()
        || arguments
            .iter()
            .enumerate()
            .skip(first + 1)
            .any(|(index, argument)| {
                func.argument(index).runs_once_for_each() && ast_produces_array(argument, shapes)
            })
}

/// The argument that gives the scalar path `value`. Blank and errors have no
/// literal of their own: a one-cell array holds them, and the scalar path
/// reads its one value.
fn literal(value: &Value) -> Ast {
    match value {
        Value::Number(number) => Ast::Num(*number),
        Value::Text(text) => Ast::Str(Rc::clone(text)),
        Value::Bool(flag) => Ast::Bool(*flag),
        Value::Blank | Value::Error(_) => Ast::Array(Box::new(ArrayLiteral {
            columns: 1,
            values: Rc::from([value.clone()]),
        })),
    }
}

/// The arguments of the call for the element at `row`, `column`: each lifted
/// argument's element as a literal, every other argument as written. Outside
/// a smaller lifted argument the call gets `#N/A` there, as the operators
/// give, and handles it as it handles any error: GETPIVOTDATA's
/// `"Product",{"A","B","A"}` beside two regions is `#REF!` in the third
/// element (verified in Excel 16.0.20625).
fn element_args(
    arguments: &[Ast],
    operands: &[Option<Operand>],
    row: usize,
    column: usize,
) -> Box<[Ast]> {
    arguments
        .iter()
        .zip(operands)
        .map(|(argument, operand)| match operand {
            Some(lifted) => lifted
                .at(row, column)
                .map_or_else(|| literal(&Value::Error(FormulaError::Na)), literal),
            None => argument.clone(),
        })
        .collect()
}

#[derive(Clone, Copy)]
struct LiftedCall<'a> {
    func: Func,
    args: &'a [Ast],
    sheet: SheetHandle,
    depth: usize,
}

impl CellStore {
    /// A lifted `call` as an array, or `None` when no argument that takes
    /// one value is an array. Out of line, like every `*_family` handler, so
    /// neither the check nor the lifted path adds to the evaluator the array
    /// dispatch is inlined into.
    #[inline(never)]
    pub(super) fn eval_lifted_family(
        &self,
        call: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<Result<EvalMatrix, FormulaError>> {
        let Ast::Func(func, arguments, _) = call else {
            return None;
        };
        if !lifts(*func, arguments, pass.shapes(self.name_scope(sheet))) {
            return None;
        }
        let lifted = LiftedCall {
            func: *func,
            args: arguments,
            sheet,
            depth,
        };
        Some(self.eval_lifted(lifted, pass))
    }

    /// The array shape of a lifted call before evaluation: the largest row
    /// and column count of the arguments that take one value.
    pub(super) fn lifted_shape(
        &self,
        func: Func,
        arguments: &[Ast],
        formula_sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<ArrayShape> {
        if self.refuses_a_range(func, arguments, EvalAt::new(formula_sheet, 0), pass) {
            return Err(FormulaError::Value);
        }
        let (mut rows, mut columns) = (1, 1);
        for (index, argument) in arguments.iter().enumerate() {
            if func.argument(index).runs_once_for_each() {
                let shape = self.argument_shape(argument, formula_sheet, pass)?;
                rows = rows.max(shape.rows);
                columns = columns.max(shape.columns);
            }
        }
        ArrayShape::of(rows, columns)
    }

    /// One argument that takes one value, evaluated once for every element:
    /// its array, or its value. An array that fails as a whole is that error
    /// in every element.
    fn lifted_operand(
        &self,
        argument: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Operand {
        match self.eval_dynamic_array(argument, sheet, pass, depth + 1) {
            Some(Ok(matrix)) => Operand::Array(matrix),
            Some(Err(error)) => Operand::Scalar(Value::Error(error)),
            None => Operand::Scalar(self.eval_ast(argument, sheet, pass, depth + 1)),
        }
    }

    /// The lifted call: the arguments that take one value evaluated once and
    /// broadcast to one shape, and the function run once for each element.
    /// An empty argument stays empty, so each call reads its default.
    fn eval_lifted(
        &self,
        call: LiftedCall<'_>,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalMatrix, FormulaError> {
        let LiftedCall {
            func,
            args: arguments,
            sheet,
            depth,
        } = call;
        if self.refuses_a_range(func, arguments, EvalAt::new(sheet, depth), pass) {
            return Err(FormulaError::Value);
        }
        let mut operands = Vec::with_capacity(arguments.len());
        let (mut rows, mut columns, mut operand_bytes) = (1, 1, 0_usize);
        for (index, argument) in arguments.iter().enumerate() {
            let lifted =
                func.argument(index).runs_once_for_each() && !matches!(argument, Ast::Missing);
            let operand = lifted.then(|| self.lifted_operand(argument, sheet, pass, depth));
            if let Some(evaluated) = &operand {
                let (operand_rows, operand_cols) = evaluated.shape();
                rows = rows.max(operand_rows);
                columns = columns.max(operand_cols);
                operand_bytes = operand_bytes
                    .checked_add(evaluated.bytes())
                    .ok_or(FormulaError::Num)?;
            }
            operands.push(operand);
        }

        let cells = EvalMatrix::validate_shape(rows, columns, 1, operand_bytes)?;
        let mut bytes = operand_bytes + cells * size_of::<Value>();
        let mut values = Vec::with_capacity(cells);
        let positions = (0..rows).flat_map(|row| (0..columns).map(move |column| (row, column)));
        for (row, column) in positions {
            let element = element_args(arguments, &operands, row, column);
            let value = self.eval_ast(&Ast::call(func, element), sheet, pass, depth + 1);
            add_text_bytes(&mut bytes, &value)?;
            values.push(value);
        }
        Ok(EvalMatrix::new(rows, columns, values))
    }

    fn refuses_a_range(
        &self,
        func: Func,
        call_args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> bool {
        call_args.iter().enumerate().any(|(index, argument)| {
            func.argument(index) == Argument::ToolPak
                && self.refers_to_several_cells(argument, at.deeper(), pass)
        })
    }

    /// Whether `argument` evaluates to a reference to more than one cell: a
    /// written, 3-D, named or structured range, a union, a spill reference,
    /// OFFSET or INDIRECT, TRIMRANGE, INDEX of a whole row or column, or such
    /// a reference that IF, CHOOSE or LET returns. A single cell is read as
    /// its value.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other function returns a value, never a reference"
    )]
    fn refers_to_several_cells(&self, argument: &Ast, at: EvalAt, pass: &mut EvalPass<'_>) -> bool {
        if at.depth > FORMULA_RECURSION_LIMIT {
            return false;
        }
        if let Some(range) = range_from_ast(argument, self.name_scope(at.sheet)) {
            return covers_several_cells(range);
        }
        let Ast::Func(func, call_args, _) = argument else {
            return matches!(argument, Ast::SheetRange(..));
        };
        let several = |inner: &Ast, pass: &mut EvalPass<'_>| {
            self.refers_to_several_cells(inner, at.deeper(), pass)
        };
        match func {
            Func::Union | Func::AnchorArray => true,
            _ if is_runtime_reference(*func) => self
                .runtime_range(*func, call_args, at.deeper(), pass)
                .is_ok_and(covers_several_cells),
            Func::Index => index_selects_whole_axis(call_args),
            Func::TrimRange => call_args.first().is_some_and(|inner| several(inner, pass)),
            Func::Let => call_args.last().is_some_and(|body| several(body, pass)),
            Func::If | Func::Choose => call_args.iter().skip(1).any(|branch| several(branch, pass)),
            _ => false,
        }
    }
}

const fn covers_several_cells(range: CellRange) -> bool {
    range.row_start != range.row_end || range.col_start != range.col_end
}
