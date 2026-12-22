//! Criteria parsing and conditional aggregation.

use std::cmp::Ordering;
use std::rc::Rc;

use crate::calc::{Ast, CmpOp, Func, SHEET_COLS, SHEET_ROWS};
use crate::cells::RawCells;
use crate::convert::excel_decimal;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, Value, FORMULA_RECURSION_LIMIT, KIND_NUMBER,
};

use super::matrix::{range_from_ast, EvalMatrix};
use super::range_criteria::{CriteriaFold, CriteriaRead};
use super::range_reader::RangeReader;
use super::value::{compare_text_case_insensitive, read_number, NumberBand};
use super::wildcard::Wildcard;
use super::{EvalAt, EvalPass};

/// What a criterion compares a cell with.
#[derive(Debug)]
pub(super) enum Operand {
    Number(NumberBand),
    /// Text without wildcards; empty text also matches an empty cell.
    Text(Rc<str>),
    Pattern(Wildcard),
    Bool(bool),
    Error(FormulaError),
    /// `"="` and `"<>"` alone: only a cell without content is equal to it.
    Nothing,
    /// The text of a custom filter's `=` condition, which a cell equals by the
    /// text it shows, and the value it names, for cells that are no text.
    Shown {
        written: Rc<str>,
        typed: Option<Box<Operand>>,
    },
}

#[derive(Debug)]
pub(crate) struct Criterion {
    op: CmpOp,
    operand: Operand,
}

impl Criterion {
    /// Parses the criterion argument of the `*IF` and `*IFS` functions,
    /// which Excel refuses as long text with `#VALUE!`.
    pub(crate) fn parse_argument(value: Value) -> Result<Self, FormulaError> {
        if matches!(&value, Value::Text(text) if super::text::is_long_text(text)) {
            return Err(FormulaError::Value);
        }
        Self::parse(value)
    }

    /// Parses a criterion, or fails with `#NUM!` when its wildcard pattern
    /// cannot be allocated. An error is a criterion that counts the cells
    /// with that error, except one that only says that the value is not
    /// known yet.
    pub(crate) fn parse(value: Value) -> Result<Self, FormulaError> {
        let operand = match value {
            Value::Text(text) => return Self::parse_text(&text),
            Value::Number(number) => Operand::Number(NumberBand::around(number)),
            Value::Bool(flag) => Operand::Bool(flag),
            // An empty criterion cell is the number 0.
            Value::Blank => Operand::Number(NumberBand::around(0.0)),
            Value::Error(
                error @ (FormulaError::Loading | FormulaError::Busy | FormulaError::Circular),
            ) => return Err(error),
            Value::Error(error) => Operand::Error(error),
        };
        Ok(Self {
            op: CmpOp::Eq,
            operand,
        })
    }

    /// Parses a condition of a custom filter. It is a COUNTIF criterion,
    /// except that `=` compares the text a cell shows: `=10` keeps the text
    /// "10" but not "10.0", `=TRUE` the text "TRUE" too, and `=` alone empty
    /// text as well as empty cells, which `<>` alone hides (Excel 16.0).
    pub(crate) fn parse_filter(text: &str) -> Result<Self, FormulaError> {
        // Filter conditions ignore the spaces around the operand.
        let (op_text, operand) = split_operator(text.trim());
        let written = operand.trim();
        let criterion = Self::of_operand(op_text, written)?;
        let compares_shown_text = match criterion.operand {
            Operand::Nothing => true,
            Operand::Pattern(_) => false,
            _ => criterion.op == CmpOp::Eq,
        };
        if !compares_shown_text {
            return Ok(criterion);
        }
        let typed = match criterion.operand {
            // A date, a percentage or a currency amount is only its text here.
            Operand::Number(_) if excel_decimal(written).is_none() => None,
            typed @ (Operand::Number(_) | Operand::Bool(_) | Operand::Error(_)) => {
                Some(Box::new(typed))
            }
            _ => None,
        };
        Ok(Self {
            op: criterion.op,
            operand: Operand::Shown {
                written: written.into(),
                typed,
            },
        })
    }

