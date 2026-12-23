//! Jumps over what a walk is done with. Ranges that overlap, such as `A$1:A5` in
//! every row, meet the same formulas again and again, and a cell in the middle
//! of them meets the same ranges: without the jumps, a walk takes time with the
//! square of the rows.

use crate::convert::{u32_from_usize, usize_from_u32};

/// The positions of a list that a walk is done with.
#[derive(Default)]
pub(super) struct Passed {
    /// For each position, itself or a later one with only passed positions in
    /// between. Empty until the first position is passed.
    next: Vec<u32>,
}

impl Passed {
    /// Marks `position` of a list of `count`.
    pub(super) fn pass(&mut self, position: usize, count: usize) {
        if self.next.is_empty() {
            self.next = (0..=u32_from_usize(count)).collect();
        }
        self.next[position] = u32_from_usize(position + 1);
    }

    /// The first position from `position` on that isn't passed, or the length
    /// of the list. Shortens the way for the next call.
    pub(super) fn first_from(&mut self, mut position: usize) -> usize {
        while let Some(&step) = self.next.get(position) {
            let next = usize_from_u32(step);
            if next == position {
                break;
            }
            self.next[position] = self.next[next];
            position = next;
        }
        position
    }
}
