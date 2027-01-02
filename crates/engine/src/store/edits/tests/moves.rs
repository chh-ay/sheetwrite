//! Cells that get other places, on a real store.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos};
use sheetwrite_document::{
    apply_edits, edits_from_json, from_json, Change, DocumentChanges, DocumentObject, EditOptions,
    EditResult, EditStatus, NewIds, ObjectType, OnRefusedCell, Opening, ProblemCode,
    SettingsChange, SheetId,
};

use super::{apply, check, codes, open, put, store, write};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

/// What an edit says about itself: its status, the first problem, and the moved cells.
type Outcome = (EditStatus, Option<ProblemCode>, Vec<String>);

fn outcome(result: &EditResult) -> Outcome {
    let moved = result.moved_cells.iter();
    (
        result.status,
        result.problems.first().map(|one| one.code),
        moved
            .map(|cells| format!("{} to {}", cells.source, cells.target))
            .collect(),
    )
}

/// 1 to 5 in A1:A5, and a formula that reads A4.
fn numbered() -> CellStore {
    let mut store = store();
    store.begin_mutation();
    for (row, number) in (0..5).zip([1.0, 2.0, 3.0, 4.0, 5.0]) {
        store.set_number(0, row, 0, number, 0);
    }
    store.set_formula(0, 0, 7, "=A4", 0);
    store.commit_sources();
    store
}

#[test]
#[expect(clippy::too_many_lines, reason = "one table of moves")]
fn cells_come_and_go_and_move_with_the_formulas_that_read_them() {
    let changed = |moved: &[&str]| {
        let places = moved.iter().map(|&text| text.to_owned()).collect();
        (EditStatus::Changed, None, places)
    };
    for (edit, expected, formula, in_first_column) in [
        (
            r#"{"action":"insertCells","target":"Data!2:3"}"#,
            changed(&["Data!A2:H12 to Data!A4:H14"]),
            "=A6",
            "1 _ _ 2 3 4 5",
        ),
        (
            r#"{"action":"insertCells","target":"Data!A2","shift":"down"}"#,
            changed(&["Data!A2:A12 to Data!A3:A13"]),
            "=A5",
            "1 _ 2 3 4 5",
        ),
        (
            r#"{"action":"deleteCells","target":"Data!A1:A2","shift":"up"}"#,
            changed(&["Data!A3:A12 to Data!A1:A10"]),
            "=A2",
            "3 4 5",
        ),
        // H1 loses the cell that it reads, and undo gives it back.
        (
            r#"{"action":"deleteCells","target":"Data!A4","shift":"up"}"#,
            changed(&["Data!A5:A12 to Data!A4:A11"]),
            "=#REF!",
            "1 2 3 5",
        ),
        // The rows below come up only once each.
        (
            r#"{"action":"deleteCells","target":"Data!1:1,3:3"}"#,
            changed(&["Data!A4:H12 to Data!A3:H11", "Data!A2:H11 to Data!A1:H10"]),
            "",
            "2 4 5",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A4:A5","startCell":"Data!A1"}"#,
            changed(&["Data!A4:A5 to Data!A1:A2"]),
            "=A1",
            "4 5 3",
        ),
        (
            r#"{"action":"moveCells","source":"Data!4:4","startCell":"Data!A2","destinationMode":"insert"}"#,
            changed(&["Data!A2:H3 to Data!A3:H4", "Data!A4:H4 to Data!A2:H2"]),
            "=A2",
            "1 4 2 3 5",
        ),
        // Before row 6, so it ends in row 5.
        (
            r#"{"action":"moveCells","source":"Data!1:1","startCell":"Data!A6","destinationMode":"insert"}"#,
            changed(&["Data!A1:H1 to Data!A5:H5", "Data!A2:H5 to Data!A1:H4"]),
            "",
            "2 3 4 5 1",
        ),
    ] {
        let mut store = numbered();
        let list = format!("[{edit}]");
        assert_eq!(outcome(&check(&mut store, &list)), expected, "check {edit}");
        assert_eq!(store.formula_source(0, 0, 7).unwrap(), "=A4", "{edit}");

        let (result, made) = apply(&mut store, &list);
        assert_eq!(outcome(&result), expected, "{edit}");
        let rows = (0..12).map(|row| {
            let cell = store.get_cell(0, row, 0);
            if cell.kind() == KIND_EMPTY {
                "_".to_owned()
            } else {
                cell.num().to_string()
            }
        });
        let column = rows.collect::<Vec<_>>().join(" ");
        assert_eq!(
            column.trim_end_matches([' ', '_']),
            in_first_column,
            "{edit}"
        );
        if !formula.is_empty() {
            assert_eq!(store.formula_source(0, 0, 7).unwrap(), formula, "{edit}");
        }

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!(store.formula_source(0, 0, 7).unwrap(), "=A4", "undo {edit}");
        assert_eq!(store.get_cell(0, 4, 0).num().to_bits(), 5.0f64.to_bits());
    }
}

