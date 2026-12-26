use sheetwrite_base::place::Area;

use crate::convert::u32_from_usize;
use crate::sheet::sheet_handle::SheetHandle;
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
    pub(super) fn attach(&self, store: &mut CellStore, sheet: SheetHandle) {
        if self.rows.is_empty() {
            return;
        }

        if self.filtered_areas.is_empty() {
            store.set_row_visibility(sheet.raw(), self.rows.as_flattened(), None);
            return;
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
            .collect();
        store.set_row_visibility(sheet.raw(), by_hand.as_flattened(), Some(kept));
    }

    fn is_filtered(&self, row: u32) -> bool {
        let mut areas = self.filtered_areas.iter();
        areas.any(|area| (area.first().row.index()..=area.last().row.index()).contains(&row))
    }
}
