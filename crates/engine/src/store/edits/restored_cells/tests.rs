use sheetwrite_document::{Change, ChangeRefusal, SheetId};

use crate::store::edits::tests::apply;
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

const ROW_COUNT: usize = 12;
const COLUMN_COUNT: usize = 5;

/// What the version has.
const BEFORE: [&str; 4] = [
    r#"[{"action":"writeCells","target":"Data!A1","values":[["Item",3,true],["pen",5,null]]}]"#,
    r#"[{"action":"writeCells","target":"Data!D1","values":[[{"formula":"=B1*2"}],[{"formula":"=SUM(B1:B2)"}]]}]"#,
    r#"[{"action":"writeCells","target":"Data!A12","values":[["last"]]}]"#,
    r#"[{"action":"setCellStyle","target":"Data!B1:B3","style":{"font":{"bold":true}}}]"#,
];

fn workbook(edits: &[&str]) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMN_COUNT, ROW_COUNT);
    store.set_sheet_name(sheet, "s1", "Data");
    for edit in edits {
        let (result, made) = apply(&mut store, edit);
        assert!(made.is_some(), "{edit}: {:?}", result.problems);
    }
    store
}

fn difference(now: &mut CellStore, version: &CellStore) -> Result<Vec<Change>, ChangeRefusal> {
    now.cells_as_in(version, &SheetId::new("s1").unwrap())
}

/// All but the counters of edits, which only go up.
fn whole(store: &CellStore) -> Vec<String> {
    let lines = whole_store(store).into_iter();
    lines.filter(|line| !line.starts_with("edit ")).collect()
}

/// What a cell shows and how it looks.
fn cells(store: &CellStore) -> Vec<String> {
    let places = (0..ROW_COUNT).flat_map(|row| (0..COLUMN_COUNT).map(move |column| (row, column)));
    places
        .map(|(row, column)| {
            let cell = store.get_cell(0, row, column);
            let data = &store.sheets[crate::sheet_handle::SheetHandle::from_raw(0)].cells;
            let style = data.style_at(data.index(row, column));
            let look = style
                .checked_sub(2)
                .and_then(|place| store.styles.formats().nth(place as usize));
            format!(
                "{row},{column}: {:?} {} {look:?}",
                cell.string(),
                cell.num()
            )
        })
        .collect()
}

#[test]
fn the_changes_bring_back_every_cell_and_an_undo_takes_them_back() {
    let version = workbook(&BEFORE);
    for later in [
        r#"[{"action":"writeCells","target":"Data!B1","values":[[99]]}]"#,
        r#"[{"action":"writeCells","target":"Data!D2","values":[["text for a formula"]]}]"#,
        r#"[{"action":"writeCells","target":"Data!C3:E3","values":[[{"formula":"=D1"},7,"new"]]}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:E12"}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:E12","parts":["styles"]}]"#,
        r#"[{"action":"setCellStyle","target":"Data!A1:C5","style":{"font":{"italic":true}}}]"#,
        r#"[{"action":"insertCells","target":"Data!B1:B2","shift":"down"}]"#,
        r#"[{"action":"deleteCells","target":"Data!A1:B1","shift":"up"}]"#,
    ] {
        let mut now = workbook(&BEFORE);
        let (result, made) = apply(&mut now, later);
        assert!(made.is_some(), "{later}: {:?}", result.problems);
        let before_restore = whole(&now);

        let changes = difference(&mut now, &version).unwrap();
        assert!(!changes.is_empty(), "{later}");
        let undo = now.make_confirmed(&changes).unwrap().undo;

        assert_eq!(cells(&now), cells(&version), "{later}");
        assert!(
            difference(&mut now, &version).unwrap().is_empty(),
            "{later}"
        );
        now.make_undo(&undo).unwrap();
        assert_eq!(whole(&now), before_restore, "{later}");
    }
}

/// So that a lock on a cell that stays the same can't stop the step.
#[test]
fn only_the_cells_that_differ_are_written() {
    let version = workbook(&BEFORE);
    let mut now = workbook(&BEFORE);
    apply(
        &mut now,
        r#"[{"action":"writeCells","target":"Data!B2","values":[[6]]}]"#,
    );

    let changes = difference(&mut now, &version).unwrap();

    let [Change::ScatteredCells { cells, .. }] = changes.as_slice() else {
        panic!("one change of content, not {changes:?}");
    };
    let places: Vec<_> = cells
        .places()
        .iter()
        .map(|at| (at.row.index(), at.col.index()))
        .collect();
    assert_eq!(places, [(1, 1)]);
}

/// The same look can have another number in each workbook.
#[test]
fn styles_are_compared_by_what_they_say() {
    let bold = r#"[{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true}}}]"#;
    let italic =
        r#"[{"action":"setCellStyle","target":"Data!B1","style":{"font":{"italic":true}}}]"#;
    let version = workbook(&[bold, italic]);
    let mut now = workbook(&[italic, bold]);

    assert!(difference(&mut now, &version).unwrap().is_empty());
}
