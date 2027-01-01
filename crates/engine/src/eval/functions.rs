//! Shared bounded argument accumulation and thin scalar-family dispatch.

use std::borrow::Cow;
use std::cell::RefCell;
use std::mem::MaybeUninit;

use crate::calc::{
    is_left_out_when_empty, is_required_argument, lifted_args, needs_list_values, Ast, Func,
};
use crate::cells::payload_num;
use crate::convert::excel_integer;
use crate::families::{is_resident, Module};
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, FormulaResult, Value, KIND_EMPTY, KIND_NUMBER,
    MAX_FUNCTION_ARGS, RANGE_CELL_LIMIT,
};

use super::argument::{ArgumentList, ValueSource};
use super::read_size::ReadSize;
use super::shape::Extent;
use super::statistics::ArrayValues;
use super::value::{aggregate_number, bool_from_value, number_from_value, text_from_value};
use super::{date, financial, math, near_zero, statistics, text, EvalPass};

const _: () = assert!(
    KIND_EMPTY == 0 && KIND_NUMBER == 1,
    "the column fold tells empty and number kinds apart by their bits"
);

#[derive(Debug)]
pub(super) struct FuncValue {
    pub(super) value: Value,
    pub(super) from_range: bool,
}

impl FuncValue {
    /// An empty argument, not an empty cell: Excel counts it in a list.
    pub(super) const fn is_empty_argument(&self) -> bool {
        !self.from_range && matches!(self.value, Value::Blank)
    }
}

#[derive(Clone, Copy, Debug)]
struct FuncArg {
    end: u32,
    rows: u32,
    columns: u32,
    missing: bool,
}

/// Most emptied argument lists kept: one for each call nested in the call
/// being evaluated, as deep as formulas usually nest.
const KEPT_ARGUMENT_LISTS: usize = 8;
/// Largest argument list kept, in values: a call that read a range frees its
/// list instead of holding the range's memory.
const KEPT_ARGUMENT_CAPACITY: usize = 64;

thread_local! {
    /// Emptied argument lists of finished calls, which the next calls fill
    /// again, so a function call allocates no list of its own: a
    /// conditional-format window evaluates its formulas cell by cell, and
    /// its calls allocate none after the first cell. Kept between
    /// evaluations, as the parser keeps its argument stack.
    static ARGUMENT_LISTS: RefCell<Vec<Vec<FuncValue>>> = const { RefCell::new(Vec::new()) };
}

fn take_argument_list() -> Vec<FuncValue> {
    ARGUMENT_LISTS.with_borrow_mut(Vec::pop).unwrap_or_default()
}

fn keep_argument_list(mut values: Vec<FuncValue>) {
    if values.capacity() > KEPT_ARGUMENT_CAPACITY {
        return;
    }
    values.clear();
    ARGUMENT_LISTS.with_borrow_mut(|lists| {
        if lists.len() < KEPT_ARGUMENT_LISTS {
            lists.push(values);
        }
    });
}

#[derive(Debug)]
pub(super) struct FuncAccumulator {
    values: Vec<FuncValue>,
    args: [MaybeUninit<FuncArg>; MAX_FUNCTION_ARGS],
    arg_count: usize,
    keeps_errors: bool,
    array_values: ArrayValues,
    read_size: ReadSize,
}

impl Default for FuncAccumulator {
    fn default() -> Self {
        Self::new(false, ArrayValues::LikeCells, ReadSize::Stored, Vec::new())
    }
}

impl ArgumentList for FuncAccumulator {
    fn push_value(&mut self, value: Value, source: ValueSource) -> FormulaResult<()> {
        if let (Value::Error(error), false) = (&value, self.keeps_errors()) {
            return Err(*error);
        }

        match source {
            ValueSource::Typed => self.push_scalar(value),
            ValueSource::Cell => self.push_cell(value),
            ValueSource::Array => self.push_cell(self.array_values.read(value)),
        }
    }

    fn push_area(
        &mut self,
        area: CellRange,
        depth: usize,
        store: &CellStore,
        pass: &mut EvalPass<'_>,
    ) -> FormulaResult<Extent> {
        store.eval_range_values(area, pass, depth, self)
    }
}

impl FuncAccumulator {
    const fn new(
        keeps_errors: bool,
        array_values: ArrayValues,
        read_size: ReadSize,
        values: Vec<FuncValue>,
    ) -> Self {
        Self {
            values,
            args: [MaybeUninit::uninit(); MAX_FUNCTION_ARGS],
            arg_count: 0,
            keeps_errors,
            array_values,
            read_size,
        }
    }
}

