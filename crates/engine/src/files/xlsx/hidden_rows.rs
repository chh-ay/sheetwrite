use sheetwrite_base::{Area, Axis, Lines};
use sheetwrite_document::{LineRuns, RowPatch};

use super::ImportError;
use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// SUBTOTAL and AGGREGATE treat rows that a filter hides differently from those that a person hides,
/// but a file marks both alike.
#[derive(Default)]
pub(super) struct HiddenRows {
    /// The first and last row of each run.
    pub(super) rows: Vec<[u32; 2]>,
    /// Hidden rows in these count as filtered, as in Excel.
    pub(super) filtered_areas: Vec<Area>,
}

impl HiddenRows {
    pub(super) fn attach(
        &self,
        store: &mut CellStore,
        sheet: SheetHandle,
    ) -> Result<(), ImportError> {
        if self.rows.is_empty() || self.hide_in(store, sheet) {
            Ok(())
        } else {
            let reason = "The hidden rows of a sheet would be lost.";
            Err(ImportError::Store(reason.to_owned()))
        }
    }

    /// Returns `false` when the store doesn't take them.
    fn hide_in(&self, store: &mut CellStore, sheet: SheetHandle) -> bool {
        if self.filtered_areas.is_empty() {
            return hide(store, sheet, self.rows.iter().copied());
        }

        let mut filtered = Vec::new();
        let mut by_hand = Vec::new();
        for row in self.rows.iter().flat_map(|[first, last]| *first..=*last) {
            if self.is_filtered(row) {
                filtered.push(row);
            } else {
                by_hand.push([row, row]);
            }
        }

        let mut left_out = filtered.into_iter().peekable();
        let kept = (0..u32_from_usize(store.sheets[sheet].cells.row_count()))
            .filter(|row| left_out.next_if_eq(row).is_none())
            .collect::<Vec<_>>();
        store.set_filtered_rows(sheet.raw(), Some(&kept)) && hide(store, sheet, by_hand.into_iter())
    }

    fn is_filtered(&self, row: u32) -> bool {
        let mut areas = self.filtered_areas.iter();
        areas.any(|area| (area.first().row.index()..=area.last().row.index()).contains(&row))
    }
}

fn hide(store: &mut CellStore, sheet: SheetHandle, runs: impl Iterator<Item = [u32; 2]>) -> bool {
    let hidden = RowPatch {
        is_hidden: Some(true),
        ..RowPatch::default()
    };
    let lines = runs.filter_map(|[first, last]| Lines::between(Axis::Row, first, last));
    store.change_rows(sheet, LineRuns::alike(lines, hidden))
}
