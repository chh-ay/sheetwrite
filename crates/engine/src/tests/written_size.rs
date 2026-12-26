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
    // They count FALSE as 0.
    "=AVERAGEA(IF(Data!A1:A200=\"x\",Data!B1:B200))",
    "=ROUND(STDEVA(IF(Data!A1:A200=\"x\",Data!B1:B200)),9)",
    "=MINA(IF(Data!A1:A200=\"x\",Data!B1:B200))",
    "=MAXA(IF(Data!A1:A200=\"x\",-Data!B1:B200))",
    "=GEOMEAN(IF(Data!B1:B200>0,Data!B1:B200))",
    "=PERCENTILE.INC(Data!B1:B200*1,0.99)",
    "=CORREL(Data!B1:B200*1,Full!A1:A200+Data!B1:B200)",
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
    // Pairs of ranges in one size, in two sizes, and one row apart.
    "=CORREL(Data!B1:B200,Data!B1:B200)",
    "=CORREL(Data!B1:B20,Data!B1:B30)",
    "=ROUND(CORREL(Data!B1:B199,Data!B2:B200),9)",
    "=ROUND(CORREL(Data!B1:C199,Data!B2:C200),9)",
    "=ROUND(CORREL(Data!B1:C199*1,Data!B2:C200),9)",
    "=ROUND(CORREL(Data!B1:Z20,Data!C2:AA21),9)",
    "=COVARIANCE.S(Data!B1:B20,Data!B1:B30)",
    "=ROUND(PEARSON(Data!B1:B199,Data!B2:B200),9)",
    "=RSQ(Data!B1:B20,Data!B1:B21)",
    "=ROUND(SLOPE(Data!B1:B199,Data!B2:B200),9)",
    "=ROUND(SLOPE(Data!B2:B200,Data!B1:B199),9)",
    "=SLOPE(OFFSET(Data!B1,0,0,20),Data!B1:B30)",
    "=LET(r,Data!B1:B20,INTERCEPT(r,Data!B1:B30))",
    "=ROUND(FORECAST(3,Data!B1:B199,Data!B2:B200),9)",
    "=FORECAST(Data!B1,Data!B1:B20,Data!B1:B30)",
    "=SUMXMY2(Data!B1:B199,Data!B2:B200)",
    "=SUMX2PY2(Data!B1:B20,Data!B1:B30)",
    "=ROUND(T.TEST(Data!B1:B199,Data!C2:C200,2,1),9)",
    "=T.TEST(Data!B1:B20,Data!C1:C30,2,1)",
    "=ROUND(CHISQ.TEST(Data!B1:B200,Data!C1:C200),9)",
    "=CHISQ.TEST(Data!B1:B20,Data!C1:C30)",
    "=XNPV(0.1,Data!B1:B20,Data!B1:B30)",
    "=XNPV(0.1,Data!B1:B20,Data!B1:B20)",
    "=XIRR(Data!B1:B20-3,Data!B1:B20)",
    "=XIRR(Data!B1:B20,Data!B1:B30)",
    "=PROB(Data!B1:B20,Data!B1:B20/16,2,3)",
    "=PROB(Data!B1:B20,Data!B1:B30,2,3)",
    "=FORECAST.ETS(9,Data!B1:B20,Data!B1:B30)",
    "=FORECAST.ETS(9,Data!C1:C3,Data!B1:B3)",
    "=FORECAST.ETS(9,Data!C1:C20,Data!B1:B20)",
    "=FORECAST.ETS(9,Data!C1:C199,Data!B2:B200)",
    // Lists that the call for each element reads whole.
    "=SUM(SUMIF(Data!A1:A200,Data!A1:A200,Data!B1:B200))",
    "=SUM(COUNTIF(Data!A1:A200,Data!A1:A200))",
    "=SUM(COUNTIF(Data!A1:A200,Data!A1:A50)*Data!B1:B200)",
    "=SUM(IFERROR(RANK.EQ(Data!B1:B200,Data!B1:B200),0))",
    "=SUM(IFERROR(LARGE(Data!B1:B200,Data!B1:B200),0))",
    "=SUM(IFNA(MATCH(Data!A1:A200,Data!A1:A200,0),100))",
    "=SUM(IFERROR(VLOOKUP(Data!B1:B200,Data!B1:C200,2,FALSE),7))",
    "=SUM(IFERROR(VLOOKUP(Data!B1:B200,Data!B1:C200,{2,1},FALSE),7))",
    "=SUM(IFERROR(VLOOKUP(Data!A1:A200,Data!A1:C200,2,FALSE),0))",
    "=SUM(IFERROR(HLOOKUP(Data!B1:B200,Data!B1:C200,2,FALSE),7))",
    "=SUM(IFNA(XLOOKUP(Data!B1:B200,Data!B1:B200,Data!C1:C200),7))",
    "=SUM(IFERROR(INDEX(Data!B1:B200,Data!B1:B200),7))",
    "=SUM(XLOOKUP({1},Data!B1:B200,Data!B1:C200)*(Data!A1:A200=\"x\"))",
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
    // Functions that keep rows together.
    "=SUM(CHOOSECOLS(Data!A1:C200,2,3))",
    "=SUM(CHOOSECOLS(Data!B1:C200,-1)*Full!A1:A200)",
    "=ROWS(CHOOSECOLS(Data!A1:C200,2))",
    "=CHOOSECOLS(Data!A1:C200,4)",
    "=ROWS(FILTER(CHOOSECOLS(Data!A1:C200,1,3),Data!A1:A200=\"x\"))",
    "=SUM(CHOOSEROWS(Data!A1:C200,1,3))",
    "=SUM(CHOOSEROWS(SORT(Data!B1:C200,1,-1),2,1,2))",
    "=SUM(CHOOSEROWS(Data!B1:C200,150))",
    "=SUM(CHOOSEROWS(Data!B1:C200,-1))",
    "=SUM(HSTACK(Data!B1:B200,Data!C1:C200,Full!A1:A200))",
    "=SUM(HSTACK(Data!B1:B200,Data!C1:C200))",
    "=SUM(IFNA(HSTACK(Data!B1:B200,5),0))",
    "=SUM(IFNA(HSTACK(Data!B1:B50,Data!C1:C200),100))",
    "=ROWS(FILTER(HSTACK(Data!B1:B200,Data!C1:C200),Data!A1:A200=\"x\"))",
    "=ROWS(UNIQUE(HSTACK(Data!A1:A200,Data!C1:C200)))",
    "=SUM(TAKE(SORTBY(Data!B1:C200,Data!B1:B200,-1),2))",
    "=SUM(TAKE(SORTBY(Data!A1:C200,Data!A1:A200,1,Data!B1:B200,-1),3))",
    "=SUM(TAKE(SORTBY(Data!B1:B200,Data!B1:B200*-1),2))",
    "=SUM(SORTBY(Data!B1:B200,Data!C1:C200)*Data!B1:B200)",
    "=SUM(SORTBY(Data!B1:B200,Data!C1:C100))",
    "=INDEX(SORTBY(Data!A1:A200,Data!B1:B200,-1),1)",
    "=SUM(INDEX(SORT(Data!B1:C200,1,-1),1,0))",
    "=INDEX(SORT(Data!B1:C200,1,-1),150,1)",
    "=SUM(DROP(Data!B1:C200,1))",
    "=SUM(DROP(Data!B1:C200,-198))",
    "=SUM(DROP(Data!A1:C200,2,1)*1)",
    "=COUNT(DROP(Data!B1:B200,1)*1)",
    "=SUM(TAKE(Data!A1:C200,3,-1)*1)",
    "=ROWS(FILTER(DROP(Data!A1:C200,1),DROP(Data!A1:A200,1)=\"x\"))",
    "=SUM((DROP(Data!B1:B200,1)-DROP(Data!B1:B200,-1)>0)*1)",
    // Functions that skip empty cells.
    "=COUNTA(TOCOL(Data!A1:C200,1))",
    "=TEXTJOIN(\",\",TRUE,TOCOL(Data!A1:C200,1,TRUE))",
    "=ROWS(TOCOL(Data!A1:C200,3))",
    "=ROWS(TOCOL(Data!A1:C200))",
    "=ROWS(TOCOL(Data!B1:B200*1,1))",
    "=ROWS(TOCOL(IF(Data!A1:A200=\"x\",Data!B1:B200,NA()),2))",
    "=COLUMNS(TOROW(Data!A1:C200,1))",
    "=ROWS(FREQUENCY(Data!B1:B200,Data!B1:B200))",
    "=SUM(IF(FREQUENCY(Data!B1:B200,Data!B1:B200)>0,1))",
    "=SUM(FREQUENCY(Data!B1:B200*1,Data!B1:B200))",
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

