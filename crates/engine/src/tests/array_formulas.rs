//! Array formulas entered with Ctrl+Shift+Enter, which fill a fixed area and
//! never spill. The values and the refused edits were recorded in Excel
//! 16.0.20625.

use super::*;
use sheetwrite_base::a1_notation::read_written_area;
use sheetwrite_base::Area;

/// 1, 2, 3, 4 in A1:A4 and 2, 4, 5, 8 in B1:B4.
fn numbers() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(14, 24);
    write_number_column(&mut store, sheet, 0, 0, &[1.0, 2.0, 3.0, 4.0]);
    write_number_column(&mut store, sheet, 1, 0, &[2.0, 4.0, 5.0, 8.0]);
    (store, sheet)
}

fn corners(area: Area) -> [usize; 4] {
    [
        area.first().row.index(),
        area.first().col.index(),
        area.last().row.index(),
        area.last().col.index(),
    ]
    .map(|index| usize::try_from(index).unwrap())
}

/// Enters `source` as an array formula over `cells`, such as `D1:D4`.
fn enter_array(store: &mut CellStore, sheet: u32, cells: &str, source: &str) {
    let [first_row, first_column, last_row, last_column] =
        corners(read_written_area(cells).expect(cells));
    let size = |first: usize, last: usize| u32::try_from(last - first + 1).unwrap();
    store.set_formula(sheet, first_row, first_column, source, 0);
    assert!(store.set_array_area(
        sheet,
        first_row,
        first_column,
        size(first_row, last_row),
        size(first_column, last_column)
    ));
    store.recompute(sheet);
}

/// What `cells` show, a row after the other: `1,2;3,4`.
fn shown_in(store: &CellStore, sheet: u32, cells: &str) -> String {
    let [first_row, first_column, last_row, last_column] =
        corners(read_written_area(cells).expect(cells));
    let row_text = |row| {
        let values: Vec<_> = (first_column..=last_column)
            .map(|column| shown(store, sheet, row, column))
            .collect();
        values.join(",")
    };
    (first_row..=last_row)
        .map(row_text)
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn an_array_formula_fills_its_area_as_in_excel() {
    for (cells, source, expected) in [
        ("D1", "=TRANSPOSE(A1:A4)", "1"),
        ("D2", "=ROUND(LINEST(B1:B4,A1:A4),9)", "1.9"),
        ("D3", "=A1:A4*2", "2"),
        ("D4", "=SUM(A1:A4*B1:B4)", "57"),
        ("F1:H3", "=A1:A2*10", "10,10,10;20,20,20;#N/A,#N/A,#N/A"),
        ("F5:G6", "=SEQUENCE(4,4)", "1,2;5,6"),
        ("F8:H9", "=SUM(A1:A4)", "10,10,10;10,10,10"),
        ("F11:G13", "={1,2,3}", "1,2;1,2;1,2"),
        ("F15:H16", "={7}", "7,7,7;7,7,7"),
        ("F18:G20", "=A1:B2", "1,2;2,4;#N/A,#N/A"),
        ("J1:J3", "=1/(A1:A2-1)", "#DIV/0!;1;#N/A"),
        ("J5:K6", "=A9:B10", "0,0;0,0"),
        ("J8:J10", "=FILTER(A1:A4,A1:A4>2)", "3;4;#N/A"),
        ("J12:K13", "=NA()", "#N/A,#N/A;#N/A,#N/A"),
        ("M7", "=ROWS(SEQUENCE(3))", "3"),
        ("M8", "=IF(A1:A4>2,A1:A4)", "FALSE"),
        ("M9", "=@A1:A4", "#VALUE!"),
        ("M10", "=INDEX(A1:A4,{2;3})", "2"),
    ] {
        let (mut store, sheet) = numbers();
        enter_array(&mut store, sheet, cells, source);

        assert_eq!(shown_in(&store, sheet, cells), expected, "{cells} {source}");
        assert!(store.blocked_spill_ranges(sheet).is_empty(), "{source}");
    }
}

#[test]
fn an_array_formula_in_one_cell_leaves_its_neighbours_alone() {
    let (mut store, sheet) = numbers();
    store.set_number(sheet, 1, 3, 99.0, 0);
    enter_array(&mut store, sheet, "D1", "=A1:A4*2");

    assert_eq!(shown_in(&store, sheet, "D1:D3"), "2;99;");

    // Written again without an area, the formula spills.
    store.set_formula(sheet, 0, 3, "=A1:A4*2", 0);
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, 0, 3), "#SPILL!");
}

#[test]
fn an_array_formula_keeps_its_area_when_rows_and_names_change() {
    let (mut store, sheet) = numbers();
    store.set_sheet_name(sheet, "Data", "Data");
    assert!(store.set_named_range("Rate", -1, sheet, 0, 1, 0, 1));
    enter_array(&mut store, sheet, "D1:D6", "=A1:A4*Rate");
    let filled = "2;4;6;8;#N/A;#N/A";
    assert_eq!(shown_in(&store, sheet, "D1:D6"), filled);

    assert!(store.add_rows(sheet, 0, 2).is_some());
    store.recompute(sheet);
    assert_eq!(shown_in(&store, sheet, "D3:D8"), filled);
    assert_eq!(
        store.formula_source(sheet, 2, 3).as_deref(),
        Some("=A3:A6*Rate")
    );

    // A name with another value binds the formula again, and a name that
    // becomes a formula parses it again.
    assert!(store.set_named_range("Rate", -1, sheet, 3, 1, 3, 1));
    store.recompute(sheet);
    assert_eq!(shown_in(&store, sheet, "D3:D8"), "4;8;12;16;#N/A;#N/A");
    assert!(store.set_named_formula("Rate", -1, "=SUM(Data!$B$3:$B$4)"));
    store.recompute(sheet);
    assert_eq!(shown_in(&store, sheet, "D3:D8"), "6;12;18;24;#N/A;#N/A");

    let mut copy = CellStore::read_memory_state(test_clock(), &store.export_memory_state())
        .expect("a transfer of this build");
    copy.recompute(sheet);
    assert_eq!(shown_in(&copy, sheet, "D3:D8"), "6;12;18;24;#N/A;#N/A");
}

#[test]
fn an_edit_of_part_of_an_array_is_found() {
    let (mut store, sheet) = numbers();
    let other = store.add_sheet(14, 24);
    enter_array(&mut store, sheet, "D1:D4", "=A1:A4*2");
    enter_array(&mut store, sheet, "F1", "=TRANSPOSE(A1:A4)");
    let array = vec![0, 3, 3, 3];
    assert_eq!(store.array_areas(sheet), [0, 3, 3, 3, 0, 5, 0, 5]);
    assert!(store.array_areas(other).is_empty());

    for (edited, refused) in [
        (&[1, 3, 1, 3][..], true),
        (&[1, 0, 1, 13], true),
        (&[0, 3, 3, 3], false),
        (&[0, 3, 1, 3, 2, 3, 3, 3], false),
        (&[0, 5, 0, 5], false),
        (&[4, 3, 9, 3], false),
    ] {
        let found = store.partly_edited_array(sheet, edited);
        assert_eq!(
            found,
            if refused { array.clone() } else { Vec::new() },
            "{edited:?}"
        );
        assert!(store.partly_edited_array(other, edited).is_empty());
    }

    // Any other formula in the cell is no array any more.
    store.set_formula(sheet, 0, 3, "=1", 0);
    assert!(store.partly_edited_array(sheet, &[1, 3, 1, 3]).is_empty());
}