    fn parse_text(text: &str) -> Result<Self, FormulaError> {
        let (written_op, written) = split_operator(text);
        Self::of_operand(written_op, written)
    }

    fn of_operand(written_op: Option<CmpOp>, written: &str) -> Result<Self, FormulaError> {
        let op = written_op.unwrap_or(CmpOp::Eq);
        let operand = if written.is_empty() && written_op.is_some() {
            Operand::Nothing
        } else if let Some(typed) = typed_operand(written) {
            typed
        } else if matches!(op, CmpOp::Eq | CmpOp::Ne) {
            let pattern = Wildcard::parse(written)?;
            if pattern.has_wildcards() {
                Operand::Pattern(pattern)
            } else {
                Operand::Text(written.into())
            }
        } else {
            Operand::Text(written.into())
        };
        Ok(Self { op, operand })
    }

    pub(crate) fn matches(&self, candidate: &Value) -> bool {
        match candidate {
            Value::Number(number) => self.matches_number(*number),
            Value::Text(text) => self.matches_text(text),
            Value::Bool(flag) => match self.typed_operand() {
                Operand::Bool(operand) => ordering_matches(flag.cmp(operand), self.op),
                _ => self.matches_other_type(),
            },
            Value::Blank => match &self.operand {
                Operand::Nothing => self.op == CmpOp::Eq,
                Operand::Text(operand)
                | Operand::Shown {
                    written: operand, ..
                } if operand.is_empty() => self.op == CmpOp::Eq,
                _ => self.matches_other_type(),
            },
            Value::Error(error) => match self.typed_operand() {
                Operand::Error(operand) => {
                    let ordering = error.excel_number().cmp(&operand.excel_number());
                    ordering_matches(ordering, self.op)
                }
                _ => self.matches_other_type(),
            },
        }
    }

    /// The operand for a cell that is no text.
    fn typed_operand(&self) -> &Operand {
        match &self.operand {
            Operand::Shown {
                typed: Some(typed), ..
            } => typed,
            other => other,
        }
    }

    /// Values of different types are never equal, so `<>` matches them and
    /// every other operator rejects them.
    fn matches_other_type(&self) -> bool {
        self.op == CmpOp::Ne
    }

    /// The operator and the numbers a finite number cell is compared with, or
    /// `None` when the criterion is no number: then every finite number gets
    /// the same answer, [`Self::matches_number`]'s.
    pub(super) const fn number_comparison(&self) -> Option<(CmpOp, NumberBand)> {
        match self.operand {
            Operand::Number(band) => Some((self.op, band)),
            Operand::Text(_)
            | Operand::Pattern(_)
            | Operand::Bool(_)
            | Operand::Error(_)
            | Operand::Nothing
            | Operand::Shown { .. } => None,
        }
    }

    /// [`Self::matches`] for a finite number cell, without building a `Value`.
    pub(crate) fn matches_number(&self, number: f64) -> bool {
        match self.typed_operand() {
            Operand::Number(band) => ordering_matches(band.compare(number), self.op),
            _ => self.matches_other_type(),
        }
    }

    /// [`Self::matches`] for a text cell, read in place from the string pool.
    pub(crate) fn matches_text(&self, text: &str) -> bool {
        match &self.operand {
            // Only `=` reads a text cell as a number: `<>10` keeps the text
            // "10", and `>9` skips it.
            Operand::Number(band) if self.op == CmpOp::Eq => {
                criteria_number(text).is_some_and(|number| band.compare(number).is_eq())
            }
            Operand::Pattern(pattern) => pattern.matches(text) == (self.op == CmpOp::Eq),
            Operand::Text(operand) => {
                ordering_matches(compare_text_case_insensitive(text, operand), self.op)
            }
            Operand::Shown { written, .. } => {
                let ordering = compare_text_case_insensitive(text.trim(), written);
                ordering_matches(ordering, self.op)
            }
            Operand::Number(_) | Operand::Bool(_) | Operand::Error(_) | Operand::Nothing => {
                self.matches_other_type()
            }
        }
    }