/// The condition is one random number, so the result is the last row number or
/// 0, never the number of a row between them.
#[test]
fn a_random_condition_is_drawn_once() {
    let mut store = CellStore::new();
    let data = store.add_sheet(1, DATA_ROWS);
    let report = store.add_sheet(1, 1);
    assert!(store.set_sheet_name(data, "data", "Data"));
    store.set_number(data, 0, 0, 1.0, 0);
    let formula = "=MAX(IF(RAND()>0.5,ROW(Data!A1:A200),0))";

    let mut seen = Vec::new();
    for _ in 0..100 {
        store.set_formula(report, 0, 0, formula, 0);
        store.commit_sources();
        seen.push(shown(&store, report, 0, 0));
    }
    seen.sort();
    seen.dedup();

    assert_eq!(seen, ["0", "200"]);
}

/// Formulas over whole columns and rows, with their results.
const WHOLE_COLUMNS: &[(&str, &str)] = &[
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
    ("=SUM(CHOOSECOLS(Data!A:C,2))", "6"),
    (
        "=ROWS(FILTER(CHOOSECOLS(Data!A:C,1,2),Data!A:A=\"x\"))",
        "2",
    ),
    ("=SUM(CHOOSEROWS(Data!A:C,1,2))", "3"),
    ("=SUM(HSTACK(Data!A:A,Data!B:B))", "6"),
    ("=SUM(TAKE(SORTBY(Data!A:C,Data!B:B,-1),2))", "5"),
    ("=SUM(SORTBY(Data!B:B,Data!A:A))", "6"),
    ("=SUM(INDEX(SORT(Data!A:C,2,-1),1,0))", "3"),
    ("=SUM(DROP(Data!A:C,1))", "5"),
    (
        "=ROWS(FILTER(DROP(Data!A:C,1),DROP(Data!A:A,1)=\"x\"))",
        "1",
    ),
    ("=ROWS(TOCOL(Data!A:C,1))", "6"),
    ("=ROWS(UNIQUE(TOCOL(Data!A:C,1)))", "5"),
    ("=SUM(WRAPROWS(TOCOL(Data!B:B,1),2,0))", "6"),
    ("=SUM(IF(FREQUENCY(Data!B:B,Data!B:B)>0,1))", "3"),
    ("=CHOOSECOLS(Data!A:A,1,2)", "#VALUE!"),
    ("=SORTBY(Data!A1:A3,Data!A:A,1)", "#VALUE!"),
    // The parts of these are too large for an array of their own.
    ("=TAKE(FILTER(Data!A:C,Data!A:A=\"x\"),1,1)", "x"),
    ("=TAKE(Data!B:C,1,1)", "1"),
    ("=CHOOSEROWS(CHOOSECOLS(Data!A:C,2),2)", "2"),
    ("=TEXTJOIN(\"-\",FALSE,Data!B1:B5)", "1-2-3--"),
    (
        "=CHITEST(Data!B1:B5,Data!B1:B5)=CHISQ.TEST(Data!B1:B5,Data!B1:B5)",
        "TRUE",
    ),
    (
        "=ISNUMBER(TTEST(Data!B1:B5,IF(TRUE,Data!B1:B5)*2,2,1))",
        "TRUE",
    ),
    ("=SUM((Data!1:3=2)*1)", "1"),
    ("=SUMPRODUCT(--(Data!1:3<>\"\"))", "6"),
    ("=SUMPRODUCT((Data!1:3=\"x\")*1)", "2"),
    ("=SUM(IF(Data!1:3>1,1,0))", "5"),
    ("=COUNT(Data!1:3*1)", "49149"),
    // These need every row.
    ("=COUNT(Data!B:B*1)", "1048576"),
    ("=SUM(--(Data!A:A=\"\"))", "1048573"),
];

