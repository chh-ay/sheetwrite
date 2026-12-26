use std::cell::Cell;
use std::ops::RangeInclusive;

use super::functions::refuses_logical_value;
use super::value::number_from_value;
use super::{EvalAt, EvalPass};
use crate::formula::Ast;
use crate::formula::Func;
use crate::store::CellStore;
use crate::value::types::EvalResult;
use crate::value::types::FormulaError;
use crate::value::types::FormulaResult;
use crate::value::types::Value;

/// `SplitMix64` increment and output mixers (Steele, Lea and Flood, 2014).
const GOLDEN_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_MULTIPLIER_1: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_MULTIPLIER_2: u64 = 0x94D0_49BB_1331_11EB;

/// The binary64 significand width, so every result is an exact multiple of 2^-53 and strictly below
/// 1.
const UNIT_BITS: u32 = 53;
const UNIT_SCALE: f64 = 1.0 / (1u64 << UNIT_BITS) as f64;

/// One word of state and a full 2^64 period. Any seed is valid, including zero, because the state
/// advances by an odd constant before mixing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub(crate) const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) const fn state(self) -> u64 {
        self.state
    }

    const fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GOLDEN_GAMMA);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(MIX_MULTIPLIER_1);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(MIX_MULTIPLIER_2);
        mixed ^ (mixed >> 31)
    }

    pub(crate) fn next_unit(&mut self) -> f64 {
        (self.next_u64() >> (u64::BITS - UNIT_BITS)) as f64 * UNIT_SCALE
    }
}

/// Evaluation borrows the store immutably, so the state lives in a `Cell`.
pub(crate) struct RandomSource(Cell<SplitMix64>);

impl RandomSource {
    pub(crate) const fn from_state(state: u64) -> Self {
        Self(Cell::new(SplitMix64::new(state)))
    }

    /// Memory release carries the state, so the replacement instance
    /// continues the same sequence.
    pub(crate) const fn state(&self) -> u64 {
        self.0.get().state()
    }

    pub(crate) fn next_seed(&self) -> u64 {
        let mut generator = self.0.get();
        let seed = generator.next_u64();
        self.0.set(generator);
        seed
    }

    /// Returns where the sequence was.
    pub(super) const fn replace_state(&self, state: u64) -> u64 {
        self.0.replace(SplitMix64::new(state)).state()
    }

    pub(crate) fn next_unit(&self) -> f64 {
        let mut generator = self.0.get();
        let unit = generator.next_unit();
        self.0.set(generator);
        unit
    }
}

/// RANDBETWEEN's integer bounds: Excel rounds `bottom` up and `top` down, and
/// rejects an empty interval with `#NUM!`.
fn integer_bounds(bottom: f64, top: f64) -> FormulaResult<RangeInclusive<f64>> {
    let (low, high) = (bottom.ceil(), top.floor());
    if low > high {
        return Err(FormulaError::Num);
    }

    Ok(low..=high)
}

/// An interval wider than binary64 can count is `#NUM!`; the `min` guards the one case where
/// rounding the scaled draw reaches `top + 1`.
pub(super) fn draw_between(unit: f64, bottom: f64, top: f64) -> Result<f64, FormulaError> {
    let span = top - bottom + 1.0;
    if !span.is_finite() {
        return Err(FormulaError::Num);
    }

    Ok((bottom + (unit * span).floor()).min(top))
}

impl CellStore {
    /// Arguments evaluate before the draw, so an argument error leaves the sequence untouched.
    pub(super) fn eval_random_func(
        &self,
        between: bool,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> EvalResult {
        let EvalAt { sheet, depth } = at;
        if !between {
            if !arguments.is_empty() {
                return Value::Error(FormulaError::Value);
            }
            return Value::number(self.random.next_unit());
        }

        let [bottom, top] = arguments else {
            return Value::Error(FormulaError::Value);
        };
        let bound = |index: usize, ast: &Ast, pass: &mut EvalPass<'_>| {
            match self.eval_ast(ast, sheet, pass, depth + 1) {
                // Excel rejects text that is empty, where the shared number
                // coercion would read zero.
                Value::Text(text) if text.trim().is_empty() => Err(FormulaError::Value),
                Value::Bool(_) if refuses_logical_value(Func::RandBetween, index) => {
                    Err(FormulaError::Value)
                }
                value @ (Value::Number(_)
                | Value::Text(_)
                | Value::Bool(_)
                | Value::Blank
                | Value::Error(_)) => number_from_value(&value),
            }
        };
        let bounds =
            bound(0, bottom, pass).and_then(|low| integer_bounds(low, bound(1, top, pass)?));

        match bounds
            .and_then(|range| draw_between(self.random.next_unit(), *range.start(), *range.end()))
        {
            Ok(value) => Value::number(value),
            Err(error) => Value::Error(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{draw_between, SplitMix64};
    use crate::value::types::FormulaError;

    const SAMPLE_DRAWS: usize = 10_000;

    #[test]
    fn randbetween_draws_every_integer_of_the_interval_and_nothing_else() {
        let mut generator = SplitMix64::new(7);
        let mut seen = [false; 5];
        for _ in 0..SAMPLE_DRAWS {
            let value = draw_between(generator.next_unit(), -2.0, 2.0).expect("finite interval");
            assert_eq!(value, value.trunc());
            seen[(value + 2.0) as usize] = true;
        }

        assert_eq!(seen, [true; 5]);
        assert_eq!(
            draw_between(0.5, -f64::MAX, f64::MAX),
            Err(FormulaError::Num)
        );
    }
}