impl FuncAccumulator {
    #[expect(
        unsafe_code,
        reason = "a new accumulator leaves its 255 argument slots (about 4 KB) unwritten; only the slots below arg_count, which are written first, are read"
    )]
    fn arg_metadata(&self, index: usize) -> Option<&FuncArg> {
        if index >= self.arg_count {
            return None;
        }
        // SAFETY: `finish_arg_with_missing` writes each slot before increasing
        // `arg_count`, and no method reads at or beyond that initialized prefix.
        Some(unsafe { self.args.get_unchecked(index).assume_init_ref() })
    }
}

impl FuncAccumulator {
    /// The accumulator for a call of `func`, filling a kept argument list
    /// (`ARGUMENT_LISTS`); [`Self::finish_call`] returns it. COUNT and COUNTA
    /// keep error values to skip or count, and some analysis functions to
    /// choose among; every other call stops at the first error.
    pub(super) fn for_func(func: Func, read_size: ReadSize) -> Self {
        let keeps_errors = matches!(func, Func::Count | Func::CountA)
            || matches!(func, Func::Analysis(id) if super::analysis::keeps_errors(id));

        Self::new(
            keeps_errors,
            ArrayValues::of(func),
            read_size,
            take_argument_list(),
        )
    }

    pub(super) const fn read_size(&self) -> ReadSize {
        self.read_size
    }

    /// Ends the call: its emptied list is kept for the next call. By
    /// reference: the accumulator's argument slots make it 4 KB to move.
    pub(super) fn finish_call(&mut self) {
        keep_argument_list(std::mem::take(&mut self.values));
    }

    /// Whether an error argument or cell is kept as a value, not the result.
    pub(super) const fn keeps_errors(&self) -> bool {
        self.keeps_errors
    }

    pub(super) fn reserve(&mut self, additional: usize) -> Result<(), FormulaError> {
        if self.values.len().saturating_add(additional) > RANGE_CELL_LIMIT as usize {
            return Err(FormulaError::Num);
        }
        self.values
            .try_reserve(additional)
            .map_err(FormulaError::from)
    }

    #[inline(always)]
    pub(super) fn push_scalar(&mut self, value: Value) -> Result<(), FormulaError> {
        self.push(value, false)
    }

    pub(super) fn push_cell(&mut self, value: Value) -> Result<(), FormulaError> {
        self.push(value, true)
    }

    /// `#[inline(always)]`, as are `push_scalar` and `finish_arg_with_missing`:
    /// every argument of every call runs them, and the analysis families'
    /// calls keep wasm-opt from inlining them on its own. Out of line, rows of
    /// the formula gate with many function calls ran 5–7% slower.
    ///
    /// It takes no `try_reserve(1)` per value: the list is capped at
    /// `RANGE_CELL_LIMIT` values and reused across calls, and ranges reserve
    /// their cells through [`Self::reserve`] first. Without that check,
    /// call-heavy rows of the formula gate ran 6–22% faster on the Mac
    /// (`round-many` 0.91 and 0.88, `vlookup-many` 0.83).
    #[inline(always)]
    fn push(&mut self, value: Value, from_range: bool) -> Result<(), FormulaError> {
        if self.values.len() >= RANGE_CELL_LIMIT as usize {
            return Err(FormulaError::Num);
        }
        self.values.push(FuncValue { value, from_range });
        Ok(())
    }

    #[inline(always)]
    pub(super) fn finish_arg_with_missing(
        &mut self,
        rows: usize,
        columns: usize,
        missing: bool,
    ) -> Result<(), FormulaError> {
        if self.arg_count >= MAX_FUNCTION_ARGS || rows == 0 || columns == 0 {
            return Err(FormulaError::Value);
        }
        let cells = rows.checked_mul(columns).ok_or(FormulaError::Num)?;
        let start = self
            .arg_count
            .checked_sub(1)
            .and_then(|index| self.arg_metadata(index))
            .map_or(0, |argument| argument.end as usize);
        if cells != self.values.len().saturating_sub(start) {
            return Err(FormulaError::Value);
        }
        self.args[self.arg_count].write(FuncArg {
            end: u32::try_from(self.values.len())?,
            rows: u32::try_from(rows)?,
            columns: u32::try_from(columns)?,
            missing,
        });
        self.arg_count += 1;
        Ok(())
    }

    pub(super) const fn len(&self) -> usize {
        self.values.len()
    }

    pub(super) const fn arg_count(&self) -> usize {
        self.arg_count
    }

    pub(super) fn entries(&self) -> &[FuncValue] {
        &self.values
    }

