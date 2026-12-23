//! Criteria parsing and conditional aggregation.

use std::cmp::Ordering;
use std::rc::Rc;

use crate::calc::{Ast, CmpOp, Func, SHEET_COLS, SHEET_ROWS};
use crate::cells::RawCells;
use crate::convert::{f64_from_usize, u32_from_usize};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{
    CellRange, EvalResult, FormulaError, Value, FORMULA_RECURSION_LIMIT, KIND_NUMBER,
};

use super::argument::{Argument, Reference};
use super::array::ast_produces_array;
use super::clipped_range::{written_cells, ClippedRange};
use super::info::{error_from_text, error_number};
use super::matrix::EvalMatrix;
use super::range_criteria::{same_written_shape, CriteriaFold, CriteriaRead};
use super::range_reader::RangeReader;
use super::value::{number_from_value, read_number, NumberBand};
use super::wildcard::Wildcard;
use super::{EvalAt, EvalPass};
use sheetwrite_base::compare_texts;

#[derive(Debug)]
pub(super) enum CriterionOperand {
    Number(NumberBand),
    /// Empty text also matches an empty cell.
    Text(Rc<str>),
    Pattern(Wildcard),
    Bool(bool),
    Error(FormulaError),
    Nothing,
    /// A custom filter compares the text a cell shows; `typed` is for cells that
    /// are no text.
    Shown {
        written: Rc<str>,
        typed: Option<Box<Self>>,
    },
}

#[derive(Debug)]
pub(crate) struct Criterion {
    op: CmpOp,
    operand: CriterionOperand,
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

    /// Fails for an error that only says that the value is not known yet.
    pub(crate) fn parse(value: Value) -> Result<Self, FormulaError> {
        let operand = match value {
            Value::Text(text) => return Self::parse_text(&text),
            Value::Number(number) => CriterionOperand::Number(NumberBand::around(number)),
            Value::Bool(flag) => CriterionOperand::Bool(flag),
            Value::Blank => CriterionOperand::Number(NumberBand::around(0.0)),
            Value::Error(
                error @ (FormulaError::Loading | FormulaError::Busy | FormulaError::Circular),
            ) => return Err(error),
            Value::Error(error) => CriterionOperand::Error(error),
        };
        Ok(Self {
            op: CmpOp::Eq,
            operand,
        })
    }

