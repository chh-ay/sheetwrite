//! Who reads any cell of a range, without a lookup for each cell.

use super::*;
use crate::convert::usize_from_u32;
use crate::eval::ranges_intersect;

impl ExactBand {
    fn readers_between(&self, row_start: u32, row_end: u32) -> &[FormulaId] {
        let readers_before = |source: usize| {
            source
                .checked_sub(1)
                .and_then(|previous| self.sources.get(previous))
                .map_or(0, |&(_, end)| usize_from_u32(end))
        };
        let first = self.sources.partition_point(|&(row, _)| row < row_start);
        let end = self.sources.partition_point(|&(row, _)| row <= row_end);
        self.readers
            .get(readers_before(first)..readers_before(end))
            .unwrap_or_default()
    }
}

impl DepIndex {
    /// One reader list for each row band that `range` meets.
    pub(super) fn exact_readers_in(
        &self,
        range: CellRange,
        column: u32,
    ) -> impl Iterator<Item = &[FormulaId]> + '_ {
        let bands = self
            .exact
            .binary_search_by_key(&(range.sheet, column), |stored| {
                (stored.sheet, stored.column)
            })
            .map_or(&[][..], |position| &self.exact[position].bands);
        let first = bands.partition_point(|band| {
            band.band < range.row_start.div_euclid(FORMULA_INDEX_PAGE_ROWS)
        });
        bands[first..]
            .iter()
            .take_while(move |band| band.band <= range.row_end.div_euclid(FORMULA_INDEX_PAGE_ROWS))
            .map(move |band| band.readers_between(range.row_start, range.row_end))
    }

    pub(super) fn groups_meeting(&self, range: CellRange) -> impl Iterator<Item = usize> + '_ {
        let intervals = self
            .range_sheets
            .get(range.sheet.index())
            .map_or(&[][..], |sheet| &sheet.row_intervals);
        let end = intervals.partition_point(|interval| interval.start <= range.row_end);
        // `max_end` covers every interval before it, so the walk back stops at
        // the first one that no earlier interval passes.
        intervals[..end]
            .iter()
            .rev()
            .take_while(move |interval| interval.max_end >= range.row_start)
            .map(|interval| interval.group)
            .filter(move |&group| {
                self.range_groups
                    .get(group)
                    .is_some_and(|stored| ranges_intersect(stored.range, range))
            })
    }
}
