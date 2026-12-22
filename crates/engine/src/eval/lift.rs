//! Functions that take one value, called with an array or a range.
//!
//! Excel runs such a function once for each element and returns an array of
//! the same shape. [`value_args`] declares, for each function, the arguments
//! that take one value; a call is lifted when one of them is an array. The
//! lifted arguments broadcast as the operators and the branch functions do: a
//! single row repeats down, a single column across, a 1×1 array is one value,
//! and an element outside a smaller argument is #N/A. Each element runs the
//! function's own scalar path, with that element's values in place of the
//! lifted arguments, so every family keeps its coercion and error rules. An
//! argument that takes a range (SUM's, COUNTIF's range, a lookup table) is
//! never lifted and reaches each element's call as written.
//!
//! The functions that came from the Analysis ToolPak (EDATE, MROUND, the
//! engineering, complex-number and security functions) lift an array but
//! refuse a reference to more than one cell: `EDATE(C1:C2,1)` is one
//! `#VALUE!`, inside SUM too, while `EDATE(+C1:C2,1)` and `EDATE({1;2},1)` run
//! once for each element and `EDATE(C1,1)` reads the cell (verified in Excel
//! 16.0.20625). Their [`ValueArgs`] say so with
//! [`ValueArgs::refusing_ranges`].

use std::rc::Rc;

use crate::calc::{ArrayLiteral, Ast, Func};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, FormulaError, FormulaResult, Value};

use super::array::{ast_produces_array, Shapes};
use super::index::index_selects_whole_axis;
use super::matrix::{add_text_bytes, range_from_ast, EvalMatrix};
use super::operators::Operand;
use super::shape::ArrayShape;
use super::{EvalAt, EvalPass, FORMULA_RECURSION_LIMIT};

/// The bit of [`ValueArgs`] that stands for its argument and every later one.
const LAST_ARGUMENT_BIT: usize = u8::BITS as usize - 1;

/// The arguments of a function that take one value: bit `i` of `positions`
/// for argument `i`, and the highest bit for that argument and every later
/// one. `refuses_ranges` marks an Analysis ToolPak function, whose value
/// arguments refuse a reference to more than one cell.
#[derive(Clone, Copy)]
pub(crate) struct ValueArgs {
    positions: u8,
    refuses_ranges: bool,
}

impl ValueArgs {
    /// No argument: the function is never lifted.
    pub(super) const NONE: Self = Self::of(0);
    /// Every argument, however many the call has.
    pub(super) const ALL: Self = Self::of(u8::MAX);

    const fn of(positions: u8) -> Self {
        Self {
            positions,
            refuses_ranges: false,
        }
    }

    /// The arguments at `positions`, each below [`LAST_ARGUMENT_BIT`].
    pub(super) const fn at(positions: &[usize]) -> Self {
        let mut bits = 0;
        let mut next = 0;
        while next < positions.len() {
            bits |= 1 << positions[next];
            next += 1;
        }
        Self::of(bits)
    }

    /// The same arguments but the one at `index`, which is below
    /// [`LAST_ARGUMENT_BIT`].
    #[cfg(feature = "analysis")]
    pub(super) const fn without(self, index: usize) -> Self {
        Self {
            positions: self.positions & !(1 << index),
            refuses_ranges: self.refuses_ranges,
        }
    }

    /// The same arguments for an Analysis ToolPak function: a reference to
    /// more than one cell in one of them makes the call `#VALUE!`.
    pub(super) const fn refusing_ranges(self) -> Self {
        Self {
            positions: self.positions,
            refuses_ranges: true,
        }
    }

    pub(super) const fn is_none(self) -> bool {
        self.positions == 0
    }

    /// Whether the argument at `index` takes one value.
    pub(crate) const fn takes(self, index: usize) -> bool {
        let bit = if index < LAST_ARGUMENT_BIT {
            index
        } else {
            LAST_ARGUMENT_BIT
        };
        self.positions & (1 << bit) != 0
    }
}

