//! The exact sum a pivot's SUM and AVERAGE keep per cell, so that adding and
//! removing rows in any order reads the same as a fresh build.

/// One carry unit, 2^1022. Partials stay below it, so a two-sum of two
/// partials stays below 2^1024 and never overflows.
use crate::convert::f64_nearest_from_i64;

const CARRY_UNIT: f64 = f64::from_bits(0x7FD0_0000_0000_0000);
/// A sum of numbers past this many carry units is past the number range:
/// the partials add less than one unit, and 4 units are 2^1024.
const MAX_FINITE_CARRY: u64 = 4;
/// Sums of whole numbers keep one partial and short sums of decimal
/// fractions two, so they need no heap block; long fractional sums spill.
const INLINE_PARTIALS: usize = 2;

/// The exact sum of finite numbers, which adds and removes them in any order
/// and rounds once when read: Shewchuk's nonoverlapping partials, as in
/// Python's `math.fsum`. A removal subtracts exactly, so after any edits the
/// sum is bit for bit the sum of a fresh build.
///
/// `PIVOTBY` rounds after each row instead. That result depends on the row
/// order, which an incremental cache cannot replay once it removes a row,
/// so the two sums can differ; the pivot's is the correctly rounded one.
#[derive(Default)]
pub(super) struct ExactSum {
    /// Nonzero partials in increasing magnitude, then zeros. Unused while
    /// `spilled` holds the sum.
    inline: [f64; INLINE_PARTIALS],
    /// The heap form, once the sum outgrows `inline`.
    pub(super) spilled: Option<Box<SpilledSum>>,
}

/// A sum with more partials than fit inline, or past one carry unit.
pub(super) struct SpilledSum {
    partials: Vec<f64>,
    /// Signed carry units that the partials do not hold.
    carry: i64,
}

/// `partials` as the inline form: padded with zeros.
fn inline_partials(partials: &[f64]) -> [f64; INLINE_PARTIALS] {
    let mut inline = [0.0; INLINE_PARTIALS];
    inline[..partials.len()].copy_from_slice(partials);
    inline
}

impl ExactSum {
    /// Adds `number` exactly.
    // Inline at both callers (a row update and a build's merge), for the
    // reason given on `Partial::update`.
    #[inline(always)]
    pub(super) fn add(&mut self, number: f64) {
        // Sums of whole numbers keep one partial and add without a rounding
        // error, so they skip the general path.
        if self.spilled.is_none() && self.inline[1] == 0.0 {
            let (sum, error) = two_sum(self.inline[0], number);
            if error == 0.0 && sum.abs() < CARRY_UNIT {
                self.inline[0] = sum;
                return;
            }
        }

        if let Some(spilled) = &mut self.spilled {
            let SpilledSum { partials, carry } = &mut **spilled;
            let start_count = partials.len();
            partials.push(0.0);
            let count = grow_partials(partials, start_count, number, carry);
            partials.truncate(count);

            // Release the heap block once the sum fits inline again.
            if *carry == 0 && count <= INLINE_PARTIALS {
                self.inline = inline_partials(partials);
                self.spilled = None;
            }
            return;
        }

        // One spare slot for the partial that the addition may add.
        let mut partials = [0.0; INLINE_PARTIALS + 1];
        partials[..INLINE_PARTIALS].copy_from_slice(&self.inline);
        let mut carry = 0;
        let count = grow_partials(&mut partials, self.inline_count(), number, &mut carry);
        if carry == 0 && count <= INLINE_PARTIALS {
            self.inline = inline_partials(&partials[..count]);
        } else {
            self.spilled = Some(Box::new(SpilledSum {
                partials: partials[..count].to_vec(),
                carry,
            }));
        }
    }

    /// Adds the exact sum `other` holds, so the result equals adding its
    /// numbers one by one.
    pub(super) fn merge(&mut self, other: &Self) {
        let partials = match &other.spilled {
            Some(spilled) => spilled.partials.as_slice(),
            None => &other.inline[..other.inline_count()],
        };
        for &partial in partials {
            self.add(partial);
        }
        let carry = other.spilled.as_ref().map_or(0, |spilled| spilled.carry);
        if carry != 0 {
            let inline = &self.inline;
            let target = self.spilled.get_or_insert_with(|| {
                let count = inline.iter().take_while(|&&partial| partial != 0.0).count();
                Box::new(SpilledSum {
                    partials: inline[..count].to_vec(),
                    carry: 0,
                })
            });
            target.carry += carry;
        }
    }

    fn inline_count(&self) -> usize {
        self.inline
            .iter()
            .take_while(|&&partial| partial != 0.0)
            .count()
    }

