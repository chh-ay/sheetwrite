//! Edits behind the last stored cell. How many cells a sheet stores is nothing that a user sees.

mod on_every_screen;
mod random_screens;

use sheetwrite_base::{Area, Axis, LineShift, Lines, Shift};
use sheetwrite_document::{
    from_json, CellChange, Change, ChangeRefusal, DocumentChanges, EditStatus, MoveChange,
    ProblemCode, SettingsChange, SheetArea, SheetId,
};

use super::super::made_changes::tests::at;
use super::super::made_changes::MadeChanges;
use super::super::whole_store::whole_store;
use super::{apply, check, codes, put};
use crate::store::CellStore;

/// Rows and columns that a sheet stores.
type Size = (usize, usize);

/// The type of each object, and the object as JSON.
type Objects<'o> = &'o [(&'o str, &'o str)];

const SMALL: Size = (12, 8);
const LARGE: Size = (500, 40);
const ALL_ROWS: Size = (1_048_576, 8);
const ALL_COLUMNS: Size = (12, 16_384);

/// Numbers in A1:A12 and F1:F12, and formulas that read cells behind the small sheet.
fn sheet_of((rows, columns): Size) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(columns, rows);
    store.set_sheet_name(sheet, "s1", "Data");
    store.begin_mutation();
    for (row, number) in (0..12).zip(1_u32..) {
        store.set_number(sheet, row, 0, f64::from(number), 0);
        store.set_number(sheet, row, 5, f64::from(20 - number), 0);
    }
    store.set_number(sheet, 4, 2, 99.0, 0);
    store.set_formula(sheet, 1, 4, "=A14", 0);
    store.set_formula(sheet, 2, 4, "=I1", 0);
    store.set_formula(sheet, 3, 4, "=SUM(A10:A15)", 0);
    store.set_formula(sheet, 0, 7, "=A4", 0);
    store.commit_sources();
    store
}

