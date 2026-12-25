//! Edits that add, remove, rename and place sheets, on a real store.

use sheetwrite_document::{EditStatus, ProblemCode, SheetKind, SheetVisibility, Undo};

use super::tests::{apply, codes, put, store};
use super::whole_store::whole_store;
use crate::store::CellStore;

/// "Data" with a merge, hidden rows, frozen lines, a spill and a cell far from the others,
/// and "Sum", whose formulas read it. "Later" is no sheet yet.
fn two_sheets() -> CellStore {
    let mut store = store();
    for (row, value) in [(0, 1.0), (1, 2.0), (2, 4.0)] {
        store.set_number(0, row, 0, value, 0);
    }
    store.set_formula(0, 0, 2, "=SEQUENCE(3)", 0);
    store.set_string(0, 11, 7, "far away", 0);
    put(&mut store, &[("merge", r#"{"id":"m1","area":"E2:F3"}"#)]);

    let sum = store.add_sheet(4, 6);
    assert!(store.set_sheet_name(sum, "s2", "Sum"));
    store.set_formula(sum, 0, 0, "=SUBTOTAL(109,Data!A1:A3)", 0);
    store.set_formula(sum, 1, 0, "=SUM(Data!C1#)", 0);
    store.set_formula(sum, 2, 0, "=IFERROR(Later!A1+1,-1)", 0);
    store.set_formula(sum, 3, 0, "=5+5", 0);
    let layout = r#"[
        {"action":"setRowLayout","target":"Data!2:2","hidden":true},
        {"action":"updateSheetSettings","sheetName":"Data","settings":{"frozenRowCount":1}}
    ]"#;
    changed(&mut store, layout);
    store
}

/// Returns what undoes the edits.
fn changed(store: &mut CellStore, edits: &str) -> Undo {
    let (result, made) = apply(store, edits);
    assert_eq!(result.status, EditStatus::Changed, "{:?}", codes(&result));
    made.unwrap().changes.undo
}

fn numbers(store: &CellStore) -> Vec<f64> {
    let sum = store.sheet_called("Sum").unwrap().raw();
    (0..4)
        .map(|row| store.get_cell(sum, row, 0).num())
        .collect()
}

fn names(store: &CellStore) -> Vec<String> {
    let tabs = store.objects.document().tabs().as_slice().iter();
    let listed: Vec<_> = tabs.map(|tab| tab.name.as_str().to_owned()).collect();

    // The engine spans `Sheet1:Sheet3` in its own order.
    let order = store.tab_order();
    let of_engine: Vec<_> = order
        .iter()
        .map(|&tab| store.tabs.names()[tab].clone())
        .collect();
    assert_eq!(listed, of_engine);
    listed
}

/// Without what every edit counts on: its number, and random numbers.
fn everything(store: &CellStore) -> Vec<String> {
    let lines = whole_store(store).into_iter();
    lines
        .filter(|line| !line.starts_with("edit ") && !line.contains(" unsaved "))
        .collect()
}

fn undone(store: &mut CellStore, undo: &Undo) -> Undo {
    store.make_undo(undo).unwrap().undo
}

#[test]
fn an_added_sheet_has_its_place_and_kind_and_formulas_that_wait_for_it_read_it() {
    let mut store = two_sheets();
    assert_eq!(numbers(&store), [5.0, 6.0, -1.0, 10.0]);
    let before = everything(&store);

    let undo = changed(
        &mut store,
        r#"[
            {"action":"addSheet","sheetName":"Later","settings":{"tabIndex":1,"frozenColumnCount":2}},
            {"action":"writeCells","target":"Later!A1","values":7},
            {"action":"addSheet","sheetName":"Board","kind":"dashboard","settings":{"visibility":"hidden"}}
        ]"#,
    );
    assert_eq!(names(&store), ["Data", "Later", "Sum", "Board"]);
    assert_eq!(numbers(&store), [5.0, 6.0, 8.0, 10.0]);
    let board = store.objects.document().tabs().as_slice()[3].clone();
    assert_eq!(
        (board.kind, board.visibility),
        (SheetKind::Dashboard, SheetVisibility::Hidden)
    );
    let later = store.sheet_called("Later").unwrap();
    let after = everything(&store);

    let redo = undone(&mut store, &undo);
    assert_eq!(names(&store), ["Data", "Sum"]);
    assert_eq!(numbers(&store), [5.0, 6.0, -1.0, 10.0]);
    let sheets_left = everything(&store);
    assert!(before
        .iter()
        .filter(|line| line.contains("formula"))
        .all(|line| sheets_left.contains(line)));

    undone(&mut store, &redo);
    assert_eq!(everything(&store), after);
    assert_eq!(store.sheet_called("Later"), Some(later), "the same handle");
}

#[test]
fn a_removed_sheet_comes_back_with_all_that_it_had() {
    let mut store = two_sheets();
    let before = everything(&store);
    let undo = changed(
        &mut store,
        r#"[{"action":"removeSheet","sheetName":"data"}]"#,
    );
    assert_eq!(names(&store), ["Sum"]);
    let source = store.formula_source(1, 0, 0).unwrap();
    assert!(source.contains("#REF!"), "{source}");

    let redo = undone(&mut store, &undo);
    assert_eq!(everything(&store), before);

    undone(&mut store, &redo);
    assert_eq!(names(&store), ["Sum"]);
}

#[test]
fn what_somebody_else_wrote_on_an_added_sheet_comes_back_with_a_redo() {
    let mut store = two_sheets();
    let undo = changed(&mut store, r#"[{"action":"addSheet","sheetName":"New"}]"#);
    changed(
        &mut store,
        r#"[{"action":"writeCells","target":"New!B2","values":"theirs"}]"#,
    );

    let redo = undone(&mut store, &undo);
    assert_eq!(names(&store), ["Data", "Sum"]);
    undone(&mut store, &redo);
    let sheet = store.sheet_called("New").unwrap().raw();
    assert_eq!(
        store.get_cell(sheet, 1, 1).string().as_deref(),
        Some("theirs")
    );
}

#[test]
fn a_renamed_and_moved_sheet_keeps_its_readers() {
    let mut store = two_sheets();
    let before = everything(&store);
    let undo = changed(
        &mut store,
        r#"[{"action":"updateSheetSettings","sheetName":"Data",
            "settings":{"name":"Later","tabIndex":1,"frozenRowCount":0}}]"#,
    );
    assert_eq!(names(&store), ["Sum", "Later"]);
    let source = store.formula_source(1, 0, 0).unwrap();
    assert!(source.contains("Later!A1:A3"), "{source}");
    assert_eq!(numbers(&store), [5.0, 6.0, 2.0, 10.0]);

    // The formula that waited for "Later" waits again and doesn't become one of "Data".
    undone(&mut store, &undo);
    assert_eq!(everything(&store), before);
}

