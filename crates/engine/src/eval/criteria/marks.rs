//! One criterion over the rows of one column: how many match, or which.

use crate::calc::CmpOp;
use crate::cells::{payload_num, payload_str_id};
use crate::types::{FormulaError, Value, KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};

use super::super::cells::{ColumnRows, ValueSlice};
use super::super::equal_numbers::NumberBand;
use super::{Criterion, CriterionOperand};

/// Few enough that a formula over 5 cells doesn't feel them.
const MARKS_AT_ONCE: usize = 64;
/// The exponent bits of an `f64`, all set for an infinity or NaN.
const EXPONENT_BITS: u64 = 0x7FF0_0000_0000_0000;
/// The lowest exponent bit.
const EXPONENT_UNIT: u64 = 1 << 52;
const SIGN_BIT: u64 = 1 << 63;

impl Criterion {
    /// How many of `count` rows match.
    #[inline]
    pub(super) fn count(&self, rows: ColumnRows<'_>, count: usize) -> usize {
        match rows {
            ColumnRows::Each(values) => {
                if let Some(is_match) = self.one_answer(values) {
                    return if is_match { count } else { 0 };
                }
                let known = if values.has_only_numbers() {
                    self.count_numbers(values.kinds_and_payloads().1)
                } else {
                    None
                };
                known.unwrap_or_else(|| self.count_cells(values))
            }
            ColumnRows::Same(value) if self.matches(value) => count,
            ColumnRows::Same(_) => 0,
        }
    }

    /// The answer for all of `values`, when they are numbers and the criterion
    /// asks for something else, such as a text or an empty cell.
    #[inline]
    fn one_answer(&self, values: ValueSlice<'_>) -> Option<bool> {
        // An infinity reads as an error, so a criterion with one looks at each.
        let tells_numbers_apart = matches!(
            self.typed_operand(),
            CriterionOperand::Number(_) | CriterionOperand::Error(_)
        );
        (values.has_only_numbers() && !tells_numbers_apart).then(|| self.matches_other_type())
    }

    /// Counts the matching numbers. `None` when they need [`Self::matches_cell`]:
    /// one is infinite, which reads as `#NUM!`, or the criterion isn't a number.
    fn count_numbers(&self, numbers: &[u64]) -> Option<usize> {
        let (op, band) = self.number_comparison(numbers)?;
        if let Some(bits) = band.bits(op) {
            let within = numbers.iter().filter(|&&cell| bits.contains(cell)).count();
            return Some(if op == CmpOp::Ne {
                numbers.len() - within
            } else {
                within
            });
        }

        // One loop per operator keeps the operator match out of the loop.
        let NumberBand { low, high } = band;
        match op {
            CmpOp::Eq => count_finite_where(numbers, |number| band.contains(number)),
            CmpOp::Ne => count_finite_where(numbers, |number| !band.contains(number)),
            CmpOp::Lt => count_finite_where(numbers, |number| number < low),
            CmpOp::Le => count_finite_where(numbers, |number| number <= high),
            CmpOp::Gt => count_finite_where(numbers, |number| number > high),
            CmpOp::Ge => count_finite_where(numbers, |number| number >= low),
        }
    }

    #[inline(never)]
    fn count_cells(&self, values: ValueSlice<'_>) -> usize {
        let (kinds, payloads) = values.kinds_and_payloads();
        // Marks are faster among numbers with a few other cells.
        if self.number_comparison(payloads).is_some() {
            let mut count = 0;
            for first in (0..kinds.len()).step_by(MARKS_AT_ONCE) {
                let rows = first..kinds.len().min(first + MARKS_AT_ONCE);
                let marks = &mut [1; MARKS_AT_ONCE][..rows.len()];
                self.mark(ColumnRows::Each(values.rows(rows)), marks);
                count += marks.iter().map(|&mark| usize::from(mark)).sum::<usize>();
            }
            return count;
        }

        let mut texts = TextAnswers::default();
        kinds
            .iter()
            .zip(payloads)
            .filter(|&(&kind, &payload)| self.matches_cell(values, kind, payload, &mut texts))
            .count()
    }

    /// Clears the marks of rows that don't match. A mark is 1 or 0.
    pub(super) fn mark(&self, rows: ColumnRows<'_>, marks: &mut [u8]) {
        let values = match rows {
            ColumnRows::Each(values) => values,
            ColumnRows::Same(value) => {
                if !self.matches(value) {
                    marks.fill(0);
                }
                return;
            }
        };

        if let Some(is_match) = self.one_answer(values) {
            if !is_match {
                marks.fill(0);
            }
            return;
        }

        let (kinds, payloads) = values.kinds_and_payloads();
        let has_others = match self.number_comparison(payloads) {
            Some((op, band)) => mark_numbers(op, band, kinds, payloads, marks),
            None => true,
        };
        if !has_others {
            return;
        }

        let is_compared = self.compares_numbers();
        let mut texts = TextAnswers::default();
        for ((mark, &kind), &payload) in marks.iter_mut().zip(kinds).zip(payloads) {
            let is_done = is_compared && is_finite_number(kind, payload);
            if *mark != 0 && !is_done {
                *mark = u8::from(self.matches_cell(values, kind, payload, &mut texts));
            }
        }
    }