const EDITS: [&str; 51] = [
    // Right behind the stored cells of column D follow those of column E, which has formulas.
    r#"{"action":"copyCells","source":"Data!D13:D16","target":"Data!I1","parts":["values"]}"#,
    r#"{"action":"copyCells","source":"Data!A10:A15","target":"Data!C1"}"#,
    r#"{"action":"copyCells","source":"Data!A1:H1","target":"Data!A20"}"#,
    r#"{"action":"copyCells","source":"Data!A1:A3","target":"Data!K4"}"#,
    r#"{"action":"copyCells","source":"Data!E2:E4","target":"Data!I11"}"#,
    r#"{"action":"copyCells","source":"Data!G1:J2","target":"Data!A5"}"#,
    r#"{"action":"copyCells","source":"Data!A20:A22","target":"Data!F1"}"#,
    r#"{"action":"copyCells","source":"Data!A:A","target":"Data!M:M"}"#,
    r#"{"action":"copyCells","source":"Data!1:1","target":"Data!21:21"}"#,
    r#"{"action":"fillCells","source":"Data!A11:A12","target":"Data!A11:A30"}"#,
    r#"{"action":"fillCells","source":"Data!A1:A2","target":"Data!A1:L2"}"#,
    r#"{"action":"insertCells","target":"Data!3:3"}"#,
    r#"{"action":"insertCells","target":"Data!21:21"}"#,
    r#"{"action":"insertCells","target":"Data!B:B"}"#,
    r#"{"action":"insertCells","target":"Data!L:L"}"#,
    r#"{"action":"insertCells","target":"Data!A3","shift":"down"}"#,
    r#"{"action":"insertCells","target":"Data!B11","shift":"down"}"#,
    r#"{"action":"insertCells","target":"Data!H3","shift":"down"}"#,
    r#"{"action":"insertCells","target":"Data!D3","shift":"right"}"#,
    r#"{"action":"insertCells","target":"Data!H5","shift":"right"}"#,
    r#"{"action":"insertCells","target":"Data!AD3","shift":"right"}"#,
    r#"{"action":"deleteCells","target":"Data!5:5"}"#,
    r#"{"action":"deleteCells","target":"Data!10:22"}"#,
    r#"{"action":"deleteCells","target":"Data!20:22"}"#,
    r#"{"action":"deleteCells","target":"Data!B:B"}"#,
    r#"{"action":"deleteCells","target":"Data!L:L"}"#,
    r#"{"action":"deleteCells","target":"Data!A3","shift":"up"}"#,
    r#"{"action":"deleteCells","target":"Data!B11:B12","shift":"up"}"#,
    r#"{"action":"deleteCells","target":"Data!B15:B16","shift":"up"}"#,
    r#"{"action":"deleteCells","target":"Data!H3","shift":"left"}"#,
    r#"{"action":"deleteCells","target":"Data!K4:K6","shift":"left"}"#,
    r#"{"action":"deleteCells","target":"Data!L4:L6","shift":"left"}"#,
    r#"{"action":"deleteCells","target":"Data!E11:E15","shift":"left"}"#,
    r#"{"action":"moveCells","source":"Data!A1","startCell":"Data!B21"}"#,
    r#"{"action":"moveCells","source":"Data!A1:B2","startCell":"Data!K5"}"#,
    r#"{"action":"moveCells","source":"Data!A10:A15","startCell":"Data!C1"}"#,
    r#"{"action":"moveCells","source":"Data!G1:J1","startCell":"Data!A5"}"#,
    r#"{"action":"moveCells","source":"Data!A10:C22","startCell":"Data!N1"}"#,
    r#"{"action":"moveCells","source":"Data!F4:L6","startCell":"Data!A30"}"#,
    r#"{"action":"moveCells","source":"Data!5:5","startCell":"Data!A1","destinationMode":"insert"}"#,
    r#"{"action":"moveCells","source":"Data!20:22","startCell":"Data!A1","destinationMode":"insert"}"#,
    r#"{"action":"clearCells","target":"Data!A20:C22"}"#,
    r#"{"action":"clearCells","target":"Data!B:B"}"#,
    r#"{"action":"setCellStyle","target":"Data!A20:C22","style":{"font":{"bold":true}}}"#,
    r#"{"action":"writeCells","target":"Data!B21","values":5}"#,
    r#"{"action":"writeCells","target":"Data!G200","values":5}"#,
    r#"{"action":"sortRows","target":"Data!A10:C22","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
    r#"{"action":"sortRows","target":"Data!F4:L6","keys":[{"column":"F","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
    // On and across Excel's last row.
    r#"{"action":"copyCells","source":"Data!A1:A2","target":"Data!A1048575"}"#,
    r#"{"action":"copyCells","source":"Data!A1:A3","target":"Data!A1048575"}"#,
    r#"{"action":"copyCells","source":"Data!A1048575:A1048576","target":"Data!C1"}"#,
];

const NOTE: &str = r#"{"id":"n","cell":"A14","text":"n"}"#;
const NOTE_ON_LAST_ROW: &str = r#"{"id":"r","cell":"A1048576","text":"n"}"#;
const NOTE_ON_LAST_COLUMN: &str = r#"{"id":"c","cell":"XFD3","text":"n"}"#;
const MERGE_ON_LAST_ROWS: &str = r#"{"id":"m","area":"H1048575:I1048576"}"#;
const RULE: &str = r#"{"id":"v","areas":["B2:B1048576"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=9"}}}}"#;
const FORMAT: &str =
    r#"{"id":"f","areas":["A2:C300"],"priority":1,"condition":{"formula":"=A2>3"}}"#;
const LOCKED_FAR: &str = r#"{"id":"r","areas":["G9:G400"]}"#;
const LOCKED_NEAR: &str = r#"{"id":"r","areas":["B20:B22","K4:L6"]}"#;
const LOCKED_BY_CELL: &str = r#"{"id":"r","areas":["B20:B22","K4:L6"],"lockedWhen":"=$A$1=1"}"#;
const LOCKED_BY_ROW: &str = r#"{"id":"r","areas":["B9:L400"],"lockedWhen":"=$A9=12"}"#;

/// What an edit says, and what the sheet holds after it, after its undo and after its redo.
type Told = (EditStatus, Vec<ProblemCode>, [String; 3]);