#[test]
fn whole_columns_need_no_million_values() {
    let formulas = WHOLE_COLUMNS;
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

    let wrong: Vec<String> = formulas
        .iter()
        .enumerate()
        .map(|(row, (formula, expected))| (formula, expected, shown(&store, report, row, 0)))
        .filter(|(_, expected, result)| result != *expected)
        .map(|(formula, expected, result)| {
            format!("{formula}: expected \"{expected}\", got \"{result}\"")
        })
        .collect();
    assert!(wrong.is_empty(), "\n: {}", wrong.join("\n: "));
}

/// Arrays that are calculated together, as when a workbook opens, show what
/// each shows alone. The last fills its whole column.
#[test]
fn arrays_over_whole_columns_leave_room_for_each_other() {
    let formulas = [
        "=UNIQUE(Data!A:A)",
        "=FILTER(Data!A:A,Data!A:A>1)",
        "=TOCOL(Data!A:A,1)",
        "=SORT(UNIQUE(TOCOL(Data!A:A,1)))",
    ];
    let mut store = CellStore::new();
    let data = store.add_sheet(1, 40);
    let report = store.add_sheet(3 * formulas.len() + 1, 40);
    assert!(store.set_sheet_name(data, "data", "Data"));
    for (row, number) in [3.0, 1.0, 3.0].into_iter().enumerate() {
        store.set_number(data, row, 0, number, 0);
    }
    let whole_column = "=Data!A:A*1";
    let entered = formulas.repeat(3).into_iter().chain([whole_column]);
    for (column, formula) in entered.enumerate() {
        store.set_formula(report, 0, column, formula, 0);
    }
    store.commit_sources();

    let first_cells: Vec<String> = (0..13)
        .map(|column| shown(&store, report, 0, column))
        .collect();
    assert_eq!(first_cells[..12], ["3", "3", "3", "1"].repeat(3));
    assert_eq!(first_cells[12], "3");
}
