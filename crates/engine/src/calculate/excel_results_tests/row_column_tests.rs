//! ROW and COLUMN of a reference to several cells. The values were recorded in
//! Excel 16.0.20625, except where a comment says otherwise.

use super::*;
use crate::sheet::sheet_handle::SheetHandle;
use crate::tests::support::{decode_window, set_header_table};

#[test]
fn row_and_column_list_every_row_or_column() {
    let cases: &[SpillCase<'_>] = &[
        ("=ROW(Data!A1:A6)", 1, &["1", "2", "3", "4", "5", "6"]),
        ("=COLUMN(A1:C1)", 3, &["1", "2", "3"]),
        ("=ROW(1:3)", 1, &["1", "2", "3"]),
        ("=ROW(DROP(Data!A1:A6,1))", 1, &["2", "3", "4", "5", "6"]),
        ("=ROW(TAKE(Data!A1:A6,3))", 1, &["1", "2", "3"]),
        (
            "=ROW(INDEX(Data!A1:A6,0,0))",
            1,
            &["1", "2", "3", "4", "5", "6"],
        ),
        ("=ROW(IF(TRUE,Data!A2:A3))", 1, &["2", "3"]),
        // N reads only the first cell of a reference, but ROW gives a list.
        ("=N(ROW(Data!A1:A3))", 1, &["1", "2", "3"]),
        ("=SUM(N(ROW(Data!A1:A3)))", 1, &["6"]),
        (
            "=ROW(CHOOSE(1,Data!A1:A6,Data!A1))",
            1,
            &["1", "2", "3", "4", "5", "6"],
        ),
        (
            "=ROW(LET(x,Data!A1:A6,x))",
            1,
            &["1", "2", "3", "4", "5", "6"],
        ),
        (
            "=ROW(LAMBDA(x,x)(Data!A1:A6))",
            1,
            &["1", "2", "3", "4", "5", "6"],
        ),
        // Not recorded: the same list through a reference found at run time.
        ("=ROW(OFFSET(Data!A1,1,0,3))", 1, &["2", "3", "4"]),
        ("=ROW(INDIRECT(\"2:4\"))", 1, &["2", "3", "4"]),
        ("=COLUMN(OFFSET(Data!A1,0,1,1,3))", 3, &["2", "3", "4"]),
    ];

    assert_spills(cases);
}

#[test]
fn a_reference_to_one_row_or_column_gives_one_number() {
    assert_spills(&[
        ("=COLUMN(Data!A1:A6)", 1, &["1", ""]),
        ("=ROW(Data!A2:C2)", 2, &["2", ""]),
        // As a list of one number, it would make WRAPROWS give one cell.
        (
            "=WRAPROWS(Data!A1:A3,2,ROW(Data!A1:A1))",
            2,
            &["1", "2", "3", "1"],
        ),
    ]);

    assert_results(&[
        ("=ROW(LAMBDA(x,x))", "#VALUE!"),
        ("=COLUMN(LAMBDA(x,x))", "#VALUE!"),
        ("=ROW((Data!A1:A2,Data!A4))", "#REF!"),
        ("=@ROW(Data!A2:A4)", "2"),
    ]);
}

/// `Data` has 12 rows and 6 columns, so these ranges reach past its end, where
/// Excel has empty cells.
#[test]
fn a_list_has_every_row_and_pairs_with_empty_cells_past_the_sheet() {
    assert_results(&[
        ("=SUM(ROW(A:A))", "549756338176"),
        ("=ROWS(ROW(A:A))", "1048576"),
        ("=COLUMNS(COLUMN(1:1))", "16384"),
        // The rest follows from the lists by arithmetic.
        ("=SUMPRODUCT(ROW(1:365))", "66795"),
        ("=SUMPRODUCT((Data!A1:A1000=2)*ROW(Data!A1:A1000))", "2"),
        ("=SUMPRODUCT((Data!B1:B1000=20)*ROW(1:1000))", "2"),
        ("=MAX((Data!A:A<>\"\")*ROW(Data!A:A))", "3"),
        ("=MAX(IF(Data!A:A<>\"\",ROW(Data!A:A)))", "3"),
        ("=MAX((Data!A1:A1000=\"\")*ROW(Data!A1:A1000))", "1000"),
        ("=MIN(IF(Data!A1:A1000=\"\",ROW(Data!A1:A1000)))", "4"),
        // A read of the same rows elsewhere in the formula changes no list.
        ("=SUM(ROW(Data!A1:A1000))+SUM(Data!A1:A1000)", "500506"),
        (
            "=SUMPRODUCT(--ISNA(MATCH(ROW(Data!A1:A20),Data!A1:A20,0)))",
            "17",
        ),
        (
            "=SUMPRODUCT(--(COUNTIF(Data!A1:A20,ROW(Data!A1:A20))=0))",
            "17",
        ),
        // Rows that don't start together, and values that come from elsewhere.
        ("=SUMPRODUCT((Data!A2:A1001=3)*ROW(Data!A1:A1000))", "2"),
        (
            "=SUMPRODUCT((OFFSET(Data!A1,0,0,1000)=3)*ROW(Data!A1:A1000))",
            "3",
        ),
        (
            "=SUMPRODUCT((INDIRECT(\"Data!A1:A1000\")=3)*ROW(INDIRECT(\"1:1000\")))",
            "3",
        ),
        ("=LAMBDA(r,SUMPRODUCT((r=3)*ROW(r)))(Data!A1:A1000)", "3"),
        (
            "=LET(is,Data!A1:A1000=3,SUMPRODUCT(is*ROW(Data!A1:A1000)))",
            "3",
        ),
        ("=LET(x,Data!A1:A1000,SUMPRODUCT((x=3)*ROW(x)))", "3"),
    ]);
}