    pub(super) fn arg(&self, index: usize) -> Option<&[FuncValue]> {
        let argument = *self.arg_metadata(index)?;
        let start = index
            .checked_sub(1)
            .and_then(|previous| self.arg_metadata(previous))
            .map_or(0, |previous| previous.end as usize);
        Some(&self.values[start..argument.end as usize])
    }

    pub(super) fn arg_shape(&self, index: usize) -> Option<(usize, usize)> {
        self.arg_metadata(index)
            .map(|argument| (argument.rows as usize, argument.columns as usize))
    }

    pub(super) fn arg_missing(&self, index: usize) -> bool {
        self.arg_metadata(index)
            .is_some_and(|argument| argument.missing)
    }

    pub(super) fn arg_value(&self, index: usize) -> Option<&Value> {
        self.arg(index)?.first().map(|entry| &entry.value)
    }

    pub(super) fn entries_from_arg(&self, index: usize) -> &[FuncValue] {
        let start = if index == 0 {
            0
        } else if index <= self.arg_count {
            self.arg_metadata(index - 1)
                .map_or(self.values.len(), |argument| argument.end as usize)
        } else {
            self.values.len()
        };
        &self.values[start..]
    }
}

/// Whether the list function `func` counts the empty value that `argument`
/// gives as 0: `+A1` and `IFERROR(A1,1)` make a value of an empty A1. LET can
/// give an argument left empty, which stays that. SUMPRODUCT and MODE.SNGL
/// refuse both.
#[cold]
pub(super) fn counts_empty_value(func: Func, argument: &Ast) -> bool {
    let is_calculated = matches!(argument, Ast::Pos(..))
        || matches!(argument, Ast::Func(called, ..) if *called != Func::Let);
    is_calculated
        && !matches!(func, Func::SumProduct | Func::ModeSngl)
        && treats_cell_as_reference(func)
}

/// Whether the argument at `index`, written empty as in `=ROUND(2.5,)`, counts
/// as left out. It does in a few functions (`is_left_out_when_empty`) and in
/// those from the Analysis ToolPak, where a required one is `#N/A`. In every
/// other function it is an empty value, which reads as 0, "" or FALSE; the
/// list of a function such as IRR can't be empty and is `#VALUE!`.
#[cold]
#[inline(never)]
pub(super) fn empty_is_left_out(func: Func, index: usize) -> Result<bool, FormulaError> {
    if is_left_out_when_empty(func, index) {
        return Ok(true);
    }

    let arguments = lifted_args(func);
    if !arguments.is_from_tool_pak() {
        let is_list = !arguments.takes(index);
        return if is_list && needs_list_values(func) {
            Err(FormulaError::Value)
        } else {
            Ok(false)
        };
    }

    if is_required_argument(func, index) {
        Err(FormulaError::Na)
    } else {
        Ok(true)
    }
}

/// Whether the argument at `index` refuses TRUE and FALSE. The functions from
/// the Analysis ToolPak do, `EDATE(TRUE,1)` is `#VALUE!`, except where a
/// logical value is a choice (verified in Excel 16.0.20625).
#[cold]
#[inline(never)]
pub(super) fn refuses_logical_value(func: Func, index: usize) -> bool {
    lifted_args(func).refuses_logical(index)
}

#[derive(Clone, Copy)]
struct NumericAggregate {
    count: u64,
    sum: f64,
    min: f64,
    max: f64,
}

/// Out of line: a second direct caller stops the compiler from inlining the
/// 24 KB of [`apply_func_inline`] into the evaluator.
#[inline(never)]
pub(super) fn apply_func(func: Func, values: &FuncAccumulator) -> EvalResult {
    apply_func_inline(func, values)
}

