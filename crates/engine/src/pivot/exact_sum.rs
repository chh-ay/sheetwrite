/// This is 2^1022. Partials stay below it, so a two-sum of two partials stays below 2^1024 and
/// never overflows.
const CARRY_UNIT: f64 = f64::from_bits(0x7FD0_0000_0000_0000);
/// The partials add less than one unit, and 4 units are 2^1024, the end of the number range.
const MAX_FINITE_CARRY: u64 = 4;
/// Sums of whole numbers keep one partial and short sums of decimal fractions two, so they need no
/// heap block.
const INLINE_PARTIALS: usize = 2;

/// Adds and removes finite numbers in any order and rounds once when read, with Shewchuk's
/// nonoverlapping partials as in Python's `math.fsum`. After any edits the sum is bit for bit the
/// sum of a fresh build. `PIVOTBY` rounds after each row instead, which depends on the row order,
/// so the two sums can differ.
#[derive(Default)]
pub(super) struct ExactSum {
    /// Nonzero partials come first, in increasing magnitude. This is unused while `spilled` holds
    /// the sum.
    inline: [f64; INLINE_PARTIALS],
    pub(super) spilled: Option<Box<SpilledSum>>,
}

/// A sum spills with more partials than fit inline, or past one carry unit.
pub(super) struct SpilledSum {
    partials: Vec<f64>,
    /// The partials do not hold these signed carry units.
    carry: i64,
}

fn inline_partials(partials: &[f64]) -> [f64; INLINE_PARTIALS] {
    let mut inline = [0.0; INLINE_PARTIALS];
    inline[..partials.len()].copy_from_slice(partials);
    inline
}

impl ExactSum {
    /// This is inline at both callers, for the reason given on `Partial::update`.
    #[inline(always)]
    pub(super) fn add(&mut self, number: f64) {
        // Sums of whole numbers keep one partial and add without a rounding error, so they skip the
        // general path.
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

            if *carry == 0 && count <= INLINE_PARTIALS {
                self.inline = inline_partials(partials);
                self.spilled = None;
            }
            return;
        }

        // The addition may add one partial.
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

    /// The result equals adding the numbers of `other` one by one.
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

    /// The sum is rounded once to the nearest number, ties to even. Past the number range it is
    /// infinite, which shows `#NUM!`.
    pub(super) fn value(&self) -> f64 {
        let Some(spilled) = &self.spilled else {
            return round_partials(&self.inline[..self.inline_count()]);
        };
        if spilled.carry == 0 {
            return round_partials(&spilled.partials);
        }
        if spilled.carry.unsigned_abs() > MAX_FINITE_CARRY {
            return f64::INFINITY.copysign(spilled.carry as f64);
        }

        // The carry comes back one unit at a time: the running sum moves monotonically to the
        // result, so no step overflows unless the result does.
        let unit = CARRY_UNIT.copysign(spilled.carry as f64);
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

    pub(super) fn retained_bytes(&self) -> usize {
        self.spilled.as_ref().map_or(0, |spilled| {
            size_of::<SpilledSum>() + spilled.partials.capacity() * size_of::<f64>()
        })
    }
}

/// Whole carry units move into `carry`. The new count is at most `start_count + 1`, so `partials`
/// needs one spare slot.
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

        // The rest of the top partial is added to the lower ones again, so the partials stay
        // nonoverlapping and below one unit.
        addend = high;
    }
}

/// Each subtraction is exact: the unit is a multiple of the ulp of `number`, and the difference is
/// smaller than `number`.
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

/// Knuth's two-sum gives the rounded sum and its exact rounding error, and needs no magnitude
/// order.
fn two_sum(left: f64, right: f64) -> (f64, f64) {
    let sum = left + right;
    let right_rounded = sum - left;
    let left_rounded = sum - right_rounded;
    (sum, (left - left_rounded) + (right - right_rounded))
}

/// The nonzero rounding errors replace the partials in increasing magnitude. Returns their count
/// and the rounded top, which is not stored.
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

/// The partials are nonoverlapping and in increasing magnitude.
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

    // `low` is half an ulp at most. When it is exactly half and the next partial has the same sign,
    // the exact sum lies past the tie: round away from `high`.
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
