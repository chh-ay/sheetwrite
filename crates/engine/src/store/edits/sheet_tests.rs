//! Edits that add, remove, rename and place sheets, on a real store.

mod pairs;

use sheetwrite_document::{
    from_json, to_json, Change, EditStatus, ProblemCode, SheetKind, SheetVisibility, Undo,
};

use super::tests::{apply, codes, put, store};
use super::whole_store::whole_store;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tests::support::test_clock;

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

/// Returns why the edit isn't made.
fn refused(store: &mut CellStore, edit: &str) -> ProblemCode {
    let (result, made) = apply(store, &format!("[{edit}]"));
    assert!(made.is_none(), "{edit}");
    codes(&result).remove(0).0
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

/// Without what every edit counts on, its number and random numbers, and without the empty
/// places that removed sheets leave.
fn everything(store: &CellStore) -> Vec<String> {
    let sheets = SheetHandle::all(&store.sheets);
    let removed: Vec<_> = sheets
        .filter(|&sheet| !store.is_live(sheet))
        .map(|sheet| format!("{sheet:?} "))
        .collect();
    let lines = whole_store(store).into_iter();
    let mut kept: Vec<_> = lines
        .filter(|line| {
            !["edit ", "tabs "]
                .iter()
                .any(|start| line.starts_with(start))
        })
        .filter(|line| !line.contains(" unsaved "))
        .filter(|line| !removed.iter().any(|place| line.starts_with(place)))
        .collect();
    kept.push(format!("tabs {:?}", names(store)));

    kept
}

fn assert_same(now: &[String], before: &[String], edits: &str) {
    let only_in = |lines: &[String], others: &[String]| -> Vec<String> {
        let missing = lines.iter().filter(|line| !others.contains(line));
        missing.cloned().collect()
    };
    let nothing = (Vec::new(), Vec::new());
    assert_eq!(
        (only_in(now, before), only_in(before, now)),
        nothing,
        "{edits}"
    );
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
    assert_same(&everything(&store), &after, "redo");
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
    assert_same(&everything(&store), &before, "undo");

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
    assert_same(&everything(&store), &before, "undo");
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
        r#"{"action":"updateWorkbookSettings","settings":{"iterativeCalculation":true}}"#,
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
        assert_same(&whole_store(&store), &before, edits);
    }
}

#[test]
fn excels_rules_and_the_locks_decide_about_sheets() {
    let mut store = two_sheets();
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
    assert_eq!(refused(&mut store, last[0]), ProblemCode::Protected);
}

/// None of these changes what is in a cell or how it looks.
#[test]
fn a_tab_gets_another_name_place_and_look_also_with_a_locked_cell() {
    for settings in [
        r#"{"name":"Other"}"#,
        r#"{"tabIndex":1}"#,
        r#"{"visibility":"hidden"}"#,
        r#"{"frozenRowCount":3}"#,
        r##"{"tabColor":"#00b050"}"##,
    ] {
        let mut store = two_sheets();
        let locked = r#"{"id":"r1","areas":["A1"],"label":"Totals"}"#;
        put(&mut store, &[("protectedRange", locked)]);
        let before = everything(&store);

        let edit = format!(
            r#"[{{"action":"updateSheetSettings","sheetName":"Data","settings":{settings}}}]"#
        );
        let undo = changed(&mut store, &edit);
        undone(&mut store, &undo);
        assert_same(&everything(&store), &before, &edit);
    }
}

