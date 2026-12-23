//! Cells between a sheet's last row or column and Excel's edge are empty.
//!
//! A sheet that is large enough to store every cell shows what is right: the
//! same formulas must show the same on a sheet that ends at its data.

use super::*;

/// The numbers of each column of `Data`.
const DATA: [f64; DATA_ROWS] = [1.0, 2.0, 3.0, 4.0];
const DATA_ROWS: usize = 4;
const DATA_COLUMNS: usize = 2;
const ROOMY: usize = 30;

/// Formulas that read past `Data!A1:B4`, one or more for each way the engine
/// reads a reference. The ranges have three rows, as many as `Data` keeps in
/// every test: a longer one is cut to the sheet's size. Lookups that search
/// from the top have longer ones, several in each list.
const FORMULAS: &[&str] = &[
    "=Data!A9",
    "=Data!A2+Data!A9",
    "=Data!A9&\"x\"",
    "=ISBLANK(Data!A9)",
    "=IF(Data!A9=\"\",\"empty\",Data!A9)",
    "=IFERROR(Data!A9,\"error\")",
    "=LET(q,Data!A9,q+1)",
    "=CELL(\"contents\",Data!A9)",
    "=TYPE(Data!A9)",
    "=Data!H2",
    "=SUM(Data!A9:A11)",
    "=SUM(Data!A9:A11,1)",
    "=MAX(Data!H1:I4)",
    "=COUNT(Data!A9:A11)",
    "=AVERAGE(Data!A9:A11)",
    "=SUMSQ(Data!H1:H3)",
    "=SUMSQ(Data!A9:A11)",
    "=SUMXMY2(Data!A9:A11,Data!B9:B11)",
    "=SUMX2MY2(Data!A1:A3,Data!H1:H3)",
    "=SUMX2PY2(Data!H1:H3,Data!A1:A3)",
    "=SUMX2MY2(Data!A9:A11,Formulas!C1:C3)",
    "=MEDIAN(Data!A9:A11)",
    "=SMALL(Data!A9:A11,1)",
    "=CORREL(Data!A9:A11,Data!B9:B11)",
    "=SUBTOTAL(9,Data!A9:A11)",
    "=AGGREGATE(9,6,Data!A9:A11)",
    "=COUNTIF(Data!A9:A11,\"<>5\")",
    "=SUMIF(Data!A9:A11,0,Data!B9:B11)",
    "=SUMIFS(Data!A9:A11,Data!B9:B11,\">0\")",
    "=SUMPRODUCT(Data!A9:A11,Data!B9:B11)",
    "=SUMPRODUCT(Data!A9:A11*2)",
    "=MATCH(3,Data!A9:A11,0)",
    "=XLOOKUP(3,Data!A9:A11,Data!B9:B11,-1)",
    "=XLOOKUP(2,Data!A1:A4,Data!H1:H4)",
    "=VLOOKUP(2,Data!A1:E4,5,FALSE)",
    "=VLOOKUP(2,Data!A1:E4,6,FALSE)",
    "=HLOOKUP(1,Data!A1:B12,9,FALSE)",
    "=MATCH(3,Data!A1:A12,0)",
    "=MATCH(9,Data!A1:A12,0)",
    "=XMATCH(4,Data!A1:A12)",
    "=XLOOKUP(3,Data!A1:A12,Data!B1:B12)",
    "=XLOOKUP(9,Data!A1:A12,Data!B1:B12,\"none\")",
    "=XLOOKUP(\"\",Data!A1:A12,Data!B1:B12,\"none\")",
    "=VLOOKUP(4,Data!A1:B12,2,FALSE)",
    "=VLOOKUP(9,Data!A1:B12,2,FALSE)",
    "=INDEX(Data!A1:A12,9)",
    "=INDEX(Data!A1:A12,13)",
    "=SUM(INDEX(Data!A1:A12,9):Data!A11)",
    "=OFFSET(Data!A1,8,0)",
    "=SUM(OFFSET(Data!A1,8,0,3,1))",
    "=INDIRECT(\"Data!A9\")",
    "=SUM(INDIRECT(\"Data!A9:A11\"))",
    "=SUM((Data!A9:A11,Data!A2))",
    "=ISFORMULA(Data!A9)",
    "=ROWS(TRIMRANGE(Data!A9:A11))",
    "=Below",
    "=SUM(BelowRange)",
    "=Data!A1048576",
    "=OFFSET(Data!A1048576,1,0)",
];

