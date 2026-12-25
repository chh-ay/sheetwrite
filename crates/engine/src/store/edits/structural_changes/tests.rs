use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{Change, ChangeRefusal, SheetId};

use crate::store::edits::made_changes::tests::{store, COLUMNS, ROWS};
use crate::store::pivots::tests::{fixture, install, SUM};
use crate::store::CellStore;

const OBJECTS: &str = r#"[
    {"type":"note","sheetId":"s1","put":{"id":"n1","cell":"A3","text":"first"}},
    {"type":"note","sheetId":"s1","put":{"id":"n2","cell":"C5","text":"second"}},
    {"type":"merge","sheetId":"s1","put":{"id":"m1","area":"B7:C8"}},
    {"type":"merge","sheetId":"s1","put":{"id":"m2","area":"D8:E8"}},
    {"type":"protectedRange","sheetId":"s1","put":{"id":"p1","areas":["A2:B4","D6:E9"]}}
]"#;

/// Columns B to D, and F, have a format or a locale.
const COLUMN_SETTINGS: &str = r#"[{"type":"settings","sheetId":"s1","put":{"columns":[
    {"firstIndex":1,"lastIndex":2,"settings":{"format":{"font":{"bold":true}}}},
    {"firstIndex":3,"lastIndex":3,"settings":{"format":{},"numberLocale":"de-DE"}},
    {"firstIndex":5,"lastIndex":5,"settings":{"width":12.5}}
]}}]"#;

/// A sheet with the formulas that a move changes, and another one that reads it.
pub(super) fn two_sheets() -> CellStore {
    let mut store = store(None);
    let other = store.add_sheet(COLUMNS, ROWS);
    store.set_sheet_name(other, "s2", "Other");
    store.begin_mutation();
    store.set_number(0, 2, 0, 7.0, 3);
    store.set_string(0, 4, 1, "text", 0);
    store.set_formula(0, 6, 2, "=SUM(A1:A5)", 1);
    store.set_formula(0, 1, 3, "=A3+C7", 0);
    store.set_formula(0, 3, 4, "=SEQUENCE(2,1)", 0);
    store.set_formula(other, 0, 0, "=Data!A3", 0);
    store.set_formula(other, 1, 0, "=SUM(Data!A2:B5)", 0);
    store.set_formula(other, 2, 0, "=RAND()", 0);
    store.commit_sources();
    for changes in [OBJECTS, COLUMN_SETTINGS] {
        let changed = store.change_objects(changes);
        assert!(changed.starts_with(r#"{"changed""#), "{changed}");
    }
    store
}

/// A pivot on the second sheet that reads the first one.
pub(super) fn with_a_pivot() -> CellStore {
    const SOURCE_ROWS: usize = 12;
    let (mut store, source, output) = fixture(SOURCE_ROWS);
    store.set_sheet_name(source, "s1", "Data");
    store.set_sheet_name(output, "s2", "Pivot");
    install(&mut store, source, output, SOURCE_ROWS, &[SUM]);
    store
}

/// All cells of all sheets, however many they are now, the objects and the settings.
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
        .chain([format!("{:?}", store.objects.settings_as_transfer())])
        .collect()
}

fn shift_of(shift: LineShift) -> Change {
    shift_on("s1", shift)
}

pub(super) fn shift_on(sheet: &str, shift: LineShift) -> Change {
    Change::Shift {
        sheet: SheetId::new(sheet).unwrap(),
        shift: Shift::Lines(shift),
    }
}

#[test]
fn lines_that_the_sheet_does_not_have_are_refused() {
    let mut store = two_sheets();
    let before = everything(&store);
    let row_count = u32::try_from(ROWS).unwrap();
    let past_the_end = Lines::new(Axis::Row, row_count, 1).unwrap();

    let refused = store.make_confirmed(&[shift_of(LineShift::Remove(past_the_end))]);
    assert!(matches!(refused, Err(ChangeRefusal::OutsideSheet(_))));
    assert_eq!(everything(&store), before);

    // Right behind the last row is a place for new ones.
    store
        .make_confirmed(&[shift_of(LineShift::Insert(past_the_end))])
        .unwrap();
}