/// WORKDAY and NETWORKDAYS: the two dates or the date and the day count;
/// the holidays are a range. Both came from the Analysis ToolPak.
const DAYS_ARGS: ValueArgs = ValueArgs::at(&[0, 1]).refusing_ranges();
/// The core functions that came from the Analysis ToolPak, each of whose
/// arguments takes one value.
const TOOLPAK_ARGS: ValueArgs = ValueArgs::ALL.refusing_ranges();
/// The first argument only: NPV's rate, SUBTOTAL's function number and the
/// value XLOOKUP looks up.
const FIRST_ARG: ValueArgs = ValueArgs::at(&[0]);
/// RANK.EQ: the number and the order; the list is a range.
const RANK_ARGS: ValueArgs = ValueArgs::at(&[0, 2]);
/// LARGE, SMALL, PERCENTILE.INC and QUARTILE.INC take `k` after the data;
/// COUNTIF, SUMIF and AVERAGEIF take the criteria after the range.
const AFTER_RANGE_ARGS: ValueArgs = ValueArgs::at(&[1]);
/// MATCH: the lookup value and the match type.
const MATCH_ARGS: ValueArgs = ValueArgs::at(&[0, 2]);
/// LOOKUP: the lookup value; the vectors are ranges or arrays.
const LOOKUP_VALUE_ARGS: ValueArgs = ValueArgs::at(&[0]);
/// VLOOKUP and HLOOKUP: the lookup value, the column or row number and the
/// match flag; XMATCH: the lookup value and the two modes.
const LOOKUP_ARGS: ValueArgs = ValueArgs::at(&[0, 2, 3]);

/// The arguments of `func` that take one value. A function that is not
/// listed is never lifted: its arguments take ranges or arrays (SUM, CONCAT,
/// INDEX, XLOOKUP's return array), a reference (ISREF, ISFORMULA, CELL), or
/// the value as a whole (TYPE, N, T). TODAY, NOW and RAND take no argument.
/// ADDRESS and HYPERLINK take values only, so `ADDRESS(A1:A2,2)` gives one
/// address for each row. SEQUENCE lifts too, and each element keeps only
/// the top-left value of its own sequence, as Excel gives 1 for
/// `SEQUENCE(5,,{1})`. NPV's rate, SUBTOTAL's function number, XLOOKUP's
/// lookup value and RANK.EQ's number lift beside their ranges (verified in
/// Excel 16.0.20625). Each analysis family declares its own functions.
#[cfg_attr(
    not(feature = "analysis"),
    expect(
        clippy::missing_const_for_fn,
        reason = "the full engine's arm calls a family's declaration through a function pointer, which a const fn cannot"
    )
)]
pub(crate) fn value_args(func: Func) -> ValueArgs {
    match func {
        #[cfg(feature = "analysis")]
        Func::Analysis(id) => (super::analysis::family(id).value_args)(id),
        Func::Workday | Func::NetworkDays => DAYS_ARGS,
        Func::MRound
        | Func::Quotient
        | Func::IsEven
        | Func::IsOdd
        | Func::EDate
        | Func::EOMonth
        | Func::WeekNum
        | Func::YearFrac
        | Func::RandBetween => TOOLPAK_ARGS,
        Func::Npv | Func::Subtotal | Func::XLookup => FIRST_ARG,
        Func::RankEq => RANK_ARGS,
        Func::Large
        | Func::Small
        | Func::PercentileInc
        | Func::QuartileInc
        | Func::CountIf
        | Func::SumIf
        | Func::AverageIf => AFTER_RANGE_ARGS,
        Func::Match => MATCH_ARGS,
        Func::Lookup => LOOKUP_VALUE_ARGS,
        Func::VLookup | Func::HLookup | Func::XMatch => LOOKUP_ARGS,
        Func::Address | Func::Hyperlink | Func::Sequence => ValueArgs::ALL,
        _ if is_math_of_values(func) || is_text_date_or_test_of_values(func) => ValueArgs::ALL,
        _ => ValueArgs::NONE,
    }
}