/// Neither calculates the formula of the cell it stands in.
#[test]
fn a_preview_and_a_conditional_rule_pair_lists_like_a_cell() {
    const PAIR: &str = "=SUMPRODUCT((Data!$A$1:$A$1000=3)*ROW(Data!$A$1:$A$1000))";
    let (mut store, report) = data_workbook(2, 3);
    store.set_formula(report, 0, 0, "=SUM(Data!A1:A20)", 0);
    store.commit_sources();

    for (source, expected) in [(PAIR, 3.0), ("=SUM(ROW(Data!A1:A20))", 210.0)] {
        for column in 0..2 {
            let preview = store.preview_formula(SheetHandle::from_raw(report), 0, column, source);
            assert_eq!(preview.number(), expected, "{source} in column {column}");
        }
    }

    store.set_conditional_rules(
        report,
        &[6],
        &[0, 0, 2, 0],
        &[0.0],
        vec![format!("{PAIR}=ROW(A1)")],
        &[0],
        &[],
        Vec::new(),
        &[],
    );
    let window = decode_window(store.get_window(report, 0, 3, &[0]));
    assert_eq!(window.cond_matches, vec![0, 0, 1], "only row 3 matches");
}

/// By arithmetic from the recorded lists: how workbooks use ROW and COLUMN.
#[test]
fn lists_of_rows_work_inside_other_functions() {
    assert_results(&[
        ("=SUMPRODUCT(ROW(Data!A1:A5))", "15"),
        ("=SUMPRODUCT((MOD(ROW(Data!A1:A3),2)=1)*Data!B1:B3)", "40"),
        ("=SUM(LARGE(Data!B1:B3,ROW(Data!A1:A2)))", "50"),
        ("=SUM(SMALL(Data!B1:B3,ROW(INDIRECT(\"1:2\"))))", "30"),
        (
            "=INDEX(Data!B1:B3,SMALL(IF(Data!A1:A3>1,ROW(Data!A1:A3)),2))",
            "30",
        ),
        ("=SUMPRODUCT((MOD(COLUMN(Data!A1:C1),2)=1)*Data!A1:C1)", "5"),
        ("=SUM(--MID(1234,ROW(1:4),1))", "10"),
    ]);
}

#[test]
fn row_lists_the_rows_of_a_name_and_of_a_table_column() {
    let (mut store, report) = data_workbook(8, 8);
    assert!(store.set_named_range("Spot", -1, 1, 1, 0, 2, 0));
    assert!(set_header_table(
        &mut store,
        ("t1", "Sales"),
        1,
        [0, 0, 3, 1],
        &[("a", "Item"), ("b", "Amount")],
    ));
    store.set_formula(report, 0, 0, "=ROW(Spot)", 0);
    store.set_formula(report, 0, 1, "=ROW(Sales[Amount])", 0);
    store.commit_sources();

    let column = |column| [0, 1, 2].map(|row| shown(&store, report, row, column));
    assert_eq!(column(0), ["2", "3", ""]);
    assert_eq!(column(1), ["2", "3", "4"]);
}

#[test]
fn a_blocked_list_shows_spill_and_an_edit_changes_its_length() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 8);
    store.set_number(sheet, 1, 2, 5.0, 0);
    store.set_formula(sheet, 0, 2, "=ROW(A1:A3)", 0);
    store.set_formula(sheet, 0, 3, "=SUM(ROW(A5:A6))", 0);
    store.commit_sources();
    assert_eq!(shown(&store, sheet, 0, 2), "#SPILL!");

    store.clear_cell(sheet, 1, 2, 0);
    store.recompute(sheet);
    assert_eq!(
        [0, 1, 2].map(|row| shown(&store, sheet, row, 2)),
        ["1", "2", "3"]
    );
    assert_eq!(shown(&store, sheet, 0, 3), "11");

    store.remove_rows(sheet, 5, 1);
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, 0, 3), "5");
}
