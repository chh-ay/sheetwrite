//! Borrowed read runs: one column segment of cell storage, read by index
//! without touching the directories again.

use std::ops::Range;

use super::paged::{all_bits, bit, DirtyView};
use super::{dense_resolved, dense_source, CellStorage, RawCells, StyledCell, CALCULATED};
use crate::derived::{decode_cell, ABSENT_TAG};
use crate::types::KIND_EMPTY;

/// A borrowed column segment bounded by its source page or column, and for
/// paged storage also by its dirty and calculated blocks. Indices are absolute
/// and valid only inside `start..end`. Creating a run allocates nothing and
/// indexes each directory once; paged cells then read by row offset.
#[derive(Clone, Copy)]
pub(crate) struct CellRun<'a> {
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// First cell index of the clean page, dirty block and calculated block.
    pub(super) source_base: usize,
    pub(super) dirty_base: usize,
    pub(super) calculated_base: usize,
    pub(super) kinds: &'a [u8],
    pub(super) payloads: &'a [u64],
    pub(super) styles: &'a [u32],
    /// Paged load bits; `None` with empty slices is a page without clean values.
    pub(super) loaded: Option<&'a [u64]>,
    pub(super) is_dense: bool,
    /// A local sheet's run: every cell is loaded, absent pages read empty.
    pub(super) is_local: bool,
    pub(super) dirty: Option<DirtyView<'a>>,
    /// The page's calculated values; empty when it has none.
    pub(super) calculated: &'a [u64],
}

impl CellStorage {
    /// How many cells [`Self::persisted_coordinates`] has.
    pub(crate) fn persisted_count(&self) -> usize {
        self.paged.as_ref().map_or_else(
            || {
                let cells = self.kind.iter().zip(&self.style);
                let persisted = cells
                    .filter(|(kind, style)| **kind & !CALCULATED != KIND_EMPTY || **style != 0);
                persisted.count()
            },
            |paged| paged.persisted_cells().count(),
        )
    }

    pub(crate) fn holds_value(&self, row: usize, column: usize) -> bool {
        self.contains_cell(row, column) && self.kind_at(self.index(row, column)) != KIND_EMPTY
    }

    /// How many loaded cells of these rows and columns have content or a format of
    /// their own. Calculated values that spill into empty cells don't count.
    pub(crate) fn stored_cells(&self, rows: Range<usize>, columns: Range<usize>) -> usize {
        let rows_here = rows.start..rows.end.min(self.row_count);
        if rows_here.is_empty() {
            return 0;
        }

        (columns.start..columns.end.min(self.n_cols))
            .map(|column| {
                let first = self.index(rows_here.start, column);
                let end = first + rows_here.len();
                let run_from = |start: usize| (start < end).then(|| self.tile_run(start, end));
                std::iter::successors(run_from(first), |run| run_from(run.end))
                    .map(|run| run.stored_cells())
                    .sum::<usize>()
            })
            .sum()
    }

    /// The rows of `rows` whose cell in `column` holds a value, ascending. Pages
    /// without any are skipped whole. Rows past the sheet's end hold none.
    pub(crate) fn filled_rows(
        &self,
        column: usize,
        rows: Range<usize>,
    ) -> impl Iterator<Item = usize> + '_ {
        self.used_cells(column, rows)
            .filter(|(_, cell)| cell.kind != KIND_EMPTY)
            .map(|(row, _)| row)
    }

    /// Whether the cells of these rows are all loaded and blank, as far as one look at their
    /// kinds tells. `false` also where edits or calculated values lie apart from them.
    pub(crate) fn is_seen_blank(&self, column: usize, rows: Range<usize>) -> bool {
        debug_assert!(
            column < self.n_cols() && rows.end <= self.row_count(),
            "the rows are in the sheet"
        );
        let base = self.column_start(column);
        let run = self.tile_run(base + rows.start, base + rows.end);
        if run.end < base + rows.end {
            return false;
        }
        if run.is_blank() {
            return run.is_local;
        }

        let is_whole =
            run.is_dense || run.is_local && run.dirty.is_none() && run.calculated.is_empty();
        let first = run.start - run.source_base;
        let kinds = run.kinds.get(first..first + rows.len());
        // Without an early end, the compiler compares many cells at once.
        let are_empty = |cells: &[u8]| cells.iter().fold(0, |seen, kind| seen | kind) == KIND_EMPTY;
        is_whole && kinds.is_some_and(are_empty)
    }

    /// The cells of `column` in `rows` that show a value or have a style, with
    /// their rows, ascending. Pages without any are skipped whole.
    pub(crate) fn used_cells(
        &self,
        column: usize,
        rows: Range<usize>,
    ) -> impl Iterator<Item = (usize, StyledCell)> + '_ {
        let base = self.column_start(column);
        let end = if column < self.n_cols() {
            base + rows.end.min(self.row_count())
        } else {
            base
        };
        let run_from = move |start: usize| (start < end).then(|| self.tile_run(start, end));

        std::iter::successors(run_from(base + rows.start), move |run| run_from(run.end))
            .filter(|run| !run.is_blank())
            .flat_map(move |run| {
                (run.start..run.end).map(move |index| (index - base, run.resolved_cell(index)))
            })
            .filter(|(_, cell)| cell.kind != KIND_EMPTY || cell.style != 0)
    }
}