/// The math, trigonometry and numeral functions, whose every argument takes
/// one value.
const fn is_math_of_values(func: Func) -> bool {
    matches!(
        func,
        Func::Abs
            | Func::Sqrt
            | Func::Round
            | Func::RoundUp
            | Func::RoundDown
            | Func::Mod
            | Func::Power
            | Func::Floor
            | Func::Ceiling
            | Func::Int
            | Func::Trunc
            | Func::Sign
            | Func::Exp
            | Func::Ln
            | Func::Log
            | Func::Log10
            | Func::Even
            | Func::Odd
            | Func::CeilingPrecise
            | Func::FloorPrecise
            | Func::IsoCeiling
            | Func::Sin
            | Func::Cos
            | Func::Tan
            | Func::Cot
            | Func::Csc
            | Func::Sec
            | Func::Asin
            | Func::Acos
            | Func::Atan
            | Func::Atan2
            | Func::Acot
            | Func::Sinh
            | Func::Cosh
            | Func::Tanh
            | Func::Coth
            | Func::Csch
            | Func::Sech
            | Func::Asinh
            | Func::Acosh
            | Func::Atanh
            | Func::Acoth
            | Func::Degrees
            | Func::Radians
            | Func::Roman
            | Func::Arabic
            | Func::Base
            | Func::Decimal
    )
}

/// The text, date, logical, information and financial functions whose
/// every argument takes one value.
const fn is_text_date_or_test_of_values(func: Func) -> bool {
    matches!(
        func,
        Func::Not
            | Func::IsBlank
            | Func::IsNumber
            | Func::IsText
            | Func::IsLogical
            | Func::IsError
            | Func::IsErr
            | Func::IsNa
            | Func::IsNonText
            | Func::ErrorType
            | Func::Len
            | Func::Left
            | Func::Right
            | Func::Mid
            | Func::Upper
            | Func::Lower
            | Func::Trim
            | Func::Text
            | Func::Exact
            | Func::Substitute
            | Func::Replace
            | Func::Find
            | Func::Search
            | Func::Value
            | Func::Clean
            | Func::Rept
            | Func::Char
            | Func::Code
            | Func::UniChar
            | Func::Unicode
            | Func::Proper
            | Func::NumberValue
            | Func::Date
            | Func::DateValue
            | Func::Day
            | Func::Month
            | Func::Year
            | Func::Time
            | Func::TimeValue
            | Func::Hour
            | Func::Minute
            | Func::Second
            | Func::Days
            | Func::Weekday
            | Func::Days360
            | Func::Pv
            | Func::Fv
            | Func::Pmt
            | Func::Ipmt
            | Func::Ppmt
            | Func::Rate
    )
}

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
    let value_args = value_args(func);
    value_args.takes(first)
        || (!value_args.is_none()
            && arguments
                .iter()
                .enumerate()
                .skip(first + 1)
                .any(|(index, argument)| {
                    value_args.takes(index) && ast_produces_array(argument, shapes)
                }))
}

/// The argument that gives the scalar path `value`. Blank and errors have no
/// literal of their own: a one-cell array holds them, and the scalar path
/// reads its one value.
pub(super) fn literal(value: &Value) -> Ast {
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
        let value_args = value_args(func);
        if self.refuses_a_range(value_args, arguments, EvalAt::new(formula_sheet, 0), pass) {
            return Err(FormulaError::Value);
        }
        let (mut rows, mut columns) = (1, 1);
        for (index, argument) in arguments.iter().enumerate() {
            if value_args.takes(index) {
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
        let value_args = value_args(func);
        if self.refuses_a_range(value_args, arguments, EvalAt::new(sheet, depth), pass) {
            return Err(FormulaError::Value);
        }
        let mut operands = Vec::with_capacity(arguments.len());
        let (mut rows, mut columns, mut operand_bytes) = (1, 1, 0_usize);
        for (index, argument) in arguments.iter().enumerate() {
            let lifted = value_args.takes(index) && !matches!(argument, Ast::Missing);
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

    /// Whether an Analysis ToolPak call gets a reference to more than one
    /// cell in an argument that takes one value, which makes the whole call
    /// `#VALUE!`.
    fn refuses_a_range(
        &self,
        value_args: ValueArgs,
        call_args: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> bool {
        value_args.refuses_ranges
            && call_args.iter().enumerate().any(|(index, argument)| {
                value_args.takes(index) && self.refers_to_several_cells(argument, at.deeper(), pass)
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
            Func::Offset | Func::Indirect | Func::RangeOp | Func::TrimRef(_) => self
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
