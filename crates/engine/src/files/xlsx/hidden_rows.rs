use sheetwrite_base::{Area, Axis, Lines};
use sheetwrite_document::{LineRuns, RowPatch, RowSettings};

use crate::convert::u32_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;

/// The rows that the filters of a sheet hide. SUBTOTAL and AGGREGATE treat them differently from
/// those that a person hides, but a file marks both alike: as in Excel, those in `areas` count as
/// filtered. They are taken out of the hidden `rows`.
pub(super) fn take_filtered_rows(
    rows: &mut LineRuns<RowSettings>,
    areas: &[Area],
) -> LineRuns<RowPatch> {
    let in_areas = areas
        .iter()
        .flat_map(|area| rows.iter_in(area.lines(Axis::Row)));
    let hidden = in_areas.filter(|(_, its)| its.is_hidden);
    let lines: Vec<Lines> = hidden.map(|(lines, _)| lines).collect();

    let not_by_hand = RowPatch {
        is_hidden: Some(false),
        ..RowPatch::default()
    };
    let filtered = LineRuns::alike(lines, not_by_hand);
    rows.change(&filtered);
    filtered
}

/// Returns `false` when the store doesn't take them.
pub(super) fn filter_rows(
    store: &mut CellStore,
    sheet: SheetHandle,
    filtered: &LineRuns<RowPatch>,
) -> bool {
    if filtered.is_empty() {
        return true;
    }

    let row_count = u32_from_usize(store.sheets[sheet].cells.row_count());
    let kept: Vec<u32> = (0..row_count)
        .filter(|&row| filtered.get(row).is_none())
        .collect();
    store.set_filtered_rows(sheet.raw(), Some(&kept))
}
