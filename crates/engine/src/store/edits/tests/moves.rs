//! Cells that get other places, on a real store.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos};
use sheetwrite_document::{
    from_json, Change, DocumentChanges, DocumentObject, EditResult, EditStatus, ObjectType,
    ProblemCode, SettingsChange, SheetId,
};

use super::{apply, check, codes, put, store};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;
use crate::types::KIND_EMPTY;

/// What an edit says about itself: its status, the first problem, and the moved cells.
type Outcome = (EditStatus, Option<ProblemCode>, Vec<String>);

fn outcome(result: &EditResult) -> Outcome {
    let moved = result.effects.moved_cells.as_slice().iter();
    (
        result.status,
        result.problems.as_slice().first().map(|one| one.code),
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
fn a_cell_that_a_cut_empties_stays_open_on_a_protected_sheet() {
    let open_cells = r#"[
        {"action":"writeCells","target":"Data!B2:B5","values":[[2],[3],[4],[5]]},
        {"action":"setCellStyle","target":"Data!B2:B5","style":{"protection":{"locked":false}}}
    ]"#;
    let are_open = |store: &CellStore| {
        [1, 2, 3, 4].map(|row| {
            let style = store.get_cell(0, row, 1).style();
            store.styles_as_json(&[style]).contains(r#""locked":false"#)
        })
    };

    // B2:B5 after the cut, as Excel leaves them.
    for (is_protected, source, start, expected) in [
        (true, "B3", "B5", [true; 4]),
        (true, "B2:B3", "B3", [true; 4]),
        (false, "B3", "B5", [true, false, true, true]),
    ] {
        let case = format!("{source} to {start}, protected: {is_protected}");
        let mut store = store();
        apply(&mut store, open_cells);
        if is_protected {
            let protection = SettingsChange::Protection(Some(Box::new(from_json("{}").unwrap())));
            let of_sheet = DocumentChanges {
                settings: vec![(SheetId::new("s1").unwrap(), protection)],
                ..DocumentChanges::default()
            };
            store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
        }

        let cut = format!(
            r#"[{{"action":"moveCells","source":"Data!{source}","startCell":"Data!{start}"}}]"#
        );
        let (result, made) = apply(&mut store, &cut);
        assert_eq!(codes(&result), [], "{case}");
        assert_eq!(are_open(&store), expected, "{case}");
        let first = usize_from_u32(u32::from(source == "B3")) + 1;
        assert_eq!(store.get_cell(0, first, 1).kind(), KIND_EMPTY, "{case}");

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!(are_open(&store), [true; 4], "undo {case}");
        assert_eq!(
            store.get_cell(0, first, 1).num().to_bits(),
            f64::from(u32::try_from(first).unwrap() + 1).to_bits(),
            "undo {case}"
        );
    }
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
            changed(&["Data!A2:A11 to Data!A3:A12"]),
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

    // Nothing is left to push below the last row.
    let last_cell = r#"[{"action":"insertCells","target":"Data!A12","shift":"down"}]"#;
    let result = apply(&mut numbered(), last_cell).0;
    assert_eq!(result.status, EditStatus::Unchanged);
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
        // Four rows are free behind the 9 in A8, and an insert at A9 doesn't push it.
        let has_room = places.iter().filter(|place| *place != "A9").count() <= 4;
        assert_eq!(at_once.0 == EditStatus::Changed, has_room, "{places:?}");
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
    let refused = [(
        ProblemCode::OutsideSheet,
        "Data!A1048575:B1048576".to_owned(),
    )];
    assert_eq!(codes(&apply(&mut filled, insert).0), refused);

    let mut unloaded = CellStore::new();
    let sheet = unloaded.new_paged_sheet(2, rows, 0, 1 << 20, 0).unwrap();
    unloaded.set_sheet_name(sheet, "s1", "Data");
    let result = apply(&mut unloaded, insert).0;
    let [(ProblemCode::NotLoaded, _)] = codes(&result)[..] else {
        panic!("{:?}", codes(&result));
    };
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
        // Each push alone has room, both together don't.
        (
            r#"{"action":"insertCells","target":"Data!B2,B4","shift":"down"}"#,
            ProblemCode::OutsideSheet,
        ),
        // The note in H12 would leave the sheet.
        (
            r#"{"action":"insertCells","target":"Data!H3","shift":"down"}"#,
            ProblemCode::OutsideSheet,
        ),
        // As would the sparkline in G12.
        (
            r#"{"action":"insertCells","target":"Data!G3","shift":"down"}"#,
            ProblemCode::OutsideSheet,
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
            r#"{"action":"moveCells","source":"Data!A1:A3","startCell":"Data!A11"}"#,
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
