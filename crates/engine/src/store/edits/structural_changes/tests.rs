use crate::store::pivot_tests::{fixture, install, SUM};
use crate::store::CellStore;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::Change;
use sheetwrite_document::edit::MoveChange;

/// A pivot on the second sheet that reads the first one.
pub(super) fn with_a_pivot() -> CellStore {
    const SOURCE_ROWS: usize = 12;
    let (mut store, source, output) = fixture(SOURCE_ROWS);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Pivot");
    install(&mut store, source, output, SOURCE_ROWS, &[SUM]);
    store
}

/// All cells of all sheets, however many they are now, and the objects.
pub(super) fn everything(store: &CellStore) -> Vec<String> {
    let objects = ["note", "merge", "protectedRange"]
        .map(|object_type| format!("{:?}", store.sheet_objects(0, object_type)));
    let sheets = store.sheets.iter().zip(0..);
    sheets
        .flat_map(|(data, sheet)| {
            let (rows, columns) = (data.cells.row_count(), data.cells.n_cols());
            let places =
                (0..rows).flat_map(move |row| (0..columns).map(move |column| (row, column)));
            let cells = places.map(move |(row, column)| {
                let cell = store.get_cell(sheet, row, column);
                format!(
                    "{sheet} {row},{column} of {rows},{columns}: {:?} {} {} {:?} style {}",
                    store.formula_source(sheet, row, column),
                    cell.kind(),
                    cell.num(),
                    cell.string(),
                    cell.style()
                )
            });

            cells.collect::<Vec<_>>()
        })
        .chain(objects)
        .collect()
}

pub(super) fn shift_on(sheet: &str, shift: LineShift) -> Change {
    Change::Move(MoveChange::Shift {
        sheet: SheetId::new(sheet).unwrap(),
        shift: Shift::Lines(shift),
    })
}