    /// Counts the matches among dense cells given as their raw kinds and
    /// payloads, with the result of [`Self::matches`] on each number. `None`
    /// when a cell is not a number literal or holds a stored infinity or NaN,
    /// which the cell reader reads as `#NUM!`, or when the criterion is not a
    /// plain number: text and wildcard criteria need each cell's value.
    pub(super) fn count_numbers(&self, kinds: &[u8], numbers: &[u64]) -> Option<usize> {
        let (op, NumberBand { low, high }) = self.number_comparison()?;

        // One loop per operator keeps the operator match out of the loop.
        match op {
            CmpOp::Eq => {
                count_numbers_where(kinds, numbers, |number| (number >= low) & (number <= high))
            }
            CmpOp::Ne => {
                count_numbers_where(kinds, numbers, |number| (number < low) | (number > high))
            }
            CmpOp::Lt => count_numbers_where(kinds, numbers, |number| number < low),
            CmpOp::Le => count_numbers_where(kinds, numbers, |number| number <= high),
            CmpOp::Gt => count_numbers_where(kinds, numbers, |number| number > high),
            CmpOp::Ge => count_numbers_where(kinds, numbers, |number| number >= low),
        }
    }
}

/// The operator that criterion text starts with, and the rest. Spaces count:
/// `" abc"` is not equal to "abc" (Excel 16.0).
fn split_operator(raw: &str) -> (Option<CmpOp>, &str) {
    if let Some(rest) = raw.strip_prefix("<>") {
        (Some(CmpOp::Ne), rest)
    } else if let Some(rest) = raw.strip_prefix("<=") {
        (Some(CmpOp::Le), rest)
    } else if let Some(rest) = raw.strip_prefix(">=") {
        (Some(CmpOp::Ge), rest)
    } else if let Some(rest) = raw.strip_prefix('<') {
        (Some(CmpOp::Lt), rest)
    } else if let Some(rest) = raw.strip_prefix('>') {
        (Some(CmpOp::Gt), rest)
    } else if let Some(rest) = raw.strip_prefix('=') {
        (Some(CmpOp::Eq), rest)
    } else {
        (None, raw)
    }
}

/// The logical value, number or error that criterion text names, or `None`
/// when it stays text.
pub(super) fn typed_operand(written: &str) -> Option<Operand> {
    if written.eq_ignore_ascii_case("TRUE") {
        return Some(Operand::Bool(true));
    }
    if written.eq_ignore_ascii_case("FALSE") {
        return Some(Operand::Bool(false));
    }
    if let Some(number) = criteria_number(written) {
        return Some(Operand::Number(NumberBand::around(number)));
    }
    FormulaError::from_sentinel(written).map(Operand::Error)
}

/// The number a criterion or a text cell reads as. Every form of a number
/// has a digit, which most text cells don't, so those skip the reader.
fn criteria_number(text: &str) -> Option<f64> {
    text.bytes()
        .any(|byte| byte.is_ascii_digit() || !byte.is_ascii())
        .then(|| read_number(text))
        .flatten()
}

/// The exponent bits of an `f64`, all set for an infinity or NaN.
const EXPONENT_BITS: u64 = 0x7FF0_0000_0000_0000;
/// The lowest exponent bit.
const EXPONENT_UNIT: u64 = 1 << 52;
const SIGN_BIT: u64 = 1 << 63;

/// One pass over the kinds and payloads. A cell of another kind, or a
/// non-finite number, is noted without leaving the loop and sends the column
/// to the cell reader, which reads the number as `#NUM!`. JavaScriptCore runs
/// this shape faster than a separate pass over the kinds or a finite check in
/// the comparison (see `ReductionFold::push_number_column`).
fn count_numbers_where(
    kinds: &[u8],
    numbers: &[u64],
    matches: impl Fn(f64) -> bool,
) -> Option<usize> {
    let mut other_kinds = 0u8;
    // One more than an all-ones exponent carries into the sign bit, and no
    // other exponent does, so the sign bit of the OR marks a non-finite number.
    let mut exponent_carries = 0u64;
    let mut count = 0usize;
    for (&kind, &bits) in kinds.iter().zip(numbers) {
        other_kinds |= kind ^ KIND_NUMBER;
        exponent_carries |= (bits & EXPONENT_BITS) + EXPONENT_UNIT;
        count += usize::from(matches(f64::from_bits(bits)));
    }
    (other_kinds == 0 && exponent_carries & SIGN_BIT == 0).then_some(count)
}