fn told(size: Size, objects: Objects<'_>, edit: &str) -> Told {
    let mut store = sheet_of(size);
    let bold =
        r#"[{"action":"setCellStyle","target":"Data!B1:B5","style":{"font":{"bold":true}}}]"#;
    assert_eq!(apply(&mut store, bold).0.status, EditStatus::Changed);
    put(&mut store, objects);

    let (result, made) = apply(&mut store, &format!("[{edit}]"));
    let codes = codes(&result).into_iter().map(|(code, _)| code);
    let edited = held(&store);
    let mut back = made.map(|own| own.changes.undo);
    let [undone, redone] = [(); 2].map(|()| {
        back = back.take().map(|own| store.make_undo(&own).unwrap().undo);
        store.recompute(0);
        held(&store)
    });
    (result.status, codes.collect(), [edited, undone, redone])
}

fn held(store: &CellStore) -> String {
    let kinds = [
        "protectedRange",
        "conditionalFormat",
        "merge",
        "note",
        "validationRule",
    ];
    let mut held = kinds
        .map(|kind| store.sheet_objects(0, kind).unwrap())
        .join("\n");
    for row in 0..45 {
        for column in 0..20 {
            let cell = store.get_cell(0, row, column);
            let formula = store.formula_source(0, row, column);
            let style = store.cell_style_id(0, row, column);
            held += &format!("{}/{}/{formula:?}/{style} ", cell.kind(), cell.num());
        }
    }
    held
}

/// What the edits say and leave on a sheet of another size than [`SMALL`], where it differs.
fn differences(objects: Objects<'_>, others: &[Size]) -> Vec<String> {
    let mut wrong = Vec::new();
    for edit in EDITS {
        let small = told(SMALL, objects, edit);
        let told_there = others.iter().map(|&size| (size, told(size, objects, edit)));
        wrong.extend(
            told_there
                // No sheet can store all columns down to Excel's last row.
                .filter(|(size, other)| *size != ALL_COLUMNS || other.1 != [ProblemCode::NoRoom])
                .filter(|(_, other)| *other != small)
                .map(|(size, other)| {
                    format!("{edit} with {objects:?}:\n  {SMALL:?} {small:?}\n  {size:?} {other:?}")
                }),
        );
    }
    wrong
}