    /// The sum rounded once to the nearest number, ties to even. A sum past
    /// the number range is infinite, which shows `#NUM!`, as a `PIVOTBY`
    /// sum that overflows does.
    pub(super) fn value(&self) -> f64 {
        let Some(spilled) = &self.spilled else {
            return round_partials(&self.inline[..self.inline_count()]);
        };
        if spilled.carry == 0 {
            return round_partials(&spilled.partials);
        }
        if spilled.carry.unsigned_abs() > MAX_FINITE_CARRY {
            return f64::INFINITY.copysign(f64_nearest_from_i64(spilled.carry));
        }

        // Add the carry back one unit at a time. The running sum moves
        // monotonically from the partials to the result, so no step
        // overflows unless the result does. The copy is rare: only a sum
        // past one carry unit (2^1022) reads this path, and only numbers near
        // the overflow limit reach it.
        let unit = CARRY_UNIT.copysign(f64_nearest_from_i64(spilled.carry));
        let mut partials = spilled.partials.clone();
        for _ in 0..spilled.carry.unsigned_abs() {
            let start_count = partials.len();
            let (count, high) = two_sum_partials(&mut partials, start_count, unit);
            if !high.is_finite() {
                return f64::INFINITY.copysign(unit);
            }
            partials.truncate(count);
            if high != 0.0 {
                partials.push(high);
            }
        }
        round_partials(&partials)
    }

    /// The heap bytes a spilled sum holds; an inline sum holds none.
    pub(super) fn retained_bytes(&self) -> usize {
        self.spilled.as_ref().map_or(0, |spilled| {
            size_of::<SpilledSum>() + spilled.partials.capacity() * size_of::<f64>()
        })
    }
}

/// Adds `number` exactly to the first `start_count` partials, and moves whole
/// carry units into `carry`. Returns the new partial count, at most
/// `start_count + 1`, so `partials` needs one spare slot.
fn grow_partials(partials: &mut [f64], start_count: usize, number: f64, carry: &mut i64) -> usize {
    let mut count = start_count;
    let mut addend = number;
    loop {
        *carry += take_carry_units(&mut addend);
        let (kept, high) = two_sum_partials(partials, count, addend);
        count = kept;
        if high.abs() < CARRY_UNIT {
            if high != 0.0 {
                partials[count] = high;
                count += 1;
            }
            return count;
        }

        // The top partial reached a carry unit. Move the units out and add
        // the rest to the lower partials again, so the partials stay
        // nonoverlapping and below one unit.
        addend = high;
    }
}

/// Moves the whole carry units out of `number` and returns their signed
/// count. Each subtraction is exact: the unit is a multiple of the ulp of
/// `number`, and the difference is smaller than `number`.
#[expect(
    clippy::while_float,
    reason = "each step takes one whole unit off `number` exactly, so its size falls below the unit"
)]
fn take_carry_units(number: &mut f64) -> i64 {
    let mut units = 0;
    while number.abs() >= CARRY_UNIT {
        let unit = CARRY_UNIT.copysign(*number);
        *number -= unit;
        units += if unit > 0.0 { 1 } else { -1 };
    }
    units
}

/// `a + b` rounded, and its exact rounding error (Knuth's two-sum, which
/// needs no magnitude order).
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let b_rounded = sum - a;
    let a_rounded = sum - b_rounded;
    (sum, (a - a_rounded) + (b - b_rounded))
}

/// Adds `addend` to the first `count` partials with error-free two-sums.
/// The nonzero rounding errors replace the partials in increasing
/// magnitude; returns their count and the rounded top, which is not stored.
fn two_sum_partials(partials: &mut [f64], count: usize, addend: f64) -> (usize, f64) {
    let mut high = addend;
    let mut kept = 0;
    for index in 0..count {
        let (sum, error) = two_sum(high, partials[index]);
        if error != 0.0 {
            partials[kept] = error;
            kept += 1;
        }
        high = sum;
    }
    (kept, high)
}

/// Rounds the exact sum of nonoverlapping `partials` in increasing
/// magnitude once, ties to even, as Python's `math.fsum` does.
fn round_partials(partials: &[f64]) -> f64 {
    let Some((&top, lower)) = partials.split_last() else {
        return 0.0;
    };
    let mut high = top;
    let mut low = 0.0;
    let mut remaining = lower.len();
    while remaining > 0 {
        remaining -= 1;
        let previous = high;
        high = previous + lower[remaining];
        low = lower[remaining] - (high - previous);
        if low != 0.0 {
            break;
        }
    }

    // `high + low` is exact, so `low` is half an ulp at most. When it is
    // exactly half an ulp and the next partial has the same sign, the
    // exact sum lies past the tie: round away from `high`.
    if remaining > 0
        && ((low < 0.0 && lower[remaining - 1] < 0.0) || (low > 0.0 && lower[remaining - 1] > 0.0))
    {
        let doubled = low * 2.0;
        let rounded = high + doubled;
        if doubled == rounded - high {
            high = rounded;
        }
    }
    high
}