/// The first edits are made before the last one is refused.
#[test]
fn a_refused_list_leaves_everything_as_it_was() {
    let mut store = two_sheets();
    let before = whole_store(&store);
    for edits in [
        r#"{"action":"removeSheet","sheetName":"Data"}"#,
        r#"{"action":"addSheet","sheetName":"Later"}"#,
        r#"{"action":"removeSheet","sheetName":"Sum"},{"action":"addSheet","sheetName":"Sum"}"#,
        r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"name":"Later"}}"#,
    ] {
        let list = format!(
            r#"[{edits},{{"action":"writeCells","target":"Gone!A1","values":1}},
                {{"action":"writeCells","target":"Gone!A1","values":1}}]"#
        );
        let (result, made) = apply(&mut store, &list);
        assert!(
            result.status == EditStatus::Refused && made.is_none(),
            "{edits}"
        );
        assert_eq!(whole_store(&store), before, "{edits}");
    }
}

#[test]
fn excels_rules_and_the_locks_decide_about_sheets() {
    let mut store = two_sheets();
    let refused = |store: &mut CellStore, edit: &str| {
        let before = whole_store(store);
        let (result, made) = apply(store, &format!("[{edit}]"));
        assert!(made.is_none(), "{edit}");
        assert_eq!(whole_store(store), before, "{edit}");
        codes(&result).remove(0).0
    };

    for (edit, code) in [
        (
            r#"{"action":"addSheet","sheetName":"DATA"}"#,
            ProblemCode::NameTaken,
        ),
        (
            r#"{"action":"addSheet","sheetName":"A/B"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"addSheet","sheetName":""}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"addSheet","sheetName":"X","settings":{"tabIndex":3}}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"addSheet","sheetName":"X","kind":"dashboard","settings":{"frozenRowCount":1}}"#,
            ProblemCode::SheetWithoutCells,
        ),
        (
            r#"{"action":"addSheet","sheetName":"X","kind":"dashboard"},{"action":"writeCells","target":"X!A1","values":1}"#,
            ProblemCode::SheetWithoutCells,
        ),
        (
            r#"{"action":"removeSheet","sheetName":"Gone"}"#,
            ProblemCode::SheetNotFound,
        ),
    ] {
        assert_eq!(refused(&mut store, edit), code, "{edit}");
    }

    changed(
        &mut store,
        r#"[{"action":"updateSheetSettings","sheetName":"Sum","settings":{"visibility":"hidden"}}]"#,
    );
    let last = [
        r#"{"action":"removeSheet","sheetName":"Data"}"#,
        r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"visibility":"veryHidden"}}"#,
    ];
    for edit in last {
        assert_eq!(
            refused(&mut store, edit),
            ProblemCode::LastVisibleSheet,
            "{edit}"
        );
    }

    changed(&mut store, r#"[{"action":"addSheet","sheetName":"New"}]"#);
    let locked = r#"{"id":"r1","areas":["A1"],"label":"Totals"}"#;
    put(&mut store, &[("protectedRange", locked)]);
    let renamed =
        r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"name":"Other"}}"#;
    for edit in [last[0], renamed] {
        assert_eq!(refused(&mut store, edit), ProblemCode::Protected, "{edit}");
    }
    // Frozen lines change neither what is in cells nor how it looks.
    let frozen =
        r#"{"action":"updateSheetSettings","sheetName":"Data","settings":{"frozenRowCount":3}}"#;
    changed(&mut store, &format!("[{frozen}]"));
    let (again, _) = apply(&mut store, &format!("[{frozen}]"));
    assert_eq!(again.status, EditStatus::Unchanged);
}