/// The sheet stores 12 rows and 8 columns.
#[test]
fn moves_past_the_stored_cells_take_everything_along() {
    for (edit, formula) in [
        (
            r#"{"action":"insertCells","target":"Data!H3","shift":"down"}"#,
            "=A5000",
        ),
        (
            r#"{"action":"insertCells","target":"Data!A2,A4","shift":"down"}"#,
            "=A5002",
        ),
        (
            r#"{"action":"insertCells","target":"Data!A4000","shift":"down"}"#,
            "=A5001",
        ),
        (
            r#"{"action":"insertCells","target":"Data!4000:4001"}"#,
            "=A5002",
        ),
        (
            r#"{"action":"insertCells","target":"Data!A5000:B5000","shift":"right"}"#,
            "=C5000",
        ),
        (
            r#"{"action":"deleteCells","target":"Data!A12:A20","shift":"up"}"#,
            "=A4991",
        ),
        (
            r#"{"action":"deleteCells","target":"Data!10:4000"}"#,
            "=A1009",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:A12","startCell":"Data!A5001"}"#,
            "=A5000",
        ),
        (
            r#"{"action":"moveCells","source":"Data!A5000","startCell":"Data!J20"}"#,
            "=J20",
        ),
    ] {
        let mut store = numbered();
        store.begin_mutation();
        store.set_formula(0, 0, 6, "=A5000", 0);
        store.set_number(0, 11, 0, 12.0, 0);
        store.commit_sources();
        put(
            &mut store,
            &[("note", r#"{"id":"n1","cell":"H12","text":"last"}"#)],
        );
        let before = whole_store(&store);

        let (result, made) = apply(&mut store, &format!("[{edit}]"));
        assert_eq!(codes(&result), [], "{edit}");
        assert_eq!(store.formula_source(0, 0, 6).unwrap(), formula, "{edit}");
        store.make_undo(&made.unwrap().changes.undo).unwrap();
        // The first line counts the edits, and an undo is one.
        assert_eq!(whole_store(&store)[1..], before[1..], "undo {edit}");
    }
}

#[test]
fn rows_are_sorted_with_all_their_cells_and_hidden_rows_stay() {
    let sort = |target: &str, more: &str| {
        let key = r#"{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}"#;
        format!(r#"[{{"action":"sortRows","target":"{target}","keys":[{key}]{more}}}]"#)
    };
    // B holds the number of A, so it shows whether a row stays whole.
    let two_columns = || {
        let mut store = numbered();
        store.begin_mutation();
        for (row, number) in (0..5).zip([1.0, 2.0, 3.0, 4.0, 5.0]) {
            store.set_number(0, row, 1, number, 0);
        }
        store.commit_sources();
        store
    };
    let rows = |store: &CellStore| {
        let cells = (0..5).map(|row| {
            let [first, second] = [0, 1].map(|column| store.get_cell(0, row, column).num());
            assert_eq!(first.to_bits(), second.to_bits(), "row {row} is whole");
            first.to_string()
        });
        cells.collect::<Vec<_>>().join(" ")
    };

    for (edit, hidden, expected) in [
        // Blank rows go last in both directions.
        (sort("Data!A:B", ""), None, "5 4 3 2 1"),
        (
            sort("Data!A1:B5", r#","hasHeaderRow":true"#),
            None,
            "1 5 4 3 2",
        ),
        (sort("Data!A1:B5", ""), Some(1), "5 2 4 3 1"),
    ] {
        let mut store = two_columns();
        if let Some(row) = hidden {
            assert!(store.set_row_visibility(0, &[row, row], None));
        }

        assert_eq!(check(&mut store, &edit).status, EditStatus::Changed);
        assert_eq!(rows(&store), "1 2 3 4 5", "check {edit}");
        let (result, made) = apply(&mut store, &edit);
        assert_eq!(codes(&result), [], "{edit}");
        assert_eq!(rows(&store), expected, "{edit}, {hidden:?} hidden");

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!(rows(&store), "1 2 3 4 5", "undo {edit}");
    }

    let mut with_spill = two_columns();
    with_spill.set_formula(0, 0, 3, "=SEQUENCE(3)", 0);
    let refused = [(ProblemCode::SplitsSpill, "Data!D1:D3".to_owned())];
    let over_all = sort("Data!A1:D5", "");
    assert_eq!(codes(&apply(&mut with_spill, &over_all).0), refused);

    let mut grouped = two_columns();
    let rows_2_and_3 = r#"[{"firstIndex":1,"lastIndex":2,"settings":{"groupDepth":1}}]"#;
    let open_group = SettingsChange::Rows(from_json(rows_2_and_3).unwrap());
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), open_group)],
        ..DocumentChanges::default()
    };
    grouped
        .make_confirmed(&[Change::Document(of_sheet)])
        .unwrap();
    apply(&mut grouped, &sort("Data!A1:B5", ""));
    assert_eq!(rows(&grouped), "5 2 3 4 1");

    let mut merged = two_columns();
    let merges = [
        ("merge", r#"{"id":"m1","area":"C1:C2"}"#),
        ("merge", r#"{"id":"m2","area":"C3:C4"}"#),
    ];
    put(&mut merged, &merges);
    let (records, whole) = (sort("Data!A1:C4", ""), sort("Data!A1:C5", ""));
    assert_eq!(apply(&mut merged, &records).0.status, EditStatus::Changed);
    assert_eq!(rows(&merged), "3 4 1 2 5");
    let refused = [(ProblemCode::SplitsMerge, "Data!A1:C5".to_owned())];
    assert_eq!(codes(&apply(&mut merged, &whole).0), refused);
}

#[test]
fn a_table_remembers_how_all_its_rows_were_sorted() {
    let sort = |target: &str| {
        let key = r#"{"column":"B","by":{"value":{"isCaseSensitive":false}},"isDescending":false}"#;
        format!(r#"[{{"action":"sortRows","target":"{target}","keys":[{key}]}}]"#)
    };
    let mut store = numbered();
    let table = r#"{"id":"t1","name":"Sales","area":"A1:B5","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    put(&mut store, &[("table", table)]);
    let sorted_columns = |store: &CellStore| {
        let sheet_id = SheetId::new("s1").unwrap();
        let whole = Area::new(CellPos::A1, CellPos::A1);
        let on_sheet = store.objects_on(&sheet_id, ObjectType::Table, &[whole]);
        let [DocumentObject::Table(table)] = on_sheet[..] else {
            panic!("one table");
        };
        let keys = table.sort_keys.iter().flat_map(|keys| keys.as_slice());
        keys.map(|key| key.column_id.as_str().to_owned())
            .collect::<Vec<_>>()
    };

    apply(&mut store, &sort("Data!A2:B4"));
    assert_eq!(sorted_columns(&store), [""; 0], "not all of its rows");

    // B is blank, so no row moves, and the table still shows the new order.
    let (result, made) = apply(&mut store, &sort("Data!A2:B5"));
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(sorted_columns(&store), ["b"]);
    let again = apply(&mut store, &sort("Data!A2:B5")).0;
    assert_eq!(again.status, EditStatus::Unchanged);

    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(sorted_columns(&store), [""; 0]);
}

#[test]
fn a_table_that_loses_all_rows_keeps_an_empty_one() {
    let table = r#"{"id":"t1","name":"Sales","area":"A1:B4","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    for rows in ["2:4", "2:2,3:4", "2:3,4:4"] {
        let mut store = numbered();
        put(&mut store, &[("table", table)]);
        let before = whole_store(&store);

        let delete = format!(r#"[{{"action":"deleteCells","target":"Data!{rows}"}}]"#);
        let (result, made) = apply(&mut store, &delete);
        assert_eq!(codes(&result), [], "{rows}");
        assert_eq!(store.get_cell(0, 1, 0).kind(), KIND_EMPTY, "{rows}");
        let row_below = store.get_cell(0, 2, 0).num();
        assert_eq!(row_below.to_bits(), 5.0f64.to_bits(), "{rows}");

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        // The first line counts the edits, and an undo is one.
        assert_eq!(whole_store(&store)[1..], before[1..], "undo {rows}");
    }
}

/// "Long" stores more rows than "Data".
#[test]
fn a_whole_column_is_moved_whole_whatever_the_sheets_store() {
    let mut store = numbered();
    let long = store.add_sheet(8, 36);
    store.set_sheet_name(long, "s2", "Long");
    apply(&mut store, &write("Long!B:B", "9"));

    let cut = r#"[{"action":"moveCells","source":"Data!A:A","startCell":"Long!B1"}]"#;
    let result = apply(&mut store, cut).0;
    assert_eq!(result.status, EditStatus::Changed);
    let left: Vec<_> = (5..36)
        .filter(|&row| store.get_cell(long, row, 1).kind() != KIND_EMPTY)
        .collect();
    assert_eq!(
        left,
        [],
        "nothing of the old column stays below the new one"
    );
}

/// How many rows the sheet stores must not matter.
#[test]
fn cells_deleted_at_the_end_of_the_sheet_are_gone_too() {
    for (row, cell) in [(10, "A11"), (11, "A12")] {
        let mut store = numbered();
        let note = format!(r#"{{"id":"n1","cell":"{cell}","text":"Mine"}}"#);
        put(&mut store, &[("note", &note)]);
        store.begin_mutation();
        store.set_number(0, row, 0, 7.0, 0);
        store.set_formula(0, 1, 7, &format!("={cell}"), 0);
        store.commit_sources();

        let delete = format!(r#"[{{"action":"deleteCells","target":"Data!{cell}","shift":"up"}}]"#);
        let result = apply(&mut store, &delete).0;
        assert_eq!(result.status, EditStatus::Changed, "{cell}");
        assert_eq!(store.formula_source(0, 1, 7).unwrap(), "=#REF!", "{cell}");
        let notes = store.sheet_objects(0, "note").unwrap();
        assert!(!notes.contains("Mine"), "{cell}: {notes}");
    }
}

/// A table keeps one empty row, so row 2 is cleared and rows 3 and 4 go. Row 3 is locked.
#[test]
fn rows_are_deleted_all_or_not_at_all() {
    let table = r#"{"id":"t1","name":"Sales","area":"A1:B4","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    let lock = r#"{"id":"r1","areas":["A3:B3"]}"#;
    let mut store = numbered();
    put(&mut store, &[("table", table), ("protectedRange", lock)]);
    let before = whole_store(&store);

    let list = edits_from_json(r#"[{"action":"deleteCells","target":"Data!2:4"}]"#).unwrap();
    let options = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    let (result, _) = open(&mut store, &NewIds::new(Opening::new(1)), |workbook| {
        apply_edits(list, workbook, &options)
    });
    assert_eq!(codes(&result)[0].0, ProblemCode::Protected);
    assert_eq!(whole_store(&store)[1..], before[1..]);
}

/// It does what an edit for each area does, from the end of the sheet.
#[test]
fn an_insert_of_several_areas_loses_nothing() {
    for choice in 1..1_u32 << 9 {
        let rows = (0..9).filter(|row| choice >> row & 1 == 1);
        let places: Vec<String> = rows.map(|row| format!("A{}", row + 1)).collect();
        let insert = |target: &str| {
            format!(r#"{{"action":"insertCells","target":"Data!{target}","shift":"down"}}"#)
        };
        let one_by_one: Vec<_> = places.iter().rev().map(|place| insert(place)).collect();

        let [at_once, separate] = [insert(&places.join(",")), one_by_one.join(",")].map(|edits| {
            let mut store = numbered();
            store.begin_mutation();
            store.set_number(0, 7, 0, 9.0, 0);
            store.commit_sources();
            let status = apply(&mut store, &format!("[{edits}]")).0.status;
            (status, whole_store(&store))
        });
        assert_eq!(at_once, separate, "{places:?}");
        assert_eq!(at_once.0, EditStatus::Changed, "{places:?}");
    }
}

#[test]
fn on_a_sheet_of_full_size_only_blank_rows_fall_off_the_end() {
    let rows = usize_from_u32(Axis::Row.length());
    let full = |last_cell: Option<f64>| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, rows);
        store.set_sheet_name(sheet, "s1", "Data");
        store.begin_mutation();
        store.set_number(0, 4, 0, 5.0, 0);
        store.set_formula(0, 0, 1, "=SUM(A5:A1048576)", 0);
        if let Some(number) = last_cell {
            store.set_number(0, rows - 1, 0, number, 0);
        }
        store.commit_sources();
        store
    };
    let insert = r#"[{"action":"insertCells","target":"Data!2:3"}]"#;

    let mut store = full(None);
    let (result, made) = apply(&mut store, insert);
    assert_eq!(codes(&result), []);
    assert_eq!(store.get_cell(0, 6, 0).num().to_bits(), 5.0f64.to_bits());
    assert_eq!(store.formula_source(0, 0, 1).unwrap(), "=SUM(A7:A1048576)");
    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(store.formula_source(0, 0, 1).unwrap(), "=SUM(A5:A1048576)");

    let mut filled = full(Some(9.0));
    let refused = [(ProblemCode::OutsideSheet, "Data!1048575:1048576".to_owned())];
    assert_eq!(codes(&apply(&mut filled, insert).0), refused);
    let part = r#"[{"action":"insertCells","target":"Data!A9","shift":"down"}]"#;
    let refused = [(ProblemCode::OutsideSheet, "Data!A1048576".to_owned())];
    assert_eq!(codes(&apply(&mut filled, part).0), refused);
    // Nothing is left to push below the last row.
    let last_cell = r#"[{"action":"insertCells","target":"Data!A1048576","shift":"down"}]"#;
    let unchanged = apply(&mut full(None), last_cell).0;
    assert_eq!(unchanged.status, EditStatus::Unchanged);

    // The last rows are loaded as far as the sheet goes.
    let mut wide = CellStore::new();
    let sheet = wide.new_paged_sheet(2, rows, 0, 1 << 20, 0).unwrap();
    wide.set_sheet_name(sheet, "s1", "Data");
    wide.begin_page_load();
    for (row, column) in [(2, 0), (2, 1), (1, 0), (1, 1)] {
        wide.clear_cell(sheet, rows - row, column, 0);
    }
    wide.commit_sources();
    let result = apply(&mut wide, insert).0;
    assert_eq!(codes(&result), [], "{result:?}");

    let mut unloaded = CellStore::new();
    let sheet = unloaded.new_paged_sheet(2, rows, 0, 1 << 20, 0).unwrap();
    unloaded.set_sheet_name(sheet, "s1", "Data");
    let result = apply(&mut unloaded, insert).0;
    let [(ProblemCode::NotLoaded, _)] = codes(&result)[..] else {
        panic!("{:?}", codes(&result));
    };
}

/// As recorded in Excel for rows. That columns do the same is assumed.
#[test]
fn a_merge_that_reaches_into_the_last_line_is_not_pushed_off_the_sheet() {
    let rows = usize_from_u32(Axis::Row.length());
    let columns = usize_from_u32(Axis::Column.length());
    let whole_rows = r#"[{"action":"insertCells","target":"Data!2:2"}]"#;
    let whole_columns = r#"[{"action":"insertCells","target":"Data!B:B"}]"#;
    let part = r#"[{"action":"insertCells","target":"Data!A2","shift":"down"}]"#;
    let cases = [
        (
            [2, rows],
            whole_rows,
            ["A1048574:A1048575", "A1048575:A1048576"],
            "1048576:1048576",
        ),
        (
            [2, rows],
            part,
            ["A1048574:A1048575", "A1048575:A1048576"],
            "A1048576",
        ),
        (
            [columns, 2],
            whole_columns,
            ["XFB1:XFC1", "XFC1:XFD1"],
            "XFD:XFD",
        ),
    ];

    for ([width, height], insert, [further_in, at_the_end], lost) in cases {
        let with_merge = |area: &str| {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(width, height);
            store.set_sheet_name(sheet, "s1", "Data");
            let merge = format!(r#"{{"id":"m1","area":"{area}"}}"#);
            put(&mut store, &[("merge", merge.as_str())]);
            store
        };

        let mut refused = with_merge(at_the_end);
        let before = whole_store(&refused);
        let problem = (ProblemCode::OutsideSheet, format!("Data!{lost}"));
        assert_eq!(codes(&apply(&mut refused, insert).0), [problem], "{insert}");
        assert_eq!(whole_store(&refused), before, "{insert}");

        let mut moved = with_merge(further_in);
        assert_eq!(codes(&apply(&mut moved, insert).0), [], "{insert}");
        let merges = moved.sheet_objects(0, "merge").unwrap();
        assert!(merges.contains(at_the_end), "{insert}: {merges}");
    }
}

#[test]
fn moves_that_cannot_be_made_say_why_and_change_nothing() {
    for (edit, code) in [
        (
            r#"{"action":"insertCells","target":"Data!B2"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"insertCells","target":"Data!3:3","shift":"right"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"insertCells","target":"Data!C5","shift":"right"}"#,
            ProblemCode::SplitsMerge,
        ),
        (
            r#"{"action":"deleteCells","target":"Data!2:3,3:4"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:A3","startCell":"Data!A1048575"}"#,
            ProblemCode::OutsideSheet,
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:A3","startCell":"Data!A9:A11"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:A3","startCell":"Data!A9","destinationMode":"insert"}"#,
            ProblemCode::InvalidEdit,
        ),
        (
            r#"{"action":"moveCells","source":"Data!C5:D5","startCell":"Data!A9"}"#,
            ProblemCode::SplitsMerge,
        ),
    ] {
        let mut store = numbered();
        store.begin_mutation();
        store.set_number(0, 10, 1, 9.0, 0);
        store.commit_sources();
        put(
            &mut store,
            &[
                ("note", r#"{"id":"n1","cell":"H12","text":"last"}"#),
                ("merge", r#"{"id":"m1","area":"D5:D6"}"#),
                (
                    "protectedRange",
                    r#"{"id":"r1","areas":["F12"],"lockedWhen":"=FALSE"}"#,
                ),
                (
                    "sparklineGroup",
                    r#"{"id":"g1","sparklineType":"line","sparklines":[{"cell":"G12","source":{"name":"Totals"}}]}"#,
                ),
            ],
        );
        let before = whole_store(&store);

        let list = format!("[{edit}]");
        let refused = (EditStatus::Refused, Some(code), Vec::new());
        assert_eq!(outcome(&check(&mut store, &list)), refused, "check {edit}");
        assert_eq!(outcome(&apply(&mut store, &list).0), refused, "{edit}");
        assert_eq!(whole_store(&store), before, "{edit}");
    }
}