/// The sum range of SUMIF and AVERAGEIF. Excel reads as many rows and columns
/// as the criteria range has, from the sum range's top-left cell, whatever
/// size the sum range is written with; the sheet edge cuts it short.
pub(crate) fn sum_range_extent(sum: CellRange, rows: u32, columns: u32) -> CellRange {
    let row_end = sum
        .row_start
        .saturating_add(rows.saturating_sub(1))
        .min(SHEET_ROWS - 1);
    let col_end = sum
        .col_start
        .saturating_add(columns.saturating_sub(1))
        .min(SHEET_COLS - 1);
    CellRange::new(sum.sheet, sum.row_start, sum.col_start, row_end, col_end)
}

/// A wildcard lookup key (`XLOOKUP`/`XMATCH` match mode 2, and `MATCH`,
/// `VLOOKUP` and `HLOOKUP` exact match of text with `*`, `?` or `~`), parsed
/// once and matched against many candidates. A key without wildcards matches
/// its literal text, with the same case rule.
pub(super) struct WildcardPattern {
    wildcard: Wildcard,
}

impl WildcardPattern {
    pub(super) fn new(pattern: &str) -> Result<Self, FormulaError> {
        Ok(Self {
            wildcard: Wildcard::parse_lookup(pattern)?,
        })
    }

    pub(super) fn matches_text(&self, text: &str) -> bool {
        self.wildcard.matches(text)
    }
}

fn ordering_matches(ordering: Ordering, op: CmpOp) -> bool {
    match op {
        CmpOp::Eq => ordering == Ordering::Equal,
        CmpOp::Ne => ordering != Ordering::Equal,
        CmpOp::Lt => ordering == Ordering::Less,
        CmpOp::Gt => ordering == Ordering::Greater,
        CmpOp::Le => matches!(ordering, Ordering::Less | Ordering::Equal),
        CmpOp::Ge => matches!(ordering, Ordering::Greater | Ordering::Equal),
    }
}

/// Owns the numeric and error rules for matched rows in the `*IF` family,
/// shared by streamed and materialized ranges.
pub(super) struct IfSum {
    sum: f64,
    count: u64,
}

impl IfSum {
    pub(super) const fn new() -> Self {
        Self { sum: 0.0, count: 0 }
    }

    /// Folds one matched row: a matched error stops the walk, and only
    /// numeric values sum.
    pub(super) fn add(&mut self, value: &Value) -> Result<(), FormulaError> {
        match value {
            Value::Number(number) => {
                self.sum += number;
                self.count += 1;
            }
            Value::Error(error) => return Err(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => {}
        }
        Ok(())
    }

    /// [`Self::add`] for a matched finite number, without building a value.
    #[inline]
    pub(super) fn add_number(&mut self, value: f64) {
        self.sum += value;
        self.count += 1;
    }

    /// The `SUMIF` result, or `AVERAGEIF`'s when `average` is set.
    pub(super) fn finish(self, average: bool) -> Value {
        if average {
            if self.count == 0 {
                Value::Error(FormulaError::DivZero)
            } else {
                Value::number(self.sum / self.count as f64)
            }
        } else {
            Value::number(self.sum)
        }
    }
}

/// Owns the numeric and error rules for matched rows in `MAXIFS`/`MINIFS`,
/// shared by streamed and materialized ranges.
pub(super) struct IfExtreme {
    found: Option<f64>,
    maximum: bool,
}

#[inline]
const fn extreme(maximum: bool, current: f64, number: f64) -> f64 {
    if maximum {
        current.max(number)
    } else {
        current.min(number)
    }
}

impl IfExtreme {
    pub(super) const fn new(maximum: bool) -> Self {
        Self {
            found: None,
            maximum,
        }
    }

