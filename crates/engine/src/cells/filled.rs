use std::ops::Range;

use super::{CellStorage, CALCULATED};
use crate::types::KIND_EMPTY;

pub(super) fn count_set(kinds: &[u8], styles: &[u32]) -> usize {
    let cells = kinds.iter().zip(styles);
    let set = cells.filter(|(kind, style)| **kind & !CALCULATED != KIND_EMPTY || **style != 0);
    set.count()
}

/// How many kinds the search for the last filled cell looks at in one step.
const SEARCH_STEP: usize = 256;

/// The length of `kinds` without the empty cells at its end, rounded up to a
/// whole step from there.
fn filled_length(kinds: &[u8]) -> usize {
    let is_empty = |step: &&[u8]| step.iter().fold(0, |seen, kind| seen | (kind ^ KIND_EMPTY)) == 0;
    let empty_steps = kinds.rchunks(SEARCH_STEP).take_while(is_empty).count();
    kinds.len().saturating_sub(empty_steps * SEARCH_STEP)
}

impl CellStorage {
    /// The end of `rows` without those after which `columns` hold nothing: no
    /// value, formula or spilled value. It may be a few rows late. Both must lie
    /// in the sheet. A sheet with a datasource gives the end of `rows`, because
    /// a cell that isn't loaded may hold something.
    pub(crate) fn held_end(&self, columns: Range<usize>, rows: Range<usize>) -> usize {
        match &self.paged {
            Some(paged) if !paged.to_come.is_empty() => rows.end,
            Some(paged) => columns
                .map(|column| paged.pages_end(column))
                .max()
                .map_or(rows.start, |end| end.clamp(rows.start, rows.end)),
            None => columns.fold(rows.start, |end, column| {
                let kinds = &self.kind[self.index(end, column)..self.index(rows.end, column)];
                end + filled_length(kinds)
            }),
        }
    }

    /// [`Self::held_end`] for `columns`: their end without those that hold
    /// nothing in `rows`.
    pub(crate) fn held_columns_end(&self, columns: Range<usize>, rows: Range<usize>) -> usize {
        let last = match &self.paged {
            Some(paged) if !paged.to_come.is_empty() => return columns.end,
            Some(paged) => columns.end.min(paged.columns_end()).max(columns.start),
            None => columns.end,
        };
        let is_held = |column: usize| {
            if let Some(paged) = &self.paged {
                return paged.pages_end(column) > rows.start;
            }

            let kinds = &self.kind[self.index(rows.start, column)..self.index(rows.end, column)];
            kinds.iter().any(|&kind| kind != KIND_EMPTY)
        };
        (columns.start..last)
            .rfind(|&column| is_held(column))
            .map_or(columns.start, |column| column + 1)
    }

    /// How many cells of a sheet without edits have a value of their own or a style. What a formula
    /// or pivot shows doesn't count.
    pub(crate) fn count_set(&self) -> usize {
        self.paged.as_ref().map_or_else(
            || count_set(&self.kind, &self.style),
            |paged| paged.count_set(),
        )
    }
}