impl CellRun<'_> {
    /// Whether the run's blocks show that it holds nothing, without a look at its cells.
    const fn is_blank(&self) -> bool {
        !self.is_dense
            && self.kinds.is_empty()
            && self.dirty.is_none()
            && self.calculated.is_empty()
    }

    #[inline]
    fn dirty_cell(&self, index: usize) -> Option<StyledCell> {
        let cell = self.dirty?.get(index - self.dirty_base)?;
        Some(StyledCell {
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
        })
    }

    #[inline]
    fn calculated_cell(&self, index: usize) -> Option<(u8, u64)> {
        let value = *self.calculated.get(index - self.calculated_base)?;
        (value != ABSENT_TAG).then(|| decode_cell(value))
    }

    #[inline]
    pub(crate) const fn contains(&self, index: usize) -> bool {
        index >= self.start && index < self.end
    }

    /// Clean resident state, after the dirty overlay has been ruled out.
    #[inline]
    fn clean_loaded(&self, index: usize) -> bool {
        self.is_dense
            || self.is_local
            || self
                .loaded
                .is_some_and(|bits| bit(bits, index - self.source_base))
    }

    #[inline]
    pub(crate) fn is_loaded(&self, index: usize) -> bool {
        debug_assert!(self.contains(index), "index outside the run");
        self.clean_loaded(index) || self.dirty_cell(index).is_some()
    }

    /// A paged cell's source scalar and style, or `None` when unloaded.
    #[inline]
    fn paged_source(&self, index: usize) -> Option<StyledCell> {
        debug_assert!(
            !self.is_dense && self.contains(index),
            "index outside the paged run"
        );
        if let Some(cell) = self.dirty_cell(index) {
            return Some(cell);
        }

        if !self.clean_loaded(index) {
            return None;
        }

        if self.kinds.is_empty() {
            return Some(StyledCell::EMPTY);
        }

        let offset = index - self.source_base;
        Some(StyledCell {
            kind: self.kinds[offset],
            payload: self.payloads[offset],
            style: self.styles[offset],
        })
    }

    /// Reads a paged resolved scalar, style and residency.
    #[inline]
    pub(super) fn paged_cell(&self, index: usize) -> Option<StyledCell> {
        let source = self.paged_source(index)?;
        let (kind, payload) = self
            .calculated_cell(index)
            .unwrap_or((source.kind, source.payload));
        Some(StyledCell {
            kind,
            payload,
            style: source.style,
        })
    }

    /// A paged run's clean kinds and payloads, when every cell is loaded and
    /// none holds an edit or a calculated value. A local sheet's run without
    /// a page is all empty cells: `Some` with empty slices.
    pub(crate) fn clean_sources(&self) -> Option<RawCells<'_>> {
        if self.is_dense {
            return None;
        }
        // A dirty or calculated block can cover rows outside this run, so
        // test each cell of the run, not only whether a block exists.
        let mut cells = self.start..self.end;
        if self.dirty.is_some() && cells.any(|index| self.dirty_cell(index).is_some()) {
            return None;
        }
        let mut cells = self.start..self.end;
        if !self.calculated.is_empty() && cells.any(|index| self.calculated_cell(index).is_some()) {
            return None;
        }
        if self.kinds.is_empty() {
            return self.is_local.then_some(RawCells {
                kinds: &[],
                payloads: &[],
            });
        }
        let offset = self.start - self.source_base;
        let span = self.end - self.start;
        if !self.is_local && !self.loaded.is_some_and(|bits| all_bits(bits, offset, span)) {
            return None;
        }
        Some(RawCells {
            kinds: &self.kinds[offset..offset + span],
            payloads: &self.payloads[offset..offset + span],
        })
    }

    /// How many of the run's cells have content or a format of their own.
    fn stored_cells(&self) -> usize {
        let is_stored = |kind: u8, style: u32| kind & !CALCULATED != KIND_EMPTY || style != 0;
        if self.dirty.is_some() {
            return (self.start..self.end)
                .filter_map(|index| self.paged_source(index))
                .filter(|cell| is_stored(cell.kind, cell.style))
                .count();
        }
        if self.kinds.is_empty() {
            return 0;
        }

        let offset = self.start - self.source_base;
        let cells = offset..offset + (self.end - self.start);
        self.kinds[cells.clone()]
            .iter()
            .zip(&self.styles[cells])
            .filter(|&(&kind, &style)| is_stored(kind, style))
            .count()
    }

    /// Writes the cells of a local sheet's run into the slots of a dense column,
    /// which are empty. Returns how many of them hold a calculated value.
    pub(super) fn copy_to_dense(
        &self,
        kinds: &mut [u8],
        payloads: &mut [u64],
        styles: &mut [u32],
    ) -> usize {
        debug_assert!(
            self.is_local && self.dirty.is_none(),
            "a local sheet's cells are all loaded and saved"
        );

        if !self.kinds.is_empty() {
            let offset = self.start - self.source_base;
            let cells = offset..offset + (self.end - self.start);
            kinds.copy_from_slice(&self.kinds[cells.clone()]);
            payloads.copy_from_slice(&self.payloads[cells.clone()]);
            styles.copy_from_slice(&self.styles[cells]);
        }

        if self.calculated.is_empty() {
            return 0;
        }

        let offset = self.start - self.calculated_base;
        let mut calculated_cells = 0;
        for ((kind, payload), &value) in kinds
            .iter_mut()
            .zip(payloads)
            .zip(&self.calculated[offset..])
        {
            if value != ABSENT_TAG {
                *kind |= CALCULATED;
                *payload = value;
                calculated_cells += 1;
            }
        }

        calculated_cells
    }

    /// Visits every cell of a paged run; `None` marks an unloaded cell. Dense
    /// render loops use [`super::CellStorage::dense_column`] instead.
    pub(crate) fn visit_paged(&self, mut visit: impl FnMut(usize, Option<StyledCell>)) {
        debug_assert!(!self.is_dense, "a dense run has no pages to visit");
        for index in self.start..self.end {
            visit(index, self.paged_cell(index));
        }
    }

    #[inline]
    pub(crate) fn source(&self, index: usize) -> (u8, u64) {
        debug_assert!(self.contains(index), "index outside the run");
        if self.is_dense {
            return dense_source(self.kinds[index], self.payloads[index]);
        }

        self.paged_source(index)
            .map_or((KIND_EMPTY, 0), |cell| (cell.kind, cell.payload))
    }

    /// [`Self::resolved`] with the cell's style.
    #[inline]
    fn resolved_cell(&self, index: usize) -> StyledCell {
        if !self.is_dense {
            return self.paged_cell(index).unwrap_or(StyledCell::EMPTY);
        }

        let (kind, payload) = self.resolved(index);
        StyledCell {
            kind,
            payload,
            style: self.styles[index],
        }
    }

    /// Literal sources win; a calculated slot exists only over empty or formula
    /// sources, so it needs no source discriminator check. Unloaded cells
    /// resolve as empty and callers must report loading before reading them.
    #[inline]
    pub(crate) fn resolved(&self, index: usize) -> (u8, u64) {
        debug_assert!(self.contains(index), "index outside the run");
        if self.is_dense {
            return dense_resolved(self.kinds[index], self.payloads[index]);
        }

        self.paged_cell(index)
            .map_or((KIND_EMPTY, 0), |cell| (cell.kind, cell.payload))
    }
}