    /// A COUNTIF criterion, except that `=` compares the text a cell shows: `=10`
    /// keeps the text "10" but not "10.0".
    pub(crate) fn parse_filter(text: &str) -> Result<Self, FormulaError> {
        // Unlike COUNTIF, a filter ignores spaces around the operand.
        let (op_text, operand) = split_operator(text.trim());
        let written = operand.trim();
        let criterion = Self::of_operand(op_text, written)?;
        let typed = match criterion.operand {
            CriterionOperand::Nothing => None,
            CriterionOperand::Pattern(_) => return Ok(criterion),
            _ if criterion.op != CmpOp::Eq => return Ok(criterion),
            // A date or a percentage is only its text here.
            CriterionOperand::Number(_) if sheetwrite_base::excel_decimal(written).is_none() => {
                None
            }
            typed @ (CriterionOperand::Number(_)
            | CriterionOperand::Bool(_)
            | CriterionOperand::Error(_)) => Some(Box::new(typed)),
            CriterionOperand::Text(_) | CriterionOperand::Shown { .. } => None,
        };
        Ok(Self {
            op: criterion.op,
            operand: CriterionOperand::Shown {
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
            CriterionOperand::Nothing
        } else if let Some(typed) = typed_operand(written) {
            typed
        } else if matches!(op, CmpOp::Eq | CmpOp::Ne) {
            let pattern = Wildcard::parse(written)?;
            if pattern.has_wildcards() {
                CriterionOperand::Pattern(pattern)
            } else {
                CriterionOperand::Text(written.into())
            }
        } else {
            CriterionOperand::Text(written.into())
        };
        Ok(Self { op, operand })
    }

    pub(crate) fn matches(&self, candidate: &Value) -> bool {
        match (candidate, self.typed_operand()) {
            (Value::Number(number), _) => self.matches_number(*number),
            (Value::Text(text), _) => self.matches_text(text),
            (Value::Blank, _) => self.matches_blank(),
            (Value::Bool(flag), CriterionOperand::Bool(operand)) => {
                ordering_matches(flag.cmp(operand), self.op)
            }
            (Value::Error(error), CriterionOperand::Error(operand)) => {
                let ordering = error_number(*error).cmp(&error_number(*operand));
                ordering_matches(ordering, self.op)
            }
            (Value::Bool(_) | Value::Error(_), _) => self.matches_other_type(),
        }
    }

    fn matches_blank(&self) -> bool {
        let is_empty_operand = match &self.operand {
            CriterionOperand::Nothing => true,
            CriterionOperand::Text(written) | CriterionOperand::Shown { written, .. } => {
                written.is_empty()
            }
            CriterionOperand::Number(_)
            | CriterionOperand::Pattern(_)
            | CriterionOperand::Bool(_)
            | CriterionOperand::Error(_) => false,
        };

        if is_empty_operand {
            self.op == CmpOp::Eq
        } else {
            self.matches_other_type()
        }
    }

    fn typed_operand(&self) -> &CriterionOperand {
        if let CriterionOperand::Shown {
            typed: Some(typed), ..
        } = &self.operand
        {
            typed
        } else {
            &self.operand
        }
    }

    fn matches_other_type(&self) -> bool {
        self.op == CmpOp::Ne
    }

    /// `None` when every finite number gets the same answer.
    pub(super) fn number_comparison(&self) -> Option<(CmpOp, NumberBand)> {
        match self.typed_operand() {
            CriterionOperand::Number(band) => Some((self.op, *band)),
            CriterionOperand::Text(_)
            | CriterionOperand::Pattern(_)
            | CriterionOperand::Bool(_)
            | CriterionOperand::Error(_)
            | CriterionOperand::Nothing
            | CriterionOperand::Shown { .. } => None,
        }
    }

    pub(crate) fn matches_number(&self, number: f64) -> bool {
        if let CriterionOperand::Number(band) = self.typed_operand() {
            ordering_matches(band.compare(number), self.op)
        } else {
            self.matches_other_type()
        }
    }

    pub(crate) fn matches_text(&self, text: &str) -> bool {
        match &self.operand {
            // `<>10` keeps the text "10", and `>9` skips it.
            CriterionOperand::Number(band) if self.op == CmpOp::Eq => {
                criteria_number(text).is_some_and(|number| band.compare(number).is_eq())
            }
            CriterionOperand::Pattern(pattern) => pattern.matches(text) == (self.op == CmpOp::Eq),
            CriterionOperand::Text(operand) => {
                ordering_matches(compare_texts(text, operand), self.op)
            }
            CriterionOperand::Shown { written, .. } => {
                let ordering = compare_texts(text.trim(), written);
                ordering_matches(ordering, self.op)
            }
            CriterionOperand::Number(_)
            | CriterionOperand::Bool(_)
            | CriterionOperand::Error(_)
            | CriterionOperand::Nothing => self.matches_other_type(),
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
                count_numbers_where(kinds, numbers, |number| (low..=high).contains(&number))
            }
            CmpOp::Ne => {
                count_numbers_where(kinds, numbers, |number| !(low..=high).contains(&number))
            }
            CmpOp::Lt => count_numbers_where(kinds, numbers, |number| number < low),
            CmpOp::Le => count_numbers_where(kinds, numbers, |number| number <= high),
            CmpOp::Gt => count_numbers_where(kinds, numbers, |number| number > high),
            CmpOp::Ge => count_numbers_where(kinds, numbers, |number| number >= low),
        }
    }
}

/// Spaces count: `" abc"` is not equal to "abc".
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

pub(super) fn typed_operand(written: &str) -> Option<CriterionOperand> {
    if written.eq_ignore_ascii_case("TRUE") {
        return Some(CriterionOperand::Bool(true));
    }

    if written.eq_ignore_ascii_case("FALSE") {
        return Some(CriterionOperand::Bool(false));
    }

    if let Some(number) = criteria_number(written) {
        return Some(CriterionOperand::Number(NumberBand::around(number)));
    }
    error_from_text(written).map(CriterionOperand::Error)
}

/// Every form of a number has a digit, so most text skips the reader.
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

/// A range argument of a criteria function.
enum CriteriaRange {
    /// Read in place.
    Reference(CellRange),
    Array(EvalMatrix),
}

impl CriteriaRange {
    /// Rows and columns, of a reference as the formula writes it.
    fn size(&self) -> (u32, u32) {
        match self {
            Self::Reference(range) => (
                range.row_end - range.row_start + 1,
                range.col_end - range.col_start + 1,
            ),
            Self::Array(matrix) => (u32_from_usize(matrix.rows), u32_from_usize(matrix.columns)),
        }
    }
}

/// A criteria function and its arguments, each worked out once.
struct CriteriaCall {
    fold: CriteriaFold,
    /// The range to sum or take the extreme of, when it isn't the criteria range.
    values: Option<CriteriaRange>,
    criteria: Vec<(CriteriaRange, Criterion)>,
    /// See [`CriteriaRead::value_first`].
    value_first: bool,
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

