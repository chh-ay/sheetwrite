//! An array has the rows and columns that its formula writes, also past the
//! last row of the sheet.
//!
//! A sheet that has all those rows shows what is right: the same formulas must
//! show the same on a sheet that ends at its data, where most of them are
//! calculated without the empty end.

use super::*;
use crate::convert::u32_from_usize;

const DATA_ROWS: usize = 6;
const ALL_ROWS: usize = 200;

/// `Data` has names in A, numbers in B and C, and a gap in row 4.
const FORMULAS: &[&str] = &[
    // The size itself.
    "=ROWS(Data!A1:A200&\"\")",
    "=COUNT(Data!B1:B200*1)",
    "=COUNTA(Data!B1:B200&\"\")",
    "=AVERAGE(Data!B1:B200*1)",
    "=SUM(--(Data!A1:A200=\"\"))",
    "=SUM(--ISBLANK(Data!A1:A200))",
    "=SUM(IF(Data!A1:A200=\"\",1,100))",
    "=SUM(LEN(Data!A1:A200)+1)",
    "=MIN(LEN(Data!A1:A200))",
    "=PRODUCT(IF(Data!B1:B200>2,Data!B1:B200))",
    "=MEDIAN(IF(Data!A1:A200=\"x\",Data!B1:B200))",
    "=LARGE((Data!A1:A200=\"x\")*Data!B1:B200,2)",
    "=SMALL((Data!A1:A200=\"x\")*Data!B1:B200,1)",
    "=SMALL(IF(Data!A1:A200=\"x\",Data!B1:B200),2)",
    "=STDEV.S(IF(Data!B1:B200<>\"\",Data!B1:B200))",
    "=AND(Data!B1:B200<9)",
    "=OR(Data!B1:B200=\"\")",
    "=SUM(Data!B1:D200*2)",
    "=SUM((Data!A1:A200=\"x\")*Data!B1:C200)",
    "=SUM((Data!A1:A200=\"x\")*Data!B1:Z200)",
    "=COUNT(Data!B1:Z200*1)",
    "=SUM(Data!B1:B200*{1,2})",
    "=SUM(IFERROR(Data!B1:B200/Data!B1:B200,7))",
    "=SUM(IFERROR(1/(Data!A1:A200=\"x\"),0))",
    "=SUM(IF(Data!A1:A200<>\"\",Data!B1:B200/SUM(Data!B1:B200)))",
    // Ranges of different lengths, and one that starts further down.
    "=SUM(IFNA(Data!B1:B5*Data!B1:B200,100))",
    "=SUM(IFNA(Data!B1:B50*Data!B1:B200,100))",
    "=SUM(Data!B2:B200*Data!B1:B199)",
    "=SUM((Data!B1:B200=Full!A1:A200)*1)",
    "=SUM((Data!B1:B200=0)*Full!A1:A200)",
    // SUMPRODUCT.
    "=SUMPRODUCT((Data!A1:A200=\"x\")*Data!B1:B200)",
    "=SUMPRODUCT(--(Data!A1:A200=\"x\"),Data!B1:B200)",
    "=SUMPRODUCT(--(Data!A1:A200=\"\"),Full!A1:A200)",
    "=SUMPRODUCT(Data!B1:B200,Full!A1:A200)",
    "=SUMPRODUCT(Data!B1:B20,Data!C1:C30)",
    "=SUMPRODUCT(Data!B1:B200+1,Data!C1:C200+1)",
    "=SUMPRODUCT(SORT(Data!B1:B200),Full!A1:A200)",
    // Row numbers.
    "=SUM(ROW(Data!A1:A200))",
    "=MAX((Data!A1:A200<>\"\")*ROW(Data!A1:A200))",
    "=MAX((Data!A1:A200=\"\")*ROW(Data!A1:A200))",
    "=MAX((Data!A1:A200<>\"\")*(Data!B1:B200>1)*ROW(Data!A1:A200))",
    "=MAX(IF(Data!A1:A200<>\"\",ROW(Data!A1:A200)))",
    "=MIN(IF(Data!A1:A200=\"\",ROW(Data!A1:A200)))",
    "=SUM((ROW(Data!A1:A200)=150)*1)",
    "=SUMPRODUCT((MOD(ROW(Data!A1:A200),2)=0)*(Data!B1:B200=0))",
    "=SUM((Data!A1:A200<>\"\")*(ROW(Data!A1:A200)-1))",
    "=SUM(COLUMN(Data!A1:Z1))",
    // Searches.
    "=MATCH(1,(Data!A1:A200=\"x\")*(Data!B1:B200>1),0)",
    "=MATCH(0,(Data!A1:A200<>\"\")*1,0)",
    "=MATCH(TRUE,ISBLANK(Data!B5:B200),0)",
    "=MATCH(1,(Data!A1:A200=\"no\")*1,0)",
    "=MATCH(1,(Data!A1:A200=\"x\")*1)",
    "=XMATCH(FALSE,Data!A1:A200=\"\",0,-1)",
    "=INDEX(Data!B1:B200,MATCH(1,(Data!A1:A200=\"x\")*(Data!B1:B200>1),0))",
    "=XLOOKUP(1,(Data!A1:A200=\"x\")*(Data!B1:B200>1),Data!C1:C200)",
    "=XLOOKUP(1,(Data!A1:A200=\"x\")*1,Data!C1:C100)",
    "=LOOKUP(2,1/(Data!A1:A200<>\"\"),Data!B1:B200)",
    "=LOOKUP(2,1/(Data!A1:A200=\"x\"),Data!B1:B200)",
    // Lists.
    "=SUM(FILTER(Data!B1:B200,Data!A1:A200=\"x\"))",
    "=ROWS(FILTER(Data!A1:C200,Data!A1:A200=\"x\"))",
    "=COLUMNS(FILTER(Data!A1:Z200,Data!A1:A200=\"x\"))",
    "=ROWS(FILTER(Data!A1:A200,Data!A1:A200=\"\"))",
    "=FILTER(Data!A1:A200,Data!A1:A200=\"no\",\"none\")",
    "=COUNTA(UNIQUE(Data!A1:A200))",
    "=ROWS(UNIQUE(Data!A1:A200,FALSE,TRUE))",
    "=ROWS(UNIQUE(Data!A1:B200))",
    "=ROWS(SORT(Data!B1:B200))",
    "=ROWS(UNIQUE(Data!A1:A200,FALSE,FALSE))",
    "=SUM(TAKE(SORT(Data!B1:B200,1,-1),2))",
    "=SUM(TAKE(SORT(Data!A1:C200,2,-1),2,-2))",
    "=SUM(TAKE(SORT(Data!B1:B200),7))",
    "=ROWS(TAKE(SORT(Data!B1:B200),50))",
    "=SUM(TAKE(Data!B1:B200,3))",
    "=INDEX(SORT(Data!B1:B200,1,-1),2)",
    "=SUM(SORT(Data!B1:B200)*Full!A1:A200)",
    "=SUM(SORT(Data!B1:B200,1,-1)*Data!B1:B200)",
    "=SUM((SORT(Data!B1:B200)=0)*1)",
    "=SUM(TAKE(Data!B1:B200,-190))",
    "=ROWS(VSTACK(Data!A1:A200,Data!B1:B200))",
    "=TEXTJOIN(\",\",FALSE,IF(Data!A1:A20=\"x\",Data!B1:B20,\"\"))",
    "=TEXTJOIN(\",\",TRUE,IF(Data!A1:A200=\"x\",Data!B1:B200,\"\"))",
    "=LEN(TEXTJOIN(\",\",TRUE,Data!A1:A200&\"-\"))",
    "=TEXTJOIN(Data!B1:B9&\"\",TRUE,\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\",\"h\",\"i\",\"j\",\"k\")",
    "=CONCAT(IF(Data!A1:A200=\"x\",Data!B1:B200,\"\"))",
    "=LEN(CONCAT(IF(Data!A1:A200=\"x\",Data!B1:B200)))",
    "=SUM(TRANSPOSE(Data!B1:B200)+1)",
    // Names and values passed on.
    "=SUM((Names=\"x\")*Amounts)",
    "=COUNT(Amounts*1)",
    "=LET(r,Data!B1:B200,COUNT(r*1))",
    "=LAMBDA(r,COUNT(r*1))(Data!B1:B200)",
    "=COUNT(OFFSET(Data!B1,0,0,200)*1)",
    "=COUNT(INDIRECT(\"Data!B1:B200\")*1)",
];