#[inline(always)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the evaluator handles every other function before this call; listing them all would only repeat the registry"
)]
pub(super) fn apply_func_inline(func: Func, values: &FuncAccumulator) -> EvalResult {
    match func {
        Func::Analysis(id) => super::analysis::evaluate_scalar(id, values),
        Func::Count => Value::number(count_numeric(values) as f64),
        Func::CountA => Value::number(
            values
                .entries()
                .iter()
                .filter(|entry| !matches!(entry.value, Value::Blank) || entry.is_empty_argument())
                .count() as f64,
        ),
        Func::Sum => aggregate_numbers(values)
            .map_or_else(Value::Error, |summary| Value::number(summary.sum)),
        Func::Average => aggregate_numbers(values).map_or_else(Value::Error, |summary| {
            if summary.count == 0 {
                Value::Error(FormulaError::DivZero)
            } else {
                Value::number(summary.sum / summary.count as f64)
            }
        }),
        Func::Min => aggregate_numbers(values).map_or_else(Value::Error, |summary| {
            Value::number(if summary.count == 0 { 0.0 } else { summary.min })
        }),
        Func::Max => aggregate_numbers(values).map_or_else(Value::Error, |summary| {
            Value::number(if summary.count == 0 { 0.0 } else { summary.max })
        }),
        Func::True if values.arg_count() == 0 => Value::Bool(true),
        Func::False if values.arg_count() == 0 => Value::Bool(false),
        Func::And | Func::Or | Func::Xor => logical_reduce(func, values),
        Func::Not if values.arg_count() == 1 => {
            match bool_from_value(values.arg_value(0).unwrap_or(&Value::Blank)) {
                Ok(value) => Value::Bool(!value),
                Err(error) => Value::Error(error),
            }
        }
        Func::Na if values.arg_count() == 0 => Value::Error(FormulaError::Na),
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
        | Func::Pi
        | Func::Product
        | Func::SumProduct
        | Func::Exp
        | Func::Ln
        | Func::Log
        | Func::Log10
        | Func::MRound
        | Func::Even
        | Func::Odd
        | Func::Quotient
        | Func::Gcd
        | Func::Lcm
        | Func::IsEven
        | Func::IsOdd
        | Func::CeilingPrecise
        | Func::FloorPrecise
        | Func::IsoCeiling => math_family(func, values),
        Func::Sin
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
        | Func::Radians => {
            if !math_family_resident() {
                return Value::Error(FormulaError::Loading);
            }
            trigonometry_family(func, values)
        }
        Func::Roman | Func::Arabic | Func::Base | Func::Decimal => {
            if !math_family_resident() {
                return Value::Error(FormulaError::Loading);
            }
            numeral_family(func, values)
        }
        Func::Len
        | Func::Left
        | Func::Right
        | Func::Mid
        | Func::Concat
        | Func::Concatenate
        | Func::Upper
        | Func::Lower
        | Func::Trim
        | Func::Text
        | Func::Exact
        | Func::TextJoin
        | Func::Substitute
        | Func::Replace
        | Func::Find
        | Func::Search
        | Func::Value
        | Func::Clean
        | Func::Rept
        | Func::Char
        | Func::Code
        | Func::Unicode
        | Func::UniChar
        | Func::Proper
        | Func::NumberValue => {
            text::apply(func, values).unwrap_or(Value::Error(FormulaError::Value))
        }
        Func::Date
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
        | Func::EDate
        | Func::EOMonth
        | Func::Weekday
        | Func::WeekNum
        | Func::Workday
        | Func::NetworkDays
        | Func::YearFrac
        | Func::Days360 => date::apply(func, values).unwrap_or(Value::Error(FormulaError::Value)),
        Func::Median
        | Func::ModeSngl
        | Func::Large
        | Func::Small
        | Func::RankEq
        | Func::PercentileInc
        | Func::QuartileInc
        | Func::StdevS
        | Func::StdevP
        | Func::VarS
        | Func::VarP
        | Func::GeoMean
        | Func::Correl
        | Func::CovarianceS
        | Func::CovarianceP
        | Func::MaxIfs
        | Func::MinIfs
        | Func::AverageA
        | Func::MaxA
        | Func::MinA
        | Func::StdevA
        | Func::StdevPA
        | Func::VarA
        | Func::VarPA => statistics_family(func, values),
        Func::Pv
        | Func::Fv
        | Func::Pmt
        | Func::Npv
        | Func::Irr
        | Func::Rate
        | Func::Ipmt
        | Func::Ppmt => {
            if !is_resident(Module::Finance) {
                return Value::Error(FormulaError::Loading);
            }
            financial_family(func, values)
        }
        _ => Value::Error(FormulaError::Value),
    }
}

// Out-of-line family handlers; `eval_func_family` in mod.rs explains why they
// exist and why their names end in `_family`.

#[inline(never)]
fn math_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    math::apply(func, values).unwrap_or(Value::Error(FormulaError::Value))
}