    /// Folds one matched row: an error or a non-finite number stops the walk,
    /// and only finite numbers count.
    pub(super) fn add(&mut self, value: &Value) -> Result<(), FormulaError> {
        match value {
            Value::Number(number) if number.is_finite() => {
                let maximum = self.maximum;
                self.found = Some(
                    self.found
                        .map_or(*number, |current| extreme(maximum, current, *number)),
                );
            }
            Value::Number(_) => return Err(FormulaError::Num),
            Value::Error(error) => return Err(*error),
            Value::Text(_) | Value::Bool(_) | Value::Blank => {}
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Value {
        Value::number(self.found.unwrap_or_default())
    }
}

/// `SUMIF`/`SUMIFS`, or `AVERAGEIF`/`AVERAGEIFS` when `average` is set, over
/// the rows of a materialized range whose criteria all match.
pub(super) fn aggregate_if(
    sum_range: &EvalMatrix,
    criteria: &[(&EvalMatrix, &Criterion)],
    average: bool,
) -> Value {
    let mut aggregate = IfSum::new();
    let folded = if let [(range, criterion)] = criteria {
        sum_range
            .values
            .iter()
            .zip(&range.values)
            .filter(|(_, candidate)| criterion.matches(candidate))
            .try_for_each(|(value, _)| aggregate.add(value))
    } else {
        matched_rows(sum_range, criteria).try_for_each(|value| aggregate.add(value))
    };
    match folded {
        Ok(()) => aggregate.finish(average),
        Err(error) => Value::Error(error),
    }
}

/// `MAXIFS`, or `MINIFS` when `maximum` is unset, over a materialized range.
pub(super) fn extreme_if(
    value_range: &EvalMatrix,
    criteria: &[(&EvalMatrix, &Criterion)],
    maximum: bool,
) -> Value {
    let mut aggregate = IfExtreme::new(maximum);
    match matched_rows(value_range, criteria).try_for_each(|value| aggregate.add(value)) {
        Ok(()) => aggregate.finish(),
        Err(error) => Value::Error(error),
    }
}

/// The cells of `aggregated` whose row matches every criterion.
fn matched_rows<'a>(
    aggregated: &'a EvalMatrix,
    criteria: &'a [(&EvalMatrix, &Criterion)],
) -> impl Iterator<Item = &'a Value> {
    aggregated
        .values
        .iter()
        .enumerate()
        .filter_map(|(index, cell)| {
            criteria
                .iter()
                .all(|(range, criterion)| criterion.matches(&range.values[index]))
                .then_some(cell)
        })
}

impl CellStore {
    fn eval_criterion(
        &self,
        ast: &Ast,
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Result<Criterion, FormulaError> {
        Criterion::parse_argument(self.eval_ast(ast, sheet, pass, depth + 1))
    }

    /// Walks the criteria functions over their ranges instead of
    /// materializing them. `None` keeps the materialized path, which also
    /// handles computed arguments, missing arguments and dynamic arrays.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
    )]
    fn streamed_criteria(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        match func {
            Func::CountIf => self.streamed_count_if(arguments, sheet, pass, depth),
            Func::CountIfs => self.streamed_count_ifs(arguments, sheet, pass, depth),
            Func::SumIf | Func::AverageIf => self.streamed_sum_if(func, arguments, at, pass),
            Func::SumIfs | Func::AverageIfs | Func::MaxIfs | Func::MinIfs => {
                self.streamed_sum_ifs_or_extreme(func, arguments, at, pass)
            }
            _ => None,
        }
    }