fn results(data_rows: usize) -> Vec<String> {
    let mut store = CellStore::new();
    let data = store.add_sheet(3, data_rows);
    let formulas = store.add_sheet(1, FORMULAS.len());
    let full = store.add_sheet(1, ALL_ROWS);
    assert!(store.set_sheet_name(data, "data", "Data"));
    assert!(store.set_sheet_name(full, "full", "Full"));
    assert!(store.set_named_formula("Names", -1, "=Data!$A$1:$A$200"));
    assert!(store.set_named_formula("Amounts", -1, "=Data!$B$1:$B$200"));

    let names = ["x", "y", "x", "", "y", "x"];
    for (row, name) in names.into_iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        store.set_string(data, row, 0, name, 0);
        store.set_number(data, row, 1, f64::from(u32_from_usize(row) + 1), 0);
        store.set_number(data, row, 2, 10.0, 0);
    }
    for row in 0..ALL_ROWS {
        store.set_number(full, row, 0, 1.0, 0);
    }
    for (row, formula) in FORMULAS.iter().enumerate() {
        store.set_formula(formulas, row, 0, formula, 0);
    }
    store.commit_sources();

    let shown_at = |(row, formula): (usize, &&str)| {
        format!("{formula} shows {}", shown(&store, formulas, row, 0))
    };
    FORMULAS.iter().enumerate().map(shown_at).collect()
}