/// The module with the code of `func`, `None` when that is in the first one. The
/// calculation asks for the same module where it calls the function.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the code of every other function is in the first module"
)]
pub(super) fn module_of(func: Func) -> Option<Module> {
    match func {
        Func::Analysis(id) => Some(super::analysis::module(id)),
        Func::Pv
        | Func::Fv
        | Func::Pmt
        | Func::Npv
        | Func::Irr
        | Func::Rate
        | Func::Ipmt
        | Func::Ppmt => Some(Module::Finance),
        Func::Clean
        | Func::Rept
        | Func::Char
        | Func::Code
        | Func::Unicode
        | Func::UniChar
        | Func::Proper
        | Func::NumberValue => Some(Module::Text),
        Func::WeekNum | Func::Workday | Func::NetworkDays | Func::YearFrac | Func::Days360 => {
            Some(Module::Dates)
        }
        Func::Sin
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
        | Func::Decimal => Some(Module::Math),
        Func::Filter
        | Func::Sort
        | Func::Unique
        | Func::Sequence
        | Func::Take
        | Func::Drop
        | Func::ChooseCols
        | Func::ChooseRows
        | Func::Transpose
        | Func::TrimRange => Some(Module::Array),
        _ => None,
    }
}

/// Trigonometry and numeral conversion: no measured workload or first load
/// calls them, so `wasm-split` moves them out of the primary module.
#[inline]
fn math_family_resident() -> bool {
    is_resident(Module::Math)
}

#[inline(never)]
fn trigonometry_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    math::trigonometry::apply(func, values)
}

#[inline(never)]
fn numeral_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    math::numerals::apply(func, values)
}

#[inline(never)]
fn statistics_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    statistics::apply(func, values).unwrap_or(Value::Error(FormulaError::Value))
}

#[inline(never)]
fn financial_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    financial::apply(func, values).unwrap_or(Value::Error(FormulaError::Value))
}

/// AND, OR and XOR. Text and empty cells in a reference or an array are
/// skipped, and a call with no logical value left is `#VALUE!`, as the AND,
/// OR and XOR pages on Microsoft Support say. Text written as an argument is
/// skipped too unless it reads as a logical value: `AND(TRUE,"x")` is TRUE
/// and `AND("x")` is `#VALUE!` (verified in Excel 16.0.20625). Every argument
/// is read, so a later error is reported even after a FALSE.
/// `#[inline(always)]` for the reason on `FuncAccumulator::push`: the
/// analysis families' `apply_func` is its second caller.
#[inline(always)]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
)]
fn logical_reduce(func: Func, values: &FuncAccumulator) -> Value {
    let mut seen = false;
    let mut all = true;
    let mut any = false;
    let mut parity = false;
    for entry in values.entries() {
        let flag = match (&entry.value, entry.from_range) {
            (Value::Text(_) | Value::Blank, true) => continue,
            (written, _) => match bool_from_value(written) {
                Ok(flag) => flag,
                Err(_) if matches!(written, Value::Text(_)) => continue,
                Err(error) => return Value::Error(error),
            },
        };
        seen = true;
        all &= flag;
        any |= flag;
        parity ^= flag;
    }
    if !seen {
        return Value::Error(FormulaError::Value);
    }
    Value::Bool(match func {
        Func::And => all,
        Func::Or => any,
        _ => parity,
    })
}

fn aggregate_numbers(values: &FuncAccumulator) -> Result<NumericAggregate, FormulaError> {
    let mut out = NumericAggregate {
        count: 0,
        sum: 0.0,
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
    };
    let mut last = 0.0;
    for entry in values.entries() {
        if let Some(value) = aggregate_number(&entry.value, entry.from_range)? {
            out.count += 1;
            out.sum += value;
            last = value;
            out.min = out.min.min(value);
            out.max = out.max.max(value);
        }
    }
    if out.sum.is_finite() {
        out.sum = near_zero::total(out.sum, last);
        Ok(out)
    } else {
        Err(FormulaError::Num)
    }
}

/// The reductions whose result is one running fold over their values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReductionKind {
    Sum,
    Average,
    Minimum,
    Maximum,
    Count,
    CountA,
}

/// `sum` with `number` added `times` times, rounded as one addition after the
/// other rounds. Whole numbers are added in one step, as far as they are exact.
pub(super) fn repeated_sum(sum: f64, number: f64, times: usize) -> f64 {
    const EXACT: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;
    if number == 0.0 {
        return sum;
    }

    let together = number * times as f64;
    let total = sum + together;
    let is_whole = sum.fract() == 0.0 && number.fract() == 0.0;
    if is_whole && sum.abs().max(together.abs()).max(total.abs()) <= EXACT {
        return total;
    }

    (0..times).fold(sum, |added, _| added + number)
}

/// How many cells of a column are folded before the kinds are checked.
const FOLD_BLOCK: usize = 1_024;

/// A running fold for [`ReductionKind`], fed one value at a time. It mirrors
/// the accumulator path's error order and empty-input results, so a streamed
/// range and a materialized one answer the same. It keeps no values, so it
/// has no cell limit: like Excel, `SUM(A:Z)` reads a full-height sheet.
#[derive(Clone, Copy)]
pub(super) struct ReductionFold {
    kind: ReductionKind,
    count: u64,
    sum: f64,
    /// The number added last, which [`near_zero::total`] asks for.
    last: f64,
    min: f64,
    max: f64,
}

