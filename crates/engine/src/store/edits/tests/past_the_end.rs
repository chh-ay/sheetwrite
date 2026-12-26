//! Edits behind the last stored cell. How many cells a sheet stores is nothing that a user sees.

use sheetwrite_document::{EditStatus, ProblemCode};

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

const EDITS: [&str; 37] = [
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

/// What an edit says, and what the sheet holds after it.
fn told(size: Size, objects: Objects<'_>, edit: &str) -> (EditStatus, Vec<ProblemCode>, String) {
    let mut store = sheet_of(size);
    put(&mut store, objects);
    let result = apply(&mut store, &format!("[{edit}]")).0;
    let codes = codes(&result).into_iter().map(|(code, _)| code);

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
            held += &format!("{}/{}/{formula:?} ", cell.kind(), cell.num());
        }
    }
    (result.status, codes.collect(), held)
}

/// What the edits say and leave on a sheet of another size than [`SMALL`], where it differs.
fn differences(objects: Objects<'_>, others: &[Size]) -> Vec<String> {
    let mut wrong = Vec::new();
    for edit in EDITS {
        let small = told(SMALL, objects, edit);
        let told_there = others.iter().map(|&size| (size, told(size, objects, edit)));
        wrong.extend(
            told_there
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
