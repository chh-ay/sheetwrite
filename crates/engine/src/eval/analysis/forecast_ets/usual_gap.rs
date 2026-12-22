//! The gap Excel takes as a timeline's step. Uneven gaps go into bins, and
//! the step is the fullest bin's or, when no bin holds most gaps, that of
//! the bin with the most gaps near it.

use super::super::sorted_positions;
use crate::convert::{excel_integer, f64_from_usize};
use crate::types::{FormulaError, FormulaResult};

/// A bin's width as a share of the shortest gap.
const BIN_SHARE: f64 = 0.04;
const BIN_ROUNDING: f64 = 1e-9;

/// Bins this close count as near, as a share of the bin's own gap.
const NEAR_SHARE: f64 = 0.1;
const NEAR_ROUNDING: f64 = 1.0 + 1e-12;

/// With this many bins or fewer all gaps are alike, and the fullest decides.
const FEW_BINS: usize = 3;

/// A longest gap 160 times the shortest needs this many. Beyond that the most
/// common gap decides, so that two close dates can't ask for endless memory.
const BINS_MAX: f64 = 4_000.0;

/// The step of a timeline whose gaps, shortest first, are `gaps`; `#NUM!`
/// when they aren't alike and no more than half are near it.
pub(super) fn usual_gap(gaps: &[f64]) -> FormulaResult<f64> {
    let (Some(&shortest), Some(&longest)) = (gaps.first(), gaps.last()) else {
        return Err(FormulaError::Num);
    };

    if shortest == longest {
        return Ok(shortest);
    }

    let count = ((longest - shortest) / (BIN_SHARE * shortest)).floor() + 1.0;
    if count > BINS_MAX {
        return Ok(most_common(gaps));
    }

    let bins = Bins::new(gaps, shortest, (longest - shortest) / count, count)?;
    let chosen = bins.usual(gaps.len());
    if !bins.are_few() && bins.near(chosen) * 2 <= gaps.len() {
        return Err(FormulaError::Num);
    }

    let binned = gaps
        .get(bins.before[chosen]..bins.before[chosen + 1])
        .unwrap_or_default();

    Ok(match (binned.first(), binned.last()) {
        (Some(low), Some(high)) if low == high => *low,
        _ => bins.gap(chosen),
    })
}

struct Bins {
    shortest: f64,
    width: f64,
    /// How many gaps come before each bin, and in the end how many there are.
    before: Vec<usize>,
}

impl Bins {
    /// `count` bins of `width`, and one more for the longest gap.
    fn new(gaps: &[f64], shortest: f64, width: f64, count: f64) -> FormulaResult<Self> {
        let last = whole(count)?;
        let mut before = vec![0; last + 2];

        for gap in gaps {
            let bin = whole((gap - shortest) / width + BIN_ROUNDING)?.min(last);
            before[bin + 1] += 1;
        }

        for bin in 1..before.len() {
            before[bin] += before[bin - 1];
        }

        Ok(Self {
            shortest,
            width,
            before,
        })
    }

    const fn len(&self) -> usize {
        self.before.len() - 1
    }

    const fn are_few(&self) -> bool {
        self.len() <= FEW_BINS + 1
    }

    fn gap(&self, bin: usize) -> f64 {
        self.shortest + self.width * f64_from_usize(bin)
    }

    fn held(&self, bin: usize) -> usize {
        self.before[bin + 1] - self.before[bin]
    }

    /// How many gaps are in bins near `bin`, itself included.
    fn near(&self, bin: usize) -> usize {
        let bins_away = NEAR_SHARE * self.gap(bin) / self.width * NEAR_ROUNDING;
        let reach = whole(bins_away).unwrap_or(self.len());
        let end = (bin + reach + 1).min(self.len());

        self.before[end] - self.before[bin.saturating_sub(reach)]
    }

    /// Of equal bins, the one with the shorter gap.
    fn usual(&self, gaps: usize) -> usize {
        let fullest = self.highest(|bin| (self.held(bin), 0));
        if self.are_few() || self.held(fullest) * 2 > gaps {
            return fullest;
        }

        self.highest(|bin| (self.near(bin), self.held(bin)))
    }

    fn highest(&self, rank: impl Fn(usize) -> (usize, usize)) -> usize {
        (0..self.len()).fold(
            0,
            |best, bin| {
                if rank(bin) > rank(best) {
                    bin
                } else {
                    best
                }
            },
        )
    }
}

fn whole(number: f64) -> FormulaResult<usize> {
    usize::try_from(excel_integer(number)?).map_err(|_negative| FormulaError::Num)
}

fn most_common(gaps: &[f64]) -> f64 {
    let mut best: &[f64] = &[];

    for equal in gaps.chunk_by(|earlier, later| earlier == later) {
        if equal.len() > best.len() {
            best = equal;
        }
    }

    best.first().copied().unwrap_or(f64::NAN)
}

/// `gaps` with the shortest first.
pub(super) fn shortest_first(gaps: &[f64]) -> Vec<f64> {
    let order = sorted_positions(gaps.len(), &mut |left, right| {
        gaps[left].total_cmp(&gaps[right])
    });

    order.into_iter().map(|index| gaps[index]).collect()
}