    /// Whether the cell matches, as [`Self::matches`] says of its value.
    #[inline]
    fn matches_cell(
        &self,
        values: ValueSlice<'_>,
        kind: u8,
        payload: u64,
        texts: &mut TextAnswers,
    ) -> bool {
        match kind {
            KIND_NUMBER => {
                let number = payload_num(payload);
                if number.is_finite() {
                    self.matches_number(number)
                } else {
                    self.matches(&Value::Error(FormulaError::Num))
                }
            }
            KIND_STRING => texts.answer(payload_str_id(payload), || {
                values.text(payload).map_or_else(
                    || self.matches(&Value::Error(FormulaError::Ref)),
                    |text| self.matches_text(text),
                )
            }),
            KIND_BOOL => self.matches(&Value::Bool(payload_num(payload) != 0.0)),
            KIND_ERROR => self.matches(&Value::Error(
                FormulaError::from_calculated_or_value_error(payload),
            )),
            _ => self.matches_blank(),
        }
    }
}

const fn is_finite_number(kind: u8, payload: u64) -> bool {
    kind == KIND_NUMBER && payload & EXPONENT_BITS != EXPONENT_BITS
}

/// Clears the marks of numbers that don't match, and says whether there are
/// other cells, whose marks it leaves.
fn mark_numbers(
    op: CmpOp,
    band: NumberBand,
    kinds: &[u8],
    payloads: &[u64],
    marks: &mut [u8],
) -> bool {
    // One loop per operator keeps the operator match out of the loop.
    let cells = (kinds, payloads, marks);
    let NumberBand { low, high } = band;
    match (op, band.bits(op)) {
        (CmpOp::Ne, Some(bits)) => mark_numbers_where(cells, |cell| !bits.contains(cell)),
        (_, Some(bits)) => mark_numbers_where(cells, |cell| bits.contains(cell)),
        (CmpOp::Eq, None) => mark_numbers_where(cells, |cell| band.contains(f64::from_bits(cell))),
        (CmpOp::Ne, None) => mark_numbers_where(cells, |cell| !band.contains(f64::from_bits(cell))),
        (CmpOp::Lt, None) => mark_numbers_where(cells, |cell| f64::from_bits(cell) < low),
        (CmpOp::Le, None) => mark_numbers_where(cells, |cell| f64::from_bits(cell) <= high),
        (CmpOp::Gt, None) => mark_numbers_where(cells, |cell| f64::from_bits(cell) > high),
        (CmpOp::Ge, None) => mark_numbers_where(cells, |cell| f64::from_bits(cell) >= low),
    }
}

#[inline]
fn mark_numbers_where(
    (kinds, payloads, marks): (&[u8], &[u64], &mut [u8]),
    matches: impl Fn(u64) -> bool,
) -> bool {
    let mut has_others = false;
    for ((mark, &kind), &payload) in marks.iter_mut().zip(kinds).zip(payloads) {
        let is_other = !is_finite_number(kind, payload);
        has_others |= is_other;
        *mark &= u8::from(matches(payload) | is_other);
    }
    has_others
}

/// Counts finite numbers, `None` when one isn't finite. That is noted without
/// leaving the loop or looking at each comparison again.
#[inline]
fn count_finite_where(numbers: &[u64], matches: impl Fn(f64) -> bool) -> Option<usize> {
    // One more than an all-ones exponent carries into the sign bit, and no
    // other exponent does, so the sign bit of the OR marks a non-finite number.
    let mut exponent_carries = 0;
    let mut count = 0;
    for &bits in numbers {
        exponent_carries |= (bits & EXPONENT_BITS) + EXPONENT_UNIT;
        count += usize::from(matches(f64::from_bits(bits)));
    }
    (exponent_carries & SIGN_BIT == 0).then_some(count)
}

/// A text's answer to a criterion, by its number in the list of texts.
#[derive(Clone, Copy)]
struct TextAnswer {
    id: u32,
    is_match: bool,
}

/// The answers for the last two texts of a column, which usually repeats a few.
#[derive(Default)]
struct TextAnswers {
    known: [Option<TextAnswer>; 2],
    next: usize,
}

impl TextAnswers {
    #[inline]
    fn answer(&mut self, id: u32, compute: impl FnOnce() -> bool) -> bool {
        let known = self.known.iter().flatten().find(|known| known.id == id);
        if let Some(&TextAnswer { is_match, .. }) = known {
            return is_match;
        }

        let is_match = compute();
        self.known[self.next] = Some(TextAnswer { id, is_match });
        self.next ^= 1;
        is_match
    }
}