#[derive(Clone, Copy)]
enum DataCells {
    Numbers,
    /// Lookups read a list of formulas in their own way.
    Formulas,
}

/// The formulas on a sheet of their own beside a `Data` sheet of this size.
fn workbook(cells: DataCells, rows: usize, columns: usize) -> (CellStore, u32, u32) {
    let mut store = CellStore::new();
    let data = store.add_sheet(columns, rows);
    let formulas = store.add_sheet(3, FORMULAS.len());
    assert!(store.set_sheet_name(data, "data", "Data"));
    assert!(store.set_sheet_name(formulas, "formulas", "Formulas"));
    store.set_formula(formulas, 1, 2, "=1/0", 0);
    assert!(store.set_named_formula("Below", -1, "=Data!$A$9"));
    assert!(store.set_named_formula("BelowRange", -1, "=Data!$A$9:$A$11"));

    for (row, number) in DATA.into_iter().enumerate() {
        for column in 0..DATA_COLUMNS {
            match cells {
                DataCells::Numbers => {
                    store.set_number(data, row, column, number, 0);
                }
                DataCells::Formulas => {
                    store.set_formula(data, row, column, &format!("={number}+0"), 0);
                }
            }
        }
    }

    for (row, formula) in FORMULAS.iter().enumerate() {
        store.set_formula(formulas, row, 0, formula, 0);
    }
    store.commit_sources();
    (store, data, formulas)
}

fn assert_same_as_with_room(edit: impl Fn(&mut CellStore, u32)) {
    for cells in [DataCells::Numbers, DataCells::Formulas] {
        assert_same_for(cells, &edit);
    }
}

fn assert_same_for(cells: DataCells, edit: impl Fn(&mut CellStore, u32)) {
    let [small, roomy] = [(DATA_ROWS, DATA_COLUMNS), (ROOMY, ROOMY)].map(|(rows, columns)| {
        let (mut store, data, formulas) = workbook(cells, rows, columns);
        edit(&mut store, data);
        store.commit_sources();

        let results = (0..FORMULAS.len()).map(|row| {
            let text = store.formula_source(formulas, row, 0).unwrap_or_default();
            format!("{text} shows {}", shown(&store, formulas, row, 0))
        });
        results.collect::<Vec<_>>()
    });

    let differences: Vec<_> = small
        .iter()
        .zip(&roomy)
        .filter(|(left, right)| left != right)
        .collect();
    assert!(differences.is_empty(), "{differences:#?}");
}

#[test]
fn a_cell_past_the_last_row_or_column_reads_as_empty() {
    assert_same_as_with_room(|_, _| {});

    let (store, _, formulas) = workbook(DataCells::Numbers, DATA_ROWS, DATA_COLUMNS);
    let shows = |formula: &str| {
        let row = FORMULAS.iter().position(|&listed| listed == formula);
        shown(&store, formulas, row.unwrap(), 0)
    };
    assert_eq!(shows("=Data!A9"), "0");
    assert_eq!(shows("=Below"), "0");
    assert_eq!(shows("=IF(Data!A9=\"\",\"empty\",Data!A9)"), "empty");
    assert_eq!(shows("=AVERAGE(Data!A9:A11)"), "#DIV/0!");
    assert_eq!(shows("=SUMX2MY2(Data!A9:A11,Formulas!C1:C3)"), "#DIV/0!");
    assert_eq!(shows("=INDEX(Data!A1:A12,13)"), "#REF!");
    assert_eq!(shows("=OFFSET(Data!A1048576,1,0)"), "#REF!");
}