impl ReductionFold {
    /// The fold for `func`, or `None` when the function needs its values.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
    )]
    pub(super) const fn new(func: Func) -> Option<Self> {
        let kind = match func {
            Func::Sum => ReductionKind::Sum,
            Func::Average => ReductionKind::Average,
            Func::Min => ReductionKind::Minimum,
            Func::Max => ReductionKind::Maximum,
            Func::Count => ReductionKind::Count,
            Func::CountA => ReductionKind::CountA,
            _ => return None,
        };
        Some(Self {
            kind,
            count: 0,
            sum: 0.0,
            last: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        })
    }

    /// Whether an error in a range is a value to count, not the result: COUNT
    /// skips errors and COUNTA counts them, as their Microsoft Support pages
    /// say. Every other reduction returns the first error it reads.
    pub(super) const fn counts_errors(&self) -> bool {
        matches!(self.kind, ReductionKind::Count | ReductionKind::CountA)
    }

    /// COUNTA counts an array's empty values, too, and leaves out only empty cells.
    pub(super) const fn counts_every_value(&self) -> bool {
        matches!(self.kind, ReductionKind::CountA)
    }

    #[inline(never)]
    pub(super) fn push(&mut self, value: &Value) -> Result<(), FormulaError> {
        match self.kind {
            ReductionKind::Count => {
                if matches!(value, Value::Number(number) if number.is_finite()) {
                    self.count += 1;
                }
            }
            ReductionKind::CountA => {
                if !matches!(value, Value::Blank) {
                    self.count += 1;
                }
            }
            ReductionKind::Sum
            | ReductionKind::Average
            | ReductionKind::Minimum
            | ReductionKind::Maximum => {
                if let Some(number) = aggregate_number(value, true)? {
                    self.count += 1;
                    self.sum += number;
                    self.last = number;
                    self.min = self.min.min(number);
                    self.max = self.max.max(number);
                }
            }
        }
        Ok(())
    }

    /// [`Self::push`] for a finite number, without building a value.
    #[inline]
    pub(super) fn push_number(&mut self, number: f64) {
        match self.kind {
            ReductionKind::Count | ReductionKind::CountA => self.count += 1,
            ReductionKind::Sum
            | ReductionKind::Average
            | ReductionKind::Minimum
            | ReductionKind::Maximum => {
                self.count += 1;
                self.sum += number;
                self.last = number;
                self.min = self.min.min(number);
                self.max = self.max.max(number);
            }
        }
    }

    /// [`Self::push`] for the same value `times` times.
    pub(super) fn push_repeated(
        &mut self,
        value: &Value,
        times: usize,
    ) -> Result<(), FormulaError> {
        let before = self.count;
        self.push(value)?;
        let counted = self.count - before;
        self.count = before + counted * times as u64;
        if let (Value::Number(number), 1) = (value, counted) {
            self.sum = repeated_sum(self.sum, *number, times - 1);
        }
        Ok(())
    }

    /// Folds a column of numbers and empty cells in row order, as
    /// [`Self::push_number`] would cell by cell. Returns `None`, having folded
    /// nothing, when a cell holds anything else; the caller then reads it cell
    /// by cell.
    pub(super) fn push_number_column(
        &mut self,
        kinds: &[u8],
        payloads: &[u64],
    ) -> Option<Result<(), FormulaError>> {
        // In blocks, so that a formula at the top of a long column costs each of its
        // readers one block, and not the whole column.
        let before = *self;
        for (kinds, payloads) in kinds.chunks(FOLD_BLOCK).zip(payloads.chunks(FOLD_BLOCK)) {
            match self.fold_number_column(kinds, payloads) {
                Some(Ok(())) => {}
                Some(Err(error)) => return Some(Err(error)),
                None => {
                    *self = before;
                    return None;
                }
            }
        }
        let last_number = kinds.iter().rposition(|&kind| kind == KIND_NUMBER);
        if let Some(&payload) = last_number.and_then(|last| payloads.get(last)) {
            self.last = payload_num(payload);
        }
        Some(Ok(()))
    }

    /// The loops of [`Self::push_number_column`] for one block, an empty cell adding
    /// nothing. The running sum stays one accumulator, so it adds in the same
    /// order and rounds the same. Out of line, so that nothing its caller
    /// still needs takes a register from the loops.
    ///
    /// The block is read once, with one loop per reduction that keeps only
    /// what its result needs. A cell of another kind or a non-finite number is
    /// noted in a flag, not by leaving the loop, and nothing is kept until the
    /// whole block has been read. JavaScriptCore on Apple Silicon runs a
    /// separate pass over the kinds, a branch out of the loop, or a `min` and
    /// `max` per cell markedly slower than this shape.
    #[expect(
        clippy::excessive_nesting,
        reason = "the loops stay in place, one per reduction: #562 measured this shape 2.9x \
                  faster than one shared loop on Apple Silicon's JavaScriptCore (a SUM over a \
                  100,000-row column)"
    )]
    #[inline(never)]
    fn fold_number_column(
        &mut self,
        kinds: &[u8],
        payloads: &[u64],
    ) -> Option<Result<(), FormulaError>> {
        let mut count = self.count;
        let mut sum = self.sum;
        let mut min = self.min;
        let mut max = self.max;
        // Only empty (0) and number (1) kinds leave no other bit set.
        let mut any_kind = 0u8;
        let mut non_finite = false;
        match self.kind {
            ReductionKind::Count | ReductionKind::CountA => {
                for (&kind, &payload) in kinds.iter().zip(payloads) {
                    any_kind |= kind;
                    let is_number = kind == KIND_NUMBER;
                    non_finite |= is_number & !payload_num(payload).is_finite();
                    count += u64::from(is_number);
                }
            }
            ReductionKind::Sum | ReductionKind::Average => {
                for (&kind, &payload) in kinds.iter().zip(payloads) {
                    any_kind |= kind;
                    let is_number = kind == KIND_NUMBER;
                    // An empty cell adds zero, which leaves the sum as it is.
                    let number = if is_number { payload_num(payload) } else { 0.0 };
                    non_finite |= !number.is_finite();
                    count += u64::from(is_number);
                    sum += number;
                }
            }
            ReductionKind::Minimum | ReductionKind::Maximum => {
                for (&kind, &payload) in kinds.iter().zip(payloads) {
                    any_kind |= kind;
                    if kind != KIND_NUMBER {
                        continue;
                    }

                    let number = payload_num(payload);
                    non_finite |= !number.is_finite();
                    count += 1;
                    // The result checks the sum even for a minimum or maximum.
                    sum += number;
                    min = min.min(number);
                    max = max.max(number);
                }
            }
        }
        if any_kind & !KIND_NUMBER != 0 {
            return None;
        }
        if non_finite {
            return Some(Err(FormulaError::Num));
        }

        self.count = count;
        self.sum = sum;
        self.min = min;
        self.max = max;
        Some(Ok(()))
    }

    /// The single result, with the accumulator path's checks.
    pub(super) fn finish(self) -> EvalResult {
        match self.kind {
            ReductionKind::Count | ReductionKind::CountA => Value::number(self.count as f64),
            // The accumulator path rejects a non-finite running sum for every
            // reduction, before it looks at the chosen op.
            _ if !self.sum.is_finite() => Value::Error(FormulaError::Num),
            ReductionKind::Sum => Value::number(near_zero::total(self.sum, self.last)),
            ReductionKind::Average => {
                if self.count == 0 {
                    Value::Error(FormulaError::DivZero)
                } else {
                    Value::number(near_zero::total(self.sum, self.last) / self.count as f64)
                }
            }
            ReductionKind::Minimum => Value::number(if self.count == 0 { 0.0 } else { self.min }),
            ReductionKind::Maximum => Value::number(if self.count == 0 { 0.0 } else { self.max }),
        }
    }
}