    fn streamed_count_if(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<EvalResult> {
        if arguments.len() != 2 {
            return None;
        }
        let range = range_from_ast(&arguments[0], self.name_scope(sheet))?;
        let reader_depth = depth + 1;
        let reader = match RangeReader::new(self, range, reader_depth) {
            Ok(reader) => reader,
            Err(error) => return Some(Value::Error(error)),
        };
        let criterion = match self.eval_criterion(&arguments[1], sheet, pass, depth + 1) {
            Ok(criterion) => criterion,
            Err(error) => return Some(Value::Error(error)),
        };
        if let Some(count) = self.dense_number_count_if_family(range, &criterion, reader_depth) {
            return Some(Value::number(count as f64));
        }
        Some(
            CriteriaRead {
                fold: CriteriaFold::Count,
                values: None,
                criteria: &mut [(reader, &criterion)],
                value_first: false,
            }
            .finish(self, pass),
        )
    }

    /// COUNTIF with a numeric criterion over dense columns that hold only
    /// number literals: it compares the stored payloads directly instead of
    /// reading each cell as a `Value`. `None` sends the caller to the cell
    /// reader, for paged storage, any other cell kind, a stored infinity or
    /// NaN, or any other criterion.
    /// Call it only after `RangeReader::new` accepted `range`: it clamps the
    /// range to the used extent the same way.
    ///
    /// Out of line, and named `*_family`, so neither LLVM nor wasm-opt puts
    /// its loops into `eval_ast`. The scan is scalar: enabling `simd128` for
    /// one function enables it for the whole module, which makes other range
    /// formulas up to 1.8x slower on x86-64.
    #[inline(never)]
    fn dense_number_count_if_family(
        &self,
        range: CellRange,
        criterion: &Criterion,
        reader_depth: usize,
    ) -> Option<usize> {
        // At the depth limit the reader reads literals through `eval_at`,
        // which fails; see `LiteralSources::new`.
        if reader_depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }

        let cells = &self.sheets.get(range.sheet.index())?.cells;
        let row_start = range.row_start as usize;
        let row_end = (range.row_end as usize).min(cells.row_count().checked_sub(1)?);
        let col_end = (range.col_end as usize).min(cells.n_cols().checked_sub(1)?);

        let mut count = 0;
        for column in range.col_start as usize..=col_end {
            let dense = cells.dense_column(column)?;
            let RawCells {
                kinds: column_kinds,
                payloads: numbers,
            } = dense.raw_slices();
            let kinds = column_kinds.get(row_start..=row_end)?;
            // A literal's raw kind is its kind, and a number's payload is its
            // `f64` bits. Formulas and blanks have other raw kinds.
            count += criterion.count_numbers(kinds, numbers.get(row_start..=row_end)?)?;
        }
        Some(count)
    }