/// Recorded in Excel: Jan, Feb and Mar hold 1, 10 and 100, and Sum adds them up and reads
/// Jan alone.
#[test]
fn a_reference_over_several_sheets_changes_with_their_tabs_as_in_excel() {
    let remove = |name: &str| format!(r#"{{"action":"removeSheet","sheetName":"{name}"}}"#);
    let place = |name: &str, index: u32| {
        format!(
            r#"{{"action":"updateSheetSettings","sheetName":"{name}","settings":{{"tabIndex":{index}}}}}"#
        )
    };
    let add = |name: &str, index: u32, value: u32| {
        format!(
            r#"{{"action":"addSheet","sheetName":"{name}","settings":{{"tabIndex":{index}}}}},
               {{"action":"writeCells","target":"{name}!A1","values":{value}}}"#
        )
    };
    let renamed = r#"{"action":"updateSheetSettings","sheetName":"Jan","settings":{"name":"Q 1"}}"#;

    let cases = [
        (remove("Jan"), "=SUM(Feb:Mar!A1)", 110.0),
        (remove("Feb"), "=SUM(Jan:Mar!A1)", 101.0),
        (
            [remove("Jan"), remove("Mar")].join(","),
            "=SUM(Feb!A1)",
            10.0,
        ),
        (place("Feb", 3), "=SUM(Jan:Mar!A1)", 101.0),
        (place("Jan", 3), "=SUM(Feb:Mar!A1)", 110.0),
        (place("Jan", 2), "=SUM(Feb:Mar!A1)", 110.0),
        (add("New", 1, 1000), "=SUM(Jan:Mar!A1)", 1111.0),
        (
            [remove("Jan"), add("Jan", 0, 7)].join(","),
            "=SUM(Feb:Mar!A1)",
            110.0,
        ),
        (renamed.to_owned(), "=SUM('Q 1:Mar'!A1)", 111.0),
    ];
    for (edits, text, value) in cases {
        let mut store = CellStore::new();
        for (name, number) in [("Jan", 1.0), ("Feb", 10.0), ("Mar", 100.0), ("Sum", 0.0)] {
            let sheet = store.add_sheet(4, 6);
            assert!(store.set_sheet_name(sheet, name, name));
            store.set_number(sheet, 0, 0, number, 0);
        }
        let sum = store.sheet_called("Sum").unwrap().raw();
        store.set_formula(sum, 0, 0, "=SUM(Jan:Mar!A1)", 0);
        store.set_formula(sum, 1, 0, "=Jan!A1", 0);
        store.commit_sources();
        let before = everything(&store);

        let undo = changed(&mut store, &format!("[{edits}]"));
        let source = store.formula_source(sum, 0, 0);
        assert_eq!(source.as_deref(), Some(text), "{edits}");
        assert_eq!([store.get_cell(sum, 0, 0).num()], [value], "{edits}");
        // A new sheet with the old name repairs nothing.
        let is_gone = edits.contains(&remove("Jan"));
        let of_jan = store.formula_source(sum, 1, 0).unwrap();
        assert_eq!(of_jan.contains("#REF!"), is_gone, "{edits}: {of_jan}");

        undone(&mut store, &undo);
        assert_same(&everything(&store), &before, &edits);
    }
}

#[test]
fn a_tab_gets_a_color_and_loses_it_with_undo() {
    let mut store = two_sheets();
    let color = |store: &CellStore| {
        let tabs = store.objects.document().tabs().as_slice();
        tabs[0].color.map(|own| to_json(&own))
    };
    let paint = |json: &str| {
        format!(
            r#"[{{"action":"updateSheetSettings","sheetName":"Data","settings":{{"tabColor":{json}}}}}]"#
        )
    };

    let green = r##""#00b050""##;
    let undo = changed(&mut store, &paint(green));
    assert_eq!(color(&store).as_deref(), Some(green));
    let (again, _) = apply(&mut store, &paint(green));
    assert_eq!(again.status, EditStatus::Unchanged);

    undone(&mut store, &undo);
    assert_eq!(color(&store), None);
    changed(&mut store, &paint(green));
    changed(&mut store, &paint("null"));
    assert_eq!(color(&store), None);
}

/// Recorded in Excel, for each of these.
#[test]
fn a_protected_workbook_keeps_its_tabs_as_they_are() {
    let protect = |json: &str| {
        let list = format!(r#"[{{"type":"workbookSettings","put":{{"protection":{json}}}}}]"#);
        [Change::Document(from_json(&list).unwrap())]
    };
    let mut first = two_sheets();
    first
        .make_confirmed(&protect(r#"{"locksSheets":true}"#))
        .unwrap();
    let mut store =
        CellStore::read_memory_state(test_clock(), &first.export_memory_state()).unwrap();

    let update = |settings: &str| {
        format!(r#"{{"action":"updateSheetSettings","sheetName":"Data","settings":{settings}}}"#)
    };
    let edits = [
        r#"{"action":"addSheet","sheetName":"New"}"#.to_owned(),
        r#"{"action":"removeSheet","sheetName":"Data"}"#.to_owned(),
        update(r#"{"name":"Other"}"#),
        update(r#"{"tabIndex":1}"#),
        update(r#"{"visibility":"hidden"}"#),
        update(r##"{"tabColor":"#00b050"}"##),
    ];
    for edit in &edits {
        let code = refused(&mut store, edit);
        assert_eq!(code, ProblemCode::ProtectedWorkbook, "{edit}");
    }

    // What is on a sheet isn't about the tabs.
    changed(
        &mut store,
        &format!("[{}]", update(r#"{"frozenRowCount":2}"#)),
    );
    store.make_confirmed(&protect("null")).unwrap();
    changed(&mut store, &format!("[{}]", edits[1]));
}

/// The engine moves to a new instance to give memory back.
#[test]
fn tabs_move_to_another_instance_and_a_removal_can_be_undone_there() {
    let mut store = two_sheets();
    let settings = r##"{"tabIndex":0,"visibility":"hidden","tabColor":"#ff0000"}"##;
    changed(
        &mut store,
        &format!(
            r#"[{{"action":"addSheet","sheetName":"Board","kind":"dashboard","settings":{settings}}}]"#
        ),
    );
    let before = everything(&store);
    let undo = changed(
        &mut store,
        r#"[{"action":"removeSheet","sheetName":"Data"}]"#,
    );

    let mut other =
        CellStore::read_memory_state(test_clock(), &store.export_memory_state()).unwrap();
    assert_eq!(
        other.objects.document().tabs(),
        store.objects.document().tabs()
    );

    undone(&mut other, &undo);
    assert_same(&everything(&other), &before, "undone in the new instance");
}