#[test]
fn an_array_goes_on_past_the_last_row() {
    let differences: Vec<_> = results(DATA_ROWS)
        .into_iter()
        .zip(results(ALL_ROWS))
        .filter(|(small, large)| small != large)
        .collect();

    assert!(differences.is_empty(), "{differences:#?}");
}

#[test]
fn whole_columns_need_no_million_values() {
    let formulas = [
        ("=SUMPRODUCT((Data!A:A=\"x\")*Data!B:B)", "4"),
        ("=SUMPRODUCT(--(Data!A:A=\"x\"),Data!B:B)", "4"),
        ("=MAX((Data!A:A<>\"\")*ROW(Data!A:A))", "3"),
        (
            "=INDEX(Data!B:B,MATCH(1,(Data!A:A=\"x\")*(Data!B:B>1),0))",
            "3",
        ),
        ("=LOOKUP(2,1/(Data!A:A<>\"\"),Data!B:B)", "3"),
        (
            "=INDEX(Data!B:B,MAX(IF(Data!A:A<>\"\",ROW(Data!A:A))))",
            "3",
        ),
        ("=ROWS(FILTER(Data!A:C,Data!A:A=\"x\"))", "2"),
        ("=ROWS(UNIQUE(Data!A:A))", "3"),
        ("=INDEX(TAKE(SORT(Data!A:C,2,-1),2),1,2)", "3"),
        (
            "=TEXTJOIN(\",\",TRUE,IF(Data!A:A=\"x\",Data!B:B,\"\"))",
            "1,3",
        ),
        // These need every row.
        ("=COUNT(Data!B:B*1)", "1048576"),
        ("=SUM(--(Data!A:A=\"\"))", "1048573"),
    ];
    let mut store = CellStore::new();
    let data = store.add_sheet(3, 3);
    let report = store.add_sheet(1, formulas.len());
    assert!(store.set_sheet_name(data, "data", "Data"));
    for (row, name) in ["x", "y", "x"].into_iter().enumerate() {
        store.set_string(data, row, 0, name, 0);
        store.set_number(data, row, 1, [1.0, 2.0, 3.0][row], 0);
    }
    for (row, (formula, _)) in formulas.iter().enumerate() {
        store.set_formula(report, row, 0, formula, 0);
    }
    store.commit_sources();

    for (row, (formula, expected)) in formulas.iter().enumerate() {
        assert_eq!(shown(&store, report, row, 0), *expected, "{formula}");
    }
}