    fn streamed_count_ifs(
        &self,
        arguments: &[Ast],
        sheet: SheetHandle,
        pass: &mut EvalPass<'_>,
        depth: usize,
    ) -> Option<EvalResult> {
        if arguments.is_empty() || !arguments.len().is_multiple_of(2) {
            return None;
        }
        let mut readers = Vec::with_capacity(arguments.len().div_euclid(2));
        let mut criteria = Vec::with_capacity(arguments.len().div_euclid(2));
        for pair in arguments.as_chunks::<2>().0 {
            let range = range_from_ast(&pair[0], self.name_scope(sheet))?;
            let reader = match RangeReader::new(self, range, depth + 1) {
                Ok(reader) => reader,
                Err(error) => return Some(Value::Error(error)),
            };
            if readers
                .first()
                .is_some_and(|first: &RangeReader<'_>| first.shape() != reader.shape())
            {
                return Some(Value::Error(FormulaError::Value));
            }
            let criterion = match self.eval_criterion(&pair[1], sheet, pass, depth + 1) {
                Ok(criterion) => criterion,
                Err(error) => return Some(Value::Error(error)),
            };
            readers.push(reader);
            criteria.push(criterion);
        }
        let mut pairs: Vec<_> = readers.into_iter().zip(&criteria).collect();
        Some(
            CriteriaRead {
                fold: CriteriaFold::Count,
                values: None,
                criteria: &mut pairs,
                value_first: false,
            }
            .finish(self, pass),
        )
    }

    fn streamed_sum_if(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        if !(2..=3).contains(&arguments.len()) {
            return None;
        }
        let criteria_range = range_from_ast(&arguments[0], self.name_scope(sheet))?;
        let criteria_reader = match RangeReader::new(self, criteria_range, depth + 1) {
            Ok(reader) => reader,
            Err(error) => return Some(Value::Error(error)),
        };
        let criterion = match self.eval_criterion(&arguments[1], sheet, pass, depth + 1) {
            Ok(criterion) => criterion,
            Err(error) => return Some(Value::Error(error)),
        };
        let value_range = match arguments.get(2) {
            Some(ast) => sum_range_extent(
                range_from_ast(ast, self.name_scope(sheet))?,
                criteria_range.row_end - criteria_range.row_start + 1,
                criteria_range.col_end - criteria_range.col_start + 1,
            ),
            None => criteria_range,
        };
        let mut value_reader = match RangeReader::new(self, value_range, depth + 1) {
            Ok(reader) => reader,
            Err(error) => return Some(Value::Error(error)),
        };
        if criteria_reader.shape() != value_reader.shape() {
            return Some(Value::Error(FormulaError::Value));
        }
        Some(
            CriteriaRead {
                fold: CriteriaFold::Sum {
                    average: func == Func::AverageIf,
                },
                values: Some(&mut value_reader),
                criteria: &mut [(criteria_reader, &criterion)],
                value_first: false,
            }
            .finish(self, pass),
        )
    }

    fn streamed_sum_ifs_or_extreme(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 3 || arguments.len().is_multiple_of(2) {
            return None;
        }
        let value_range = range_from_ast(&arguments[0], self.name_scope(sheet))?;
        let mut value_reader = match RangeReader::new(self, value_range, depth + 1) {
            Ok(reader) => reader,
            Err(error) => return Some(Value::Error(error)),
        };
        let mut readers = Vec::with_capacity((arguments.len() - 1).div_euclid(2));
        let mut criteria = Vec::with_capacity((arguments.len() - 1).div_euclid(2));
        for pair in arguments[1..].as_chunks::<2>().0 {
            let range = range_from_ast(&pair[0], self.name_scope(sheet))?;
            let reader = match RangeReader::new(self, range, depth + 1) {
                Ok(reader) => reader,
                Err(error) => return Some(Value::Error(error)),
            };
            if value_reader.shape() != reader.shape() {
                return Some(Value::Error(FormulaError::Value));
            }
            let criterion = match self.eval_criterion(&pair[1], sheet, pass, depth + 1) {
                Ok(criterion) => criterion,
                Err(error) => return Some(Value::Error(error)),
            };
            readers.push(reader);
            criteria.push(criterion);
        }
        let fold = if matches!(func, Func::MaxIfs | Func::MinIfs) {
            CriteriaFold::Extreme {
                maximum: func == Func::MaxIfs,
            }
        } else {
            CriteriaFold::Sum {
                average: func == Func::AverageIfs,
            }
        };
        let mut pairs: Vec<_> = readers.into_iter().zip(&criteria).collect();
        Some(
            CriteriaRead {
                fold,
                values: Some(&mut value_reader),
                criteria: &mut pairs,
                value_first: true,
            }
            .finish(self, pass),
        )
    }

    #[inline(never)]
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "callers pass only the functions matched here; listing the 200 other Func variants adds nothing"
    )]
    pub(super) fn eval_criteria_family(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        if let Some(result) = self.streamed_criteria(func, arguments, at, pass) {
            return result;
        }
        let result = match func {
            Func::CountIf => self.count_if(arguments, at, pass),
            Func::CountIfs => self.count_ifs(arguments, at, pass),
            Func::SumIf | Func::AverageIf => {
                self.sum_if(arguments, at, pass, func == Func::AverageIf)
            }
            Func::SumIfs | Func::AverageIfs | Func::MaxIfs | Func::MinIfs => {
                self.aggregate_ifs(func, arguments, at, pass)
            }
            _ => Err(FormulaError::Value),
        };
        result.unwrap_or_else(Value::Error)
    }

    /// COUNTIF(range, criterion).
    fn count_if(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if arguments.len() != 2 {
            return Err(FormulaError::Value);
        }
        let range = self.eval_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        let criterion = self.eval_criterion(&arguments[1], sheet, pass, depth + 1)?;
        Ok(Value::number(
            range
                .values
                .iter()
                .filter(|value| criterion.matches(value))
                .count() as f64,
        ))
    }

    /// COUNTIFS(range, criterion, ...): ranges of one shape, counted where
    /// every criterion matches.
    fn count_ifs(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if arguments.is_empty() || !arguments.len().is_multiple_of(2) {
            return Err(FormulaError::Value);
        }
        let mut ranges = Vec::with_capacity(arguments.len().div_euclid(2));
        let mut criteria = Vec::with_capacity(arguments.len().div_euclid(2));
        for pair in arguments.as_chunks::<2>().0 {
            let range = self.eval_matrix_arg(&pair[0], sheet, pass, depth + 1)?;
            if ranges
                .first()
                .is_some_and(|first: &EvalMatrix| !first.same_shape(&range))
            {
                return Err(FormulaError::Value);
            }
            let criterion = self.eval_criterion(&pair[1], sheet, pass, depth + 1)?;
            ranges.push(range);
            criteria.push(criterion);
        }
        let count = (0..ranges[0].values.len())
            .filter(|&index| {
                ranges
                    .iter()
                    .zip(&criteria)
                    .all(|(range, criterion)| criterion.matches(&range.values[index]))
            })
            .count();
        Ok(Value::number(count as f64))
    }

    /// SUMIF or `AVERAGEIF(range, criterion, [sum_range])`. A sum range given
    /// as a reference takes the criteria range's size from its top-left
    /// cell, as Excel does.
    fn sum_if(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        is_average: bool,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if !(2..=3).contains(&arguments.len()) {
            return Err(FormulaError::Value);
        }
        let criteria_range = self.eval_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        let criterion = self.eval_criterion(&arguments[1], sheet, pass, depth + 1)?;
        let sum_range = match arguments.get(2) {
            Some(ast) => Some(match range_from_ast(ast, self.name_scope(sheet)) {
                Some(range) => {
                    let (rows, columns) =
                        match range_from_ast(&arguments[0], self.name_scope(sheet)) {
                            Some(criteria) => (
                                criteria.row_end - criteria.row_start + 1,
                                criteria.col_end - criteria.col_start + 1,
                            ),
                            None => (criteria_range.rows as u32, criteria_range.columns as u32),
                        };
                    let extent = sum_range_extent(range, rows, columns);
                    self.eval_range_matrix(extent, pass, depth + 1)?
                }
                None => self.eval_matrix_arg(ast, sheet, pass, depth + 1)?,
            }),
            None => None,
        };
        // Without a sum range the criteria range is summed: borrowed, not
        // copied, so a text cell costs no reference count.
        let value_range = sum_range.as_ref().unwrap_or(&criteria_range);
        if !criteria_range.same_shape(value_range) {
            return Err(FormulaError::Value);
        }
        Ok(aggregate_if(
            value_range,
            &[(&criteria_range, &criterion)],
            is_average,
        ))
    }

    /// SUMIFS, AVERAGEIFS, MAXIFS or MINIFS(values, range, criterion, ...):
    /// every range the shape of the values.
    fn aggregate_ifs(
        &self,
        func: Func,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Value, FormulaError> {
        let EvalAt { sheet, depth } = at;
        if arguments.len() < 3 || arguments.len().is_multiple_of(2) {
            return Err(FormulaError::Value);
        }
        let value_range = self.eval_matrix_arg(&arguments[0], sheet, pass, depth + 1)?;
        let mut ranges = Vec::with_capacity((arguments.len() - 1).div_euclid(2));
        let mut criteria = Vec::with_capacity((arguments.len() - 1).div_euclid(2));
        for pair in arguments[1..].as_chunks::<2>().0 {
            let range = self.eval_matrix_arg(&pair[0], sheet, pass, depth + 1)?;
            if !value_range.same_shape(&range) {
                return Err(FormulaError::Value);
            }
            let criterion = self.eval_criterion(&pair[1], sheet, pass, depth + 1)?;
            ranges.push(range);
            criteria.push(criterion);
        }
        let pairs: Vec<_> = ranges.iter().zip(&criteria).collect();
        Ok(if matches!(func, Func::MaxIfs | Func::MinIfs) {
            extreme_if(&value_range, &pairs, func == Func::MaxIfs)
        } else {
            aggregate_if(&value_range, &pairs, func == Func::AverageIfs)
        })
    }
}