/// COUNT: the values SUM would add. `COUNT("5",TRUE)` is 2, while text and
/// logical values in cells and arrays don't count.
fn count_numeric(values: &FuncAccumulator) -> u64 {
    values
        .entries()
        .iter()
        .filter(|entry| {
            matches!(
                aggregate_number(&entry.value, entry.from_range),
                Ok(Some(_))
            )
        })
        .count() as u64
}

/// `#NUM!` unless `is_valid`: Excel's error for an argument outside a
/// function's domain. `#[inline(always)]`: the analysis families call it, and
/// out of line each call would cross into the primary module.
#[inline(always)]
pub(super) const fn ensure(is_valid: bool) -> Result<(), FormulaError> {
    if is_valid {
        Ok(())
    } else {
        Err(FormulaError::Num)
    }
}

pub(super) fn require_arity(
    values: &FuncAccumulator,
    minimum: usize,
    maximum: usize,
) -> Result<(), FormulaError> {
    if (minimum..=maximum).contains(&values.arg_count()) {
        Ok(())
    } else {
        Err(FormulaError::Value)
    }
}

pub(super) fn number_arg(
    values: &FuncAccumulator,
    index: usize,
    default: Option<f64>,
) -> Result<f64, FormulaError> {
    number_arg_inline(values, index, default)
}