    /// One range argument. The caller works each argument out once: formulas
    /// nested in it would take twice as long with every level otherwise.
    fn criteria_range(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CriteriaRange, FormulaError> {
        let evaluated = self.eval_argument(argument, at.deeper(), pass);
        self.criteria_range_of(argument, evaluated, at, pass)
    }

    /// The range that `argument` gave. One value stands for an array only where
    /// the argument can give one, as in `IF(A1>5,A1:A9,1)`.
    fn criteria_range_of(
        &self,
        argument: &Ast,
        evaluated: Argument,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CriteriaRange, FormulaError> {
        match evaluated {
            Argument::Reference(Reference::Range(range)) => {
                return Ok(CriteriaRange::Reference(range))
            }
            Argument::Value(Value::Number(_) | Value::Text(_) | Value::Bool(_) | Value::Blank)
                if !ast_produces_array(argument, pass.shapes(self.name_scope(at.sheet))) =>
            {
                return Err(FormulaError::Value)
            }
            Argument::Reference(Reference::Union(_)) | Argument::Array(_) | Argument::Value(_) => {}
        }

        self.argument_matrix(evaluated, at, pass)
            .map(CriteriaRange::Array)
    }

    /// The pairs of a range and its criterion in `arguments`.
    fn criteria_pairs(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Vec<(CriteriaRange, Criterion)>, FormulaError> {
        let (pairs, []) = arguments.as_chunks::<2>() else {
            return Err(FormulaError::Value);
        };

        pairs
            .iter()
            .map(|[range, criterion]| {
                Ok((
                    self.criteria_range(range, at, pass)?,
                    self.eval_criterion(criterion, at.sheet, pass, at.depth + 1)?,
                ))
            })
            .collect()
    }

    /// The cells of `range` that match one criterion.
    fn count_range(
        &self,
        range: CellRange,
        criterion: &Criterion,
        depth: usize,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let reader = RangeReader::new(self, range, depth)?;
        if let Some(count) = self.dense_number_count_if_family(range, criterion, depth) {
            return Ok(Value::number(count));
        }

        let read = CriteriaRead {
            fold: CriteriaFold::Count,
            values: None,
            criteria: &mut [(reader, criterion)],
            value_first: false,
        };
        Ok(read.finish(self, pass))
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
    ) -> Option<f64> {
        // At the depth limit the reader reads literals through `eval_at`,
        // which fails; see `LiteralSources::new`.
        if reader_depth >= FORMULA_RECURSION_LIMIT {
            return None;
        }

        let clipped = ClippedRange::of(self, range).ok()?;
        if clipped.is_past_edge {
            return None;
        }

        let cells = &self.sheets[range.sheet].cells;
        let rows = clipped.row_start..clipped.row_start + clipped.rows;

        let mut count = 0;
        for column in clipped.col_start..clipped.col_start + clipped.columns {
            let dense = cells.dense_column(column)?;
            let RawCells {
                kinds: column_kinds,
                payloads: numbers,
            } = dense.raw_slices();
            let kinds = column_kinds.get(rows.clone())?;
            // A literal's raw kind is its kind, and a number's payload is its
            // `f64` bits. Formulas and blanks have other raw kinds.
            count += criterion.count_numbers(kinds, numbers.get(rows.clone())?)?;
        }

        let unread = if criterion.matches(&Value::Blank) {
            written_cells(range) - f64_from_usize(clipped.cell_count())
        } else {
            0.0
        };
        Some(f64_from_usize(count) + unread)
    }

    fn fold_criteria(
        &self,
        call: CriteriaCall,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        if let Some(result) = self.fold_references(&call, at, pass)? {
            return Ok(result);
        }

        self.fold_arrays(call, at, pass)
    }

    /// Reads the ranges in place, `None` when one of them is an array.
    fn fold_references(
        &self,
        call: &CriteriaCall,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<Option<EvalResult>, FormulaError> {
        let reader = |range: &CriteriaRange| match range {
            CriteriaRange::Reference(area) => RangeReader::new(self, *area, at.depth + 1).map(Some),
            CriteriaRange::Array(_) => Ok(None),
        };

        let mut criteria = Vec::with_capacity(call.criteria.len());
        for (range, criterion) in &call.criteria {
            let Some(criteria_reader) = reader(range)? else {
                return Ok(None);
            };
            criteria.push((criteria_reader, criterion));
        }
        let Some((first, _)) = call.criteria.first() else {
            return Err(FormulaError::Value);
        };

        let mut values = match call.fold {
            CriteriaFold::Count => None,
            CriteriaFold::Sum { .. } | CriteriaFold::Extreme { .. } => {
                let Some(value_reader) = reader(call.values.as_ref().unwrap_or(first))? else {
                    return Ok(None);
                };
                Some(value_reader)
            }
        };

        let written = values.as_ref().unwrap_or(&criteria[0].0).written();
        if criteria
            .iter()
            .any(|(range, _)| !same_written_shape(range.written(), written))
        {
            return Err(FormulaError::Value);
        }

        let read = CriteriaRead {
            fold: call.fold,
            values: values.as_mut(),
            criteria: &mut criteria,
            value_first: call.value_first,
        };
        Ok(Some(read.finish(self, pass)))
    }

    fn fold_arrays(
        &self,
        call: CriteriaCall,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let mut matrix = |range: CriteriaRange| match range {
            CriteriaRange::Reference(area) => self.eval_range_matrix(area, pass, at.depth + 1),
            CriteriaRange::Array(array) => Ok(array),
        };
        let values = call.values.map(&mut matrix).transpose()?;
        let ranges: Vec<_> = call
            .criteria
            .into_iter()
            .map(|(range, criterion)| Ok((matrix(range)?, criterion)))
            .collect::<Result<_, FormulaError>>()?;

        let criteria: Vec<_> = ranges
            .iter()
            .map(|(range, criterion)| (range, criterion))
            .collect();
        let folded = match (&values, criteria.first()) {
            (Some(value_range), _) => value_range,
            (None, Some((first, _))) => first,
            (None, None) => return Err(FormulaError::Value),
        };
        if criteria.iter().any(|(range, _)| !range.same_shape(folded)) {
            return Err(FormulaError::Value);
        }

        Ok(match call.fold {
            CriteriaFold::Count => {
                Value::number(f64_from_usize(matched_rows(folded, &criteria).count()))
            }
            CriteriaFold::Sum { average } => aggregate_if(folded, &criteria, average),
            CriteriaFold::Extreme { maximum } => extreme_if(folded, &criteria, maximum),
        })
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
        let result = match func {
            Func::CountBlank => self.count_blank(arguments, at, pass),
            Func::CountIf => self.count_if(arguments, at, pass),
            Func::CountIfs => self.count_ifs(arguments, at, pass),
            Func::SumIf => self.sum_if(arguments, at, pass, false),
            Func::AverageIf => self.sum_if(arguments, at, pass, true),
            Func::SumIfs => {
                self.fold_ifs(CriteriaFold::Sum { average: false }, arguments, at, pass)
            }
            Func::AverageIfs => {
                self.fold_ifs(CriteriaFold::Sum { average: true }, arguments, at, pass)
            }
            Func::MaxIfs => {
                self.fold_ifs(CriteriaFold::Extreme { maximum: true }, arguments, at, pass)
            }
            Func::MinIfs => self.fold_ifs(
                CriteriaFold::Extreme { maximum: false },
                arguments,
                at,
                pass,
            ),
            _ => Err(FormulaError::Value),
        };
        result.unwrap_or_else(Value::Error)
    }

    /// `COUNTBLANK(range)`: the empty cells and those with empty text, which
    /// `COUNTIF(range,"")` counts too. It alone takes several areas.
    fn count_blank(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let [argument] = arguments else {
            return Err(FormulaError::Value);
        };
        let criterion = Criterion::parse_argument(Value::Text("".into()))?;

        match self.eval_argument(argument, at.deeper(), pass) {
            Argument::Reference(Reference::Union(areas)) => areas
                .into_iter()
                .try_fold(0.0, |total, area| {
                    let count = self.count_range(area, &criterion, at.depth + 1, pass)?;
                    Ok(total + number_from_value(&count)?)
                })
                .map(Value::number),
            evaluated => {
                let range = self.criteria_range_of(argument, evaluated, at, pass)?;
                self.count_matching(range, criterion, at, pass)
            }
        }
    }

    /// COUNTIF(range, criterion).
    fn count_if(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let [argument, condition] = arguments else {
            return Err(FormulaError::Value);
        };
        let range = self.criteria_range(argument, at, pass)?;
        let criterion = self.eval_criterion(condition, at.sheet, pass, at.depth + 1)?;
        self.count_matching(range, criterion, at, pass)
    }

    fn count_matching(
        &self,
        range: CriteriaRange,
        criterion: Criterion,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        if let CriteriaRange::Reference(area) = range {
            return self.count_range(area, &criterion, at.depth + 1, pass);
        }

        let call = CriteriaCall {
            fold: CriteriaFold::Count,
            values: None,
            criteria: vec![(range, criterion)],
            value_first: false,
        };
        self.fold_arrays(call, at, pass)
    }

    /// COUNTIFS(range, criterion, ...): ranges of one shape, counted where
    /// every criterion matches.
    fn count_ifs(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let call = CriteriaCall {
            fold: CriteriaFold::Count,
            values: None,
            criteria: self.criteria_pairs(arguments, at, pass)?,
            value_first: false,
        };
        self.fold_criteria(call, at, pass)
    }

    /// SUMIF or `AVERAGEIF(range, criterion, [sum_range])`. A sum range given
    /// as a reference takes the criteria range's size from its top-left
    /// cell, as Excel does.
    fn sum_if(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
        average: bool,
    ) -> Result<EvalResult, FormulaError> {
        let (pair, sum_range) = match arguments {
            [_, _] => (arguments, None),
            [pair @ .., sum_range] if pair.len() == 2 => (pair, Some(sum_range)),
            _ => return Err(FormulaError::Value),
        };
        let criteria = self.criteria_pairs(pair, at, pass)?;
        let (rows, columns) = criteria[0].0.size();

        let values = match sum_range {
            Some(argument) => Some(match self.criteria_range(argument, at, pass)? {
                CriteriaRange::Reference(range) => {
                    CriteriaRange::Reference(sum_range_extent(range, rows, columns))
                }
                array @ CriteriaRange::Array(_) => array,
            }),
            None => None,
        };
        let call = CriteriaCall {
            fold: CriteriaFold::Sum { average },
            values,
            criteria,
            value_first: false,
        };
        self.fold_criteria(call, at, pass)
    }

    /// SUMIFS, AVERAGEIFS, MAXIFS or MINIFS(values, range, criterion, ...):
    /// every range the shape of the values.
    fn fold_ifs(
        &self,
        fold: CriteriaFold,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let [value_range, pairs @ ..] = arguments else {
            return Err(FormulaError::Value);
        };
        let call = CriteriaCall {
            fold,
            values: Some(self.criteria_range(value_range, at, pass)?),
            criteria: self.criteria_pairs(pairs, at, pass)?,
            value_first: true,
        };
        self.fold_criteria(call, at, pass)
    }
}
