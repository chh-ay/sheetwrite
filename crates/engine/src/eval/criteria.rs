//! Criteria parsing and conditional aggregation.

use std::cmp::Ordering;
use std::rc::Rc;

use crate::calc::{Ast, CmpOp, Func, SHEET_COLS, SHEET_ROWS};
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{CellRange, EvalResult, FormulaError, Value, KIND_NUMBER};

use super::argument::{Argument, Reference};
use super::array::ast_produces_array;
use super::cells::Few;
use super::equal_numbers::{EqualNumbers, NumberBand};
use super::info::{error_from_text, error_number};
use super::matrix::EvalMatrix;
use super::value::read_number;
use super::wildcard::Wildcard;
use super::{EvalAt, EvalPass};
use scan::{CriteriaCall, CriteriaFold};
use sheetwrite_base::compare_texts;

mod marks;
mod scan;

#[derive(Debug)]
pub(super) enum CriterionOperand {
    Number(EqualNumbers),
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
            Value::Number(number) => CriterionOperand::Number(EqualNumbers::of(number)),
            Value::Bool(flag) => CriterionOperand::Bool(flag),
            Value::Blank => CriterionOperand::Number(EqualNumbers::of(0.0)),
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

    /// Whether it compares numbers, so that they get different answers.
    fn compares_numbers(&self) -> bool {
        matches!(self.typed_operand(), CriterionOperand::Number(_))
    }

    /// How a column with `payloads` compares to the criterion. `None` when every
    /// finite number gets the same answer.
    pub(super) fn number_comparison(&self, payloads: &[u64]) -> Option<(CmpOp, NumberBand)> {
        match self.typed_operand() {
            CriterionOperand::Number(equal) => Some((self.op, equal.band_among(payloads))),
            CriterionOperand::Text(_)
            | CriterionOperand::Pattern(_)
            | CriterionOperand::Bool(_)
            | CriterionOperand::Error(_)
            | CriterionOperand::Nothing
            | CriterionOperand::Shown { .. } => None,
        }
    }

    pub(crate) fn matches_number(&self, number: f64) -> bool {
        if let CriterionOperand::Number(equal) = self.typed_operand() {
            ordering_matches(equal.compare(number), self.op)
        } else {
            self.matches_other_type()
        }
    }

    pub(crate) fn matches_text(&self, text: &str) -> bool {
        match &self.operand {
            // `<>10` keeps the text "10", and `>9` skips it.
            CriterionOperand::Number(equal) if self.op == CmpOp::Eq => {
                criteria_number(text).is_some_and(|number| equal.compare(number).is_eq())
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
        let (op, NumberBand { low, high }) = self.number_comparison(numbers)?;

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
        return Some(CriterionOperand::Number(EqualNumbers::of(number)));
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

type RangeCriteria = Few<(CriteriaRange, Criterion)>;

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

    /// One range argument, worked out once: twice would take twice as long with
    /// every level of formulas nested in it. One value stands for an array only
    /// where the argument can give one, as in `IF(A1>5,A1:A9,1)`.
    fn criteria_range(
        &self,
        argument: &Ast,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<CriteriaRange, FormulaError> {
        // Excel gives #VALUE! for a LAMBDA that isn't called, not its #CALC!.
        if matches!(argument, Ast::Lambda(_)) {
            return Err(FormulaError::Value);
        }

        let evaluated = self.eval_argument(argument, at.deeper(), pass);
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
    ) -> Result<RangeCriteria, FormulaError> {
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
    /// `COUNTIF(range,"")` counts too.
    fn count_blank(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let [argument] = arguments else {
            return Err(FormulaError::Value);
        };
        let range = self.criteria_range(argument, at, pass)?;
        let criterion = Criterion {
            op: CmpOp::Eq,
            operand: CriterionOperand::Text("".into()),
        };
        self.count_matching(Few::One((range, criterion)), at, pass)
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
        self.count_matching(Few::One((range, criterion)), at, pass)
    }

    fn count_matching(
        &self,
        criteria: RangeCriteria,
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let call = CriteriaCall {
            fold: CriteriaFold::Count,
            values: None,
            criteria,
        };
        call.result(self, at.depth + 1, pass)
    }

    /// COUNTIFS(range, criterion, ...): ranges of one shape, counted where
    /// every criterion matches.
    fn count_ifs(
        &self,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Result<EvalResult, FormulaError> {
        let criteria = self.criteria_pairs(arguments, at, pass)?;
        self.count_matching(criteria, at, pass)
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
        let (rows, columns) = criteria.as_slice()[0].0.size();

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
        };
        call.result(self, at.depth + 1, pass)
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
        };
        call.result(self, at.depth + 1, pass)
    }
}