#[test]
fn an_edit_does_the_same_however_many_cells_the_sheet_stores() {
    let everywhere: [Objects<'_>; 5] = [
        &[("protectedRange", LOCKED_NEAR)],
        &[("protectedRange", LOCKED_BY_CELL)],
        &[("protectedRange", LOCKED_BY_ROW)],
        &[
            ("protectedRange", LOCKED_FAR),
            ("conditionalFormat", FORMAT),
            ("validationRule", RULE),
            ("merge", r#"{"id":"m","area":"H11:I14"}"#),
        ],
        &[("note", NOTE), ("merge", r#"{"id":"m","area":"F11:F14"}"#)],
    ];
    let on_the_last_lines: [Objects<'_>; 2] = [
        &[("note", NOTE_ON_LAST_ROW), ("note", NOTE_ON_LAST_COLUMN)],
        &[("merge", MERGE_ON_LAST_ROWS)],
    ];

    let mut wrong: Vec<_> = everywhere
        .iter()
        .flat_map(|objects| differences(objects, &[LARGE]))
        .collect();
    for objects in on_the_last_lines {
        wrong.extend(differences(objects, &[LARGE, ALL_ROWS, ALL_COLUMNS]));
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Recorded in Excel. It writes `A1:A1048576` as `A:A`.
#[test]
fn references_to_the_last_lines_follow_an_insert_as_in_excel() {
    let row_3 = (Axis::Row, 2);
    let column_b = (Axis::Column, 1);
    let last_row = (Axis::Row, 1_048_575);
    let cases = [
        ("=SUM(A5:A1048576)", row_3, "=SUM(A6:A1048576)"),
        ("=SUM(A5:A1048576)", last_row, "=SUM(A5:A1048576)"),
        ("=SUM(A1048575:A1048576)", row_3, "=SUM(A1048576:A1048576)"),
        (
            "=SUM(A1048575:A1048576)",
            last_row,
            "=SUM(A1048575:A1048576)",
        ),
        ("=A1048576+1", row_3, "=#REF!+1"),
        ("=A1048576+1", last_row, "=#REF!+1"),
        ("=A1048576+1", column_b, "=A1048576+1"),
        ("=SUM(F3:XFD4)", column_b, "=SUM(G3:XFD4)"),
        ("=SUM(F3:XFD4)", row_3, "=SUM(F4:XFD5)"),
        ("=XFD3+1", column_b, "=#REF!+1"),
        ("=SUM(A5:A1048575)", row_3, "=SUM(A6:A1048576)"),
    ];
    for size in [SMALL, ALL_ROWS] {
        for (formula, (axis, first), after) in cases {
            let mut store = sheet_of(size);
            store.begin_mutation();
            store.set_formula(0, 0, 0, formula, 0);
            store.commit_sources();

            let insert = insert_of(Lines::new(axis, first, 1).unwrap());
            store.make_confirmed(&[insert]).unwrap();
            let source = store.formula_source(0, 0, 0);
            assert_eq!(source.as_deref(), Some(after), "{formula} on {size:?}");
        }
    }
}

/// Only a server that writes edits itself sends an insert that pushes content off.
#[test]
fn content_that_a_confirmed_insert_pushes_off_is_named_and_comes_back() {
    let row = |number| Lines::new(Axis::Row, number, 1).unwrap();
    let mut store = sheet_of(ALL_ROWS);
    let fill = r#"[{"action":"writeCells","target":"Data!B1048576","values":7},
        {"action":"setCellStyle","target":"Data!C1048576","style":{"font":{"bold":true}}}]"#;
    assert_eq!(apply(&mut store, fill).0.status, EditStatus::Changed);
    let last = |store: &CellStore| {
        let cell = store.get_cell(0, 1_048_575, 1).num();
        (cell, store.cell_style_id(0, 1_048_575, 2))
    };
    let before = last(&store);
    assert_ne!(before.1, 0);

    let made = store.make_confirmed(&[insert_of(row(2))]).unwrap();
    let [loss] = made.losses.as_slice() else {
        panic!("{:?}", made.losses)
    };
    assert_eq!(loss.code, ProblemCode::ChangedByOther);
    let place = loss.location.as_ref().map(ToString::to_string);
    assert_eq!(place.as_deref(), Some("Data!1048576:1048576"));
    assert_eq!(last(&store).1, 0);

    let redo = store.make_undo(&made.undo).unwrap().undo;
    assert_eq!(last(&store), before);
    store.make_undo(&redo).unwrap();
    assert_eq!(last(&store).1, 0);

    let blank = sheet_of(ALL_ROWS).make_confirmed(&[insert_of(row(2))]);
    assert_eq!(blank.unwrap().losses, []);
}

/// The second insert is on a sheet that isn't there, so the first one goes back, too.
#[test]
fn a_full_sheet_is_as_before_when_a_later_change_is_refused() {
    let gone = MoveChange::Shift {
        sheet: SheetId::new("gone").unwrap(),
        shift: Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 2, 1).unwrap())),
    };
    for (size, axis, last) in [
        (ALL_ROWS, Axis::Row, "Data!B1048576"),
        (ALL_COLUMNS, Axis::Column, "Data!XFD2"),
    ] {
        let mut store = sheet_of(size);
        let fill = format!(r#"[{{"action":"writeCells","target":"{last}","values":7}}]"#);
        assert_eq!(apply(&mut store, &fill).0.status, EditStatus::Changed);
        let before = whole_store(&store);

        let insert = insert_of(Lines::new(axis, 2, 1).unwrap());
        let refused = store.make_confirmed(&[insert, gone.clone().into()]);
        assert!(refused.is_err());
        assert_eq!(whole_store(&store), before);
    }
}

/// Nobody asks there whether the last lines are blank.
#[test]
fn the_old_call_still_refuses_an_insert_on_a_full_sheet() {
    assert!(sheet_of(ALL_ROWS).add_rows(0, 2, 1).is_none());
    assert!(sheet_of(ALL_COLUMNS).insert_cols(0, 2, 1).is_none());
}

/// Whoever made the edit may store more cells than this sheet does.
#[test]
fn somebody_elses_clear_of_whole_columns_ends_with_the_stored_cells() {
    let mut store = sheet_of(SMALL);
    let before = held(&store);
    let mut cleared = sheet_of(SMALL);
    apply(
        &mut cleared,
        r#"[{"action":"clearCells","target":"Data!A:F"}]"#,
    );

    let clear = CellChange::ClearCells(SheetArea {
        sheet_id: SheetId::new("s1").unwrap(),
        area: Area::new(at(0, 0), at(1_048_575, 5)),
    });
    let made = store.make_confirmed(&[clear.into()]).unwrap();
    assert_eq!(held(&store), held(&cleared));

    store.make_undo(&made.undo).unwrap();
    store.recompute(0);
    assert_eq!(held(&store), before);
}

fn insert_of(lines: Lines) -> Change {
    let shift = Shift::Lines(LineShift::Insert(lines));
    let sheet = SheetId::new("s1").unwrap();
    MoveChange::Shift { sheet, shift }.into()
}

type MakeChanges = fn(&mut CellStore, &[Change]) -> Result<MadeChanges, ChangeRefusal>;

/// What a screen that stores `size` holds after an insert, after its undo and after its redo.
fn after_insert(
    size: Size,
    objects: Objects<'_>,
    inserted: Lines,
    make: MakeChanges,
) -> Result<[String; 3], ChangeRefusal> {
    let mut store = sheet_of(size);
    let across_the_end = [
        "=SUM(A1:A1048576)",
        "=SUM(A:A)",
        "=SUM(A5:A1048576)",
        "=SUM(A1048575:A1048576)",
        "=A1048576+1",
        "=SUM(A3:XFD3)",
        "=SUM(F3:XFD4)",
        "=XFD3+1",
    ];
    store.begin_mutation();
    for (row, formula) in across_the_end.into_iter().enumerate() {
        store.set_formula(0, row, 6, formula, 0);
    }
    store.commit_sources();
    put(&mut store, objects);
    store.recompute(0);

    let mut back = make(&mut store, &[insert_of(inserted)])?.undo;
    store.recompute(0);
    let edited = held(&store);
    let [undone, redone] = [(); 2].map(|()| {
        back = store.make_undo(&back).unwrap().undo;
        store.recompute(0);
        held(&store)
    });
    Ok([edited, undone, redone])
}

/// Whoever inserts the lines can't know how many the other screens store.
#[test]
fn an_insert_does_the_same_on_every_screen() {
    let on_the_end: [Objects<'_>; 3] = [
        &[],
        &[("note", NOTE_ON_LAST_ROW), ("note", NOTE_ON_LAST_COLUMN)],
        &[("merge", MERGE_ON_LAST_ROWS), ("validationRule", RULE)],
    ];
    let inserts = [
        (Axis::Row, 2, 1),
        (Axis::Row, 20, 3),
        (Axis::Row, 1_048_574, 1),
        (Axis::Row, 1_048_575, 1),
        (Axis::Column, 2, 1),
        (Axis::Column, 9, 3),
        (Axis::Column, 16_383, 1),
    ];

    let mut wrong = Vec::new();
    for objects in on_the_end {
        for (axis, first, count) in inserts {
            let lines = Lines::new(axis, first, count).unwrap();
            let full = match axis {
                Axis::Row => ALL_ROWS,
                Axis::Column => ALL_COLUMNS,
            };
            let own = after_insert(SMALL, objects, lines, CellStore::make_own);
            assert!(own.is_ok(), "{lines:?} with {objects:?}: {own:?}");
            let others: [(Size, MakeChanges); 3] = [
                (full, CellStore::make_own),
                (SMALL, CellStore::make_confirmed),
                (full, CellStore::make_confirmed),
            ];
            let told = others.map(|(size, make)| (size, after_insert(size, objects, lines, make)));
            let different = told.iter().filter(|(_, other)| *other != own);
            wrong.extend(different.map(|(size, other)| {
                format!("{lines:?} with {objects:?}:\n  own {own:?}\n  {size:?} {other:?}")
            }));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_sheet_whose_stored_cells_are_all_deleted_goes_on() {
    let write = r#"{"action":"enterText","target":"Data!B2","text":"5"}"#;
    let insert = r#"{"action":"insertCells","target":"Data!1:1"}"#;
    for target in ["A:H", "1:12", "A:Z"] {
        let delete = format!(r#"{{"action":"deleteCells","target":"Data!{target}"}}"#);
        for lists in [
            vec![format!("[{delete}]"), format!("[{write},{insert}]")],
            vec![format!("[{delete},{write},{insert}]")],
        ] {
            let mut store = sheet_of(SMALL);
            for list in &lists {
                let result = apply(&mut store, list).0;
                assert_eq!(result.status, EditStatus::Changed, "{list}: {result:?}");
            }
            assert_eq!(store.get_cell(0, 2, 1).num(), 5.0, "{lists:?}");
        }
    }
}

#[test]
fn a_refused_edit_leaves_the_size_of_the_sheet() {
    for far in ["A60", "Z3", "A1048576"] {
        let mut store = sheet_of(SMALL);
        put(
            &mut store,
            &[("protectedRange", r#"{"id":"r1","areas":["B2"]}"#)],
        );
        let size = |store: &CellStore| (store.row_count(0), store.col_count(0), store.is_paged(0));
        let before = size(&store);

        let list = format!(
            r#"[{{"action":"enterText","target":"Data!{far}","text":"7"}},{{"action":"enterText","target":"Data!B2","text":"7"}}]"#
        );
        let _ = check(&mut store, &list);
        assert_eq!(size(&store), before, "{far} is only checked");
        assert_eq!(apply(&mut store, &list).0.status, EditStatus::Refused);
        assert_eq!(size(&store), before, "{far}");
        assert_eq!(store.get_cell(0, 4, 0).num(), 5.0, "{far}");
        assert_eq!(store.get_cell(0, 0, 7).num(), 4.0, "{far}");
    }
}

#[test]
fn blank_cells_behind_the_stored_ones_count() {
    for (formula, expected) in [
        ("=COUNTBLANK(B1:B100)", 100.0),
        ("=COUNTIF(B1:B100,\"\")", 100.0),
        ("=SUMPRODUCT(--(B1:B100=\"\"))", 100.0),
        ("=ROWS(B1:B100)", 100.0),
        ("=SUM(--(B1:B100=0))", 100.0),
        ("=ROWS(FILTER(B1:B100,B1:B100=\"\"))", 100.0),
        ("=COUNTBLANK(B:B)", 1_048_576.0),
        ("=COUNTBLANK(G5:Z6)", 40.0),
    ] {
        let mut store = sheet_of(SMALL);
        store.set_formula(0, 0, 3, formula, 0);
        store.recompute(0);
        assert_eq!(store.get_cell(0, 0, 3).num(), expected, "{formula}");

        let far = r#"[{"action":"enterText","target":"Data!A60","text":"7"}]"#;
        assert_eq!(apply(&mut store, far).0.status, EditStatus::Changed);
        let grown = store.get_cell(0, 0, 3).num();
        assert_eq!(grown, expected, "{formula} on the larger sheet");
    }
}

#[test]
fn spare_rows_stay_within_the_limit_of_dense_cells() {
    const CELLS_MAX: usize = 200;
    let dense_cells = |store: &CellStore| -> usize {
        let sheets = store.sheets.iter();
        sheets.map(|data| data.cells.dense_cells()).sum()
    };

    let mut store = sheet_of(SMALL);
    store.set_dense_cells_max(CELLS_MAX);
    let near = r#"[{"action":"enterText","target":"Data!A20","text":"7"}]"#;
    assert_eq!(apply(&mut store, near).0.status, EditStatus::Changed);
    assert!(!store.is_paged(0), "160 cells fit");
    assert!(dense_cells(&store) <= CELLS_MAX, "{}", dense_cells(&store));

    let mut wide = CellStore::new();
    let sheet = wide.add_sheet(8, 2);
    wide.set_sheet_name(sheet, "s1", "Data");
    let last_column = r#"[{"action":"enterText","target":"Data!XFD2","text":"7"}]"#;
    assert_eq!(apply(&mut wide, last_column).0.status, EditStatus::Changed);
    assert_eq!(wide.get_cell(sheet, 1, 16_383).num(), 7.0);
    assert_eq!(
        dense_cells(&wide),
        2 * 16_384,
        "a wide sheet takes no spare rows"
    );
}

#[test]
fn a_data_source_without_rows_is_a_sheet_without_cells() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(3, 0, 16, 1 << 20, 100);
    store.set_sheet_name(sheet, "s1", "Data");

    for (target, code) in [
        ("Data!A1", ProblemCode::OutsideSheet),
        ("Missing!A1", ProblemCode::SheetNotFound),
    ] {
        let edit = format!(r#"[{{"action":"enterText","target":"{target}","text":"7"}}]"#);
        let result = apply(&mut store, &edit).0;
        assert_eq!(codes(&result), [(code, target.to_owned())]);
    }
}

/// All cells of a sheet are 17 billion. Columns B and K are open, and K is stored only on the
/// larger sheet.
#[test]
fn whole_columns_of_a_protected_sheet_are_asked_at_once() {
    let columns = r#"[
        {"firstIndex":1,"lastIndex":1,"settings":{"format":{"protection":{"locked":false}}}},
        {"firstIndex":10,"lastIndex":10,"settings":{"format":{"protection":{"locked":false}}}}
    ]"#;
    let link = r#"{"id":"l1","areas":["B30","K700:K800"],"target":{"web":"https://example.com"}}"#;
    let everything = "Data!A:XFD";

    for size in [SMALL, LARGE] {
        for (target, is_refused) in [
            (everything, true),
            ("Data!C:C", true),
            ("Data!B:C", true),
            ("Data!B:B", false),
            ("Data!K:K", false),
        ] {
            let mut store = sheet_of(size);
            put(&mut store, &[("link", link)]);
            let sheet_id = SheetId::new("s1").unwrap();
            let settings = [
                SettingsChange::Columns(from_json(columns).unwrap()),
                SettingsChange::Protection(Some(Box::new(from_json("{}").unwrap()))),
            ];
            let of_sheet = DocumentChanges {
                settings: settings.map(|change| (sheet_id.clone(), change)).into(),
                ..DocumentChanges::default()
            };
            store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();

            let edit = format!(r#"[{{"action":"writeCells","target":"{target}","values":3}}]"#);
            let result = apply(&mut store, &edit).0;
            let reasons = codes(&result);
            assert_eq!(
                result.status == EditStatus::Refused,
                is_refused,
                "{size:?} {target}: {reasons:?}"
            );
        }
    }
}

/// Nothing is written there, but the edit names the cells.
#[test]
fn locked_blank_cells_of_whole_lines_refuse_an_edit_behind_the_stored_ones() {
    let locked = r#"{"id":"r","areas":["K5","B30"]}"#;
    let bold = r#"[{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true}}}]"#;
    for edit in [
        r#"{"action":"copyCells","source":"Data!3:3","target":"Data!5:5","parts":["content"]}"#,
        r#"{"action":"copyCells","source":"Data!A:A","target":"Data!B:B"}"#,
        r#"{"action":"copyCells","source":"Data!A:A","target":"Data!B:B","parts":["styles"]}"#,
        r#"{"action":"fillCells","source":"Data!4:4","target":"Data!5:5"}"#,
        r#"{"action":"writeCells","target":"Data!5:5","values":3}"#,
        r#"{"action":"enterText","target":"Data!B:B","text":"3"}"#,
        r#"{"action":"clearCells","target":"Data!B:B"}"#,
        r#"{"action":"moveCells","source":"Data!B:B","startCell":"Data!F1"}"#,
        r#"{"action":"moveCells","source":"Data!A:A","startCell":"Data!B1"}"#,
        r#"{"action":"sortRows","target":"Data!A:C","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#,
        r#"{"action":"setCellStyle","target":"Data!5:5","style":{"font":{"bold":true}}}"#,
    ] {
        for size in [SMALL, LARGE] {
            let mut store = sheet_of(size);
            apply(&mut store, bold);
            put(&mut store, &[("protectedRange", locked)]);

            let result = apply(&mut store, &format!("[{edit}]")).0;
            assert_eq!(result.status, EditStatus::Refused, "{size:?} {edit}");

            let reasons = codes(&result);
            assert!(
                reasons
                    .iter()
                    .all(|(code, _)| *code == ProblemCode::Protected),
                "{size:?} {edit}: {reasons:?}"
            );
        }
    }
}