// The `_inline` forms are for the function families: `wasm-split` places a
// family in its own module, where a call into the primary module is a
// cross-module call that the browser cannot inline. Families coerce every
// argument through these, so each family gets its own copy.

/// [`number_arg`], inlined into its caller.
#[inline(always)]
pub(super) fn number_arg_inline(
    values: &FuncAccumulator,
    index: usize,
    default: Option<f64>,
) -> Result<f64, FormulaError> {
    if values.arg_missing(index) {
        return default.ok_or(FormulaError::Value);
    }
    match values.arg_value(index) {
        Some(value) => number_from_value(value),
        None => default.ok_or(FormulaError::Value),
    }
}

pub(super) fn integer_arg(
    values: &FuncAccumulator,
    index: usize,
    default: Option<i64>,
) -> Result<i64, FormulaError> {
    integer_arg_inline(values, index, default)
}

/// [`integer_arg`], inlined into its caller.
#[inline(always)]
pub(super) fn integer_arg_inline(
    values: &FuncAccumulator,
    index: usize,
    default: Option<i64>,
) -> Result<i64, FormulaError> {
    if values.arg_missing(index) {
        return default.ok_or(FormulaError::Value);
    }
    let number = match values.arg_value(index) {
        Some(value) => number_from_value(value)?,
        None => return default.ok_or(FormulaError::Value),
    };
    excel_integer(number)
}

pub(super) fn bool_arg(
    values: &FuncAccumulator,
    index: usize,
    default: Option<bool>,
) -> Result<bool, FormulaError> {
    bool_arg_inline(values, index, default)
}

/// [`bool_arg`], inlined into its caller.
#[inline(always)]
pub(super) fn bool_arg_inline(
    values: &FuncAccumulator,
    index: usize,
    default: Option<bool>,
) -> Result<bool, FormulaError> {
    if values.arg_missing(index) {
        return default.ok_or(FormulaError::Value);
    }
    match values.arg_value(index) {
        Some(value) => bool_from_value(value),
        None => default.ok_or(FormulaError::Value),
    }
}

pub(super) fn text_arg<'a>(
    values: &'a FuncAccumulator,
    index: usize,
    default: Option<&'a str>,
) -> Result<Cow<'a, str>, FormulaError> {
    if values.arg_missing(index) {
        return default.map(Cow::Borrowed).ok_or(FormulaError::Value);
    }
    match values.arg_value(index) {
        Some(value) => text_from_value(value),
        None => default.map(Cow::Borrowed).ok_or(FormulaError::Value),
    }
}

pub(super) fn numeric_entries<'a>(
    entries: impl IntoIterator<Item = &'a FuncValue>,
) -> Result<Vec<f64>, FormulaError> {
    let items = entries.into_iter();
    let mut numbers = Vec::new();
    let (_, upper_bound) = items.size_hint();
    if let Some(upper) = upper_bound {
        numbers.try_reserve(upper)?;
    }
    for entry in items {
        if let Some(number) = aggregate_number(&entry.value, entry.from_range)? {
            numbers.push(number);
        }
    }
    Ok(numbers)
}

/// Whether `func` reads a one-cell argument as a reference, as Excel does
/// for a function whose argument takes a range: text and logical values in
/// the cell follow the function's rule for ranges, not for typed values.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every other function reads the cell's value; listing them all would only repeat the registry"
)]
pub(super) fn treats_cell_as_reference(func: Func) -> bool {
    match func {
        Func::Sum
        | Func::Average
        | Func::Min
        | Func::Max
        | Func::Count
        | Func::CountA
        | Func::Product
        | Func::SumProduct
        | Func::And
        | Func::Or
        | Func::Xor
        | Func::Median
        | Func::ModeSngl
        | Func::Large
        | Func::Small
        | Func::RankEq
        | Func::PercentileInc
        | Func::QuartileInc
        | Func::StdevS
        | Func::StdevP
        | Func::VarS
        | Func::VarP
        | Func::GeoMean
        | Func::CountBlank
        | Func::Npv
        | Func::Irr
        | Func::AverageA
        | Func::MaxA
        | Func::MinA
        | Func::StdevA
        | Func::StdevPA
        | Func::VarA
        | Func::VarPA => true,
        Func::Analysis(id) => super::analysis::treats_cell_as_reference(id),
        _ => false,
    }
}