#[test]
fn a_formula_follows_a_cell_that_the_sheet_grows_to() {
    assert_same_as_with_room(|store, data| {
        assert!(store.resize_rows(data, ROOMY) && store.resize_columns(data, ROOMY));
        store.set_number(data, 8, 0, 3.0, 0);
        store.set_number(data, 1, 7, 7.0, 0);
    });
}

#[test]
fn edits_above_move_a_reference_past_the_last_row() {
    assert_same_as_with_room(|store, data| {
        assert!(store.add_rows(data, 0, 2).is_some());
    });
    assert_same_as_with_room(|store, data| {
        assert!(store.remove_rows(data, 1, 1).is_some());
    });
}

#[test]
fn a_reference_to_a_removed_sheet_stays_an_error() {
    let (mut store, data, formulas) = workbook(DataCells::Numbers, DATA_ROWS, DATA_COLUMNS);
    assert!(store.remove_sheet(data));
    store.commit_sources();

    assert_eq!(shown(&store, formulas, 0, 0), "#REF!");
}

/// Excel saves no cell for an empty one, so what a link didn't save is empty,
/// between the saved cells and past them.
#[test]
fn a_cell_that_was_not_saved_with_a_link_is_empty() {
    let formulas = [
        ("=[Budget.xlsx]Annual!A2", "0"),
        ("=[Budget.xlsx]Annual!A9", "0"),
        ("=[Budget.xlsx]Annual!D1", "0"),
        ("=IF(ISBLANK([Budget.xlsx]Annual!A9),\"empty\",1)", "empty"),
        ("=SUM([Budget.xlsx]Annual!A9:A11)", "0"),
        ("=SUM([Budget.xlsx]Annual!A1:A11)", "16"),
        ("=SUMSQ([Budget.xlsx]Annual!D1:D3)", "0"),
        ("=COUNTIF([Budget.xlsx]Annual!A9:A11,5)", "0"),
        ("=COUNTBLANK([Budget.xlsx]Annual!A1:B7)", "11"),
        ("=INDEX([Budget.xlsx]Annual!A1:A12,9)", "0"),
        ("=OFFSET([Budget.xlsx]Annual!A1,8,0)", "0"),
        ("=VLOOKUP(7,[Budget.xlsx]Annual!A1:E3,2,FALSE)", "8"),
        ("=VLOOKUP(7,[Budget.xlsx]Annual!A1:E3,5,FALSE)", "0"),
        (
            "=XLOOKUP(7,[Budget.xlsx]Annual!A1:A3,[Budget.xlsx]Annual!D1:D3)",
            "0",
        ),
        ("=[Budget.xlsx]Missing!A9", "#REF!"),
    ];
    let mut store = CellStore::new();
    let report = store.add_sheet(1, formulas.len());
    let annual = store.add_external_sheet("Budget.xlsx", "Annual", 2, 3);
    store.set_number(annual, 0, 0, 7.0, 0);
    store.set_number(annual, 0, 1, 8.0, 0);
    store.set_number(annual, 2, 0, 9.0, 0);
    for (row, (formula, _)) in formulas.iter().enumerate() {
        store.set_formula(report, row, 0, formula, 0);
    }
    store.commit_sources();

    for (row, (formula, expected)) in formulas.iter().enumerate() {
        assert_eq!(shown(&store, report, row, 0), *expected, "{formula}");
    }
}

#[test]
fn a_cell_that_is_not_loaded_yet_is_not_empty() {
    let mut store = CellStore::new();
    let data = store.add_paged_sheet(1, 8, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    let formulas = store.add_sheet(1, 2);
    assert!(store.set_sheet_name(data, "data", "Data"));
    store.set_formula(formulas, 0, 0, "=ISBLANK(Data!A8)", 0);
    store.set_formula(formulas, 1, 0, "=ISBLANK(Data!A9)", 0);
    store.commit_sources();

    assert_ne!(shown(&store, formulas, 0, 0), "TRUE");
    assert_eq!(shown(&store, formulas, 1, 0), "TRUE");
}
