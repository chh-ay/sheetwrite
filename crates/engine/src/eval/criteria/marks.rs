//! One criterion over the rows of one column: how many match, or which.

use crate::calc::CmpOp;
use crate::cells::{payload_num, payload_str_id};
use crate::types::{FormulaError, Value, KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};

use super::super::cells::{ColumnRows, ValueSlice};
use super::super::equal_numbers::NumberBand;
use super::Criterion;

/// The exponent bits of an `f64`, all set for an infinity or NaN.
const EXPONENT_BITS: u64 = 0x7FF0_0000_0000_0000;

impl Criterion {
    /// How many of `count` rows match.
    #[inline]
    pub(super) fn count(&self, rows: ColumnRows<'_>, count: usize) -> usize {
        match rows {
            ColumnRows::Each(values) => {
                let (kinds, payloads) = values.kinds_and_payloads();
                self.count_numbers(kinds, payloads)
                    .unwrap_or_else(|| self.count_cells(values))
            }
            ColumnRows::Same(value) if self.matches(value) => count,
            ColumnRows::Same(_) => 0,
        }
    }

    #[inline(never)]
    fn count_cells(&self, values: ValueSlice<'_>) -> usize {
        let (kinds, payloads) = values.kinds_and_payloads();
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
    NumberBand { low, high }: NumberBand,
    kinds: &[u8],
    payloads: &[u64],
    marks: &mut [u8],
) -> bool {
    // One loop per operator keeps the operator match out of the loop.
    let cells = (kinds, payloads, marks);
    match op {
        CmpOp::Eq => mark_numbers_where(cells, |number| number >= low && number <= high),
        CmpOp::Ne => mark_numbers_where(cells, |number| number < low || number > high),
        CmpOp::Lt => mark_numbers_where(cells, |number| number < low),
        CmpOp::Le => mark_numbers_where(cells, |number| number <= high),
        CmpOp::Gt => mark_numbers_where(cells, |number| number > high),
        CmpOp::Ge => mark_numbers_where(cells, |number| number >= low),
    }
}

#[inline]
fn mark_numbers_where(
    (kinds, payloads, marks): (&[u8], &[u64], &mut [u8]),
    matches: impl Fn(f64) -> bool,
) -> bool {
    let mut has_others = false;
    for ((mark, &kind), &payload) in marks.iter_mut().zip(kinds).zip(payloads) {
        let is_other = !is_finite_number(kind, payload);
        has_others |= is_other;
        *mark &= u8::from(matches(f64::from_bits(payload)) | is_other);
    }
    has_others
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
