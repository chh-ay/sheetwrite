//! Function results through formulas in cells, for the rules that cross
//! function families: argument errors in many families at once, branches
//! that are never evaluated, criteria with lookups, and number text and
//! wildcards that every function reads alike. A table of one family lives
//! in `eval/excel_results_tests.rs`.

use super::*;
use crate::convert::{f64_from_usize, u32_from_usize};

/// Argument errors keep their code across families, and the empty
/// aggregates, lazy branches and arity rules give Excel's results. AND, OR
/// and XOR skip the text in `C1`, the empty `C2:C3` and text written as an
/// argument, and with no logical value left they are `#VALUE!`.
/// COUNT skips the errors in `D1:D4` and COUNTA counts them, as the COUNT
/// and COUNTA pages say; the counting functions that read cells do too.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn argument_errors_and_lazy_branches_in_every_family() {
    assert_results_on(
        &[
            &["1", "10", "x", "4"],
            &["2", "20", "", "=NA()"],
            &["3", "30", "", "8"],
            &["", "", "", "=1/0"],
        ],
        &[
            ("=COUNT(D1:D4)", "2"),
            ("=COUNTA(D1:D4)", "4"),
            ("=COUNT(D2)", "0"),
            ("=COUNTA(D2)", "1"),
            ("=COUNT(D1:D4,NA(),5)", "3"),
            ("=COUNTA(D1:D4,1/0)", "5"),
            ("=COUNTBLANK(D1:D5)", "1"),
            ("=SUBTOTAL(2,D1:D4)", "2"),
            ("=SUBTOTAL(3,D1:D4)", "4"),
            ("=SUBTOTAL(102,D1:D4)", "2"),
            ("=SUBTOTAL(103,D1:D4)", "4"),
            ("=ROUND(\"x\",2)", "#VALUE!"),
            ("=ROUND(1,\"x\")", "#VALUE!"),
            ("=ROUND(1,400)", "#NUM!"),
            ("=MOD(\"x\",2)", "#VALUE!"),
            ("=MOD(1,\"x\")", "#VALUE!"),
            ("=POWER(\"x\",2)", "#VALUE!"),
            ("=POW(2,3)", "#NAME?"),
            ("=POWER(2,\"x\")", "#VALUE!"),
            ("=FLOOR(\"x\",1)", "#VALUE!"),
            ("=FLOOR(1,\"x\")", "#VALUE!"),
            ("=CEILING(\"x\",1)", "#VALUE!"),
            ("=CEILING(1,\"x\")", "#VALUE!"),
            ("=TRUNC(\"x\",1)", "#VALUE!"),
            ("=TRUNC(1,\"x\")", "#VALUE!"),
            ("=TRUNC(1,400)", "#NUM!"),
            ("=AND(TRUE,\"not-bool\")", "TRUE"),
            ("=OR(FALSE,\"not-bool\")", "FALSE"),
            ("=NOT(\"not-bool\")", "#VALUE!"),
            ("=LEN(1/0)", "#DIV/0!"),
            ("=LEFT(\"abc\",-1)", "#VALUE!"),
            ("=RIGHT(\"abc\",-1)", "#VALUE!"),
            ("=MID(\"abc\",0,1)", "#VALUE!"),
            ("=MID(\"abc\",1,-1)", "#VALUE!"),
            ("=CONCAT(\"ok\",1/0)", "#DIV/0!"),
            ("=UPPER(1/0)", "#DIV/0!"),
            ("=LOWER(1/0)", "#DIV/0!"),
            ("=TRIM(1/0)", "#DIV/0!"),
            ("=TEXT(1,1/0)", "#DIV/0!"),
            ("=DATE(\"x\",1,1)", "#VALUE!"),
            ("=DATE(2024,\"x\",1)", "#VALUE!"),
            ("=DATE(2024,1,\"x\")", "#VALUE!"),
            ("=DATEVALUE(\"not-a-date\")", "#VALUE!"),
            ("=DAY(1/0)", "#DIV/0!"),
            ("=EXACT(1/0,\"x\")", "#DIV/0!"),
            ("=EXACT(\"x\",1/0)", "#DIV/0!"),
            ("=LEFT(1/0,1)", "#DIV/0!"),
            ("=RIGHT(1/0,1)", "#DIV/0!"),
            ("=MID(1/0,1,1)", "#DIV/0!"),
            ("=MID(\"x\",1,1/0)", "#DIV/0!"),
            ("=AVERAGE(\"x\")", "#VALUE!"),
            ("=AVG(1)", "#NAME?"),
            ("=MIN(\"x\")", "#VALUE!"),
            ("=MAX(\"x\")", "#VALUE!"),
            ("=MIN()", "#VALUE!"),
            ("=MAX()", "#VALUE!"),
            ("=AND()", "#VALUE!"),
            ("=OR()", "#VALUE!"),
            ("=AND(C1:C3,TRUE)", "TRUE"),
            ("=OR(C1,FALSE)", "FALSE"),
            ("=XOR(C1:C3,TRUE)", "TRUE"),
            ("=OR(C2)", "#VALUE!"),
            ("=AND(FALSE,\"not-bool\")", "FALSE"),
            ("=SIGN(0)", "0"),
            ("=POWER(2)", "#VALUE!"),
            ("=PRODUCT()", "#VALUE!"),
            ("=SUMPRODUCT()", "#VALUE!"),
            ("=IFERROR(1/0)", "#VALUE!"),
            ("=IFNA(2,1/0)", "2"),
            ("=IFS(FALSE,1/0,TRUE,8)", "8"),
            ("=SWITCH(2,1,1/0,2,9,1/0)", "9"),
            ("=ISERR(NA())", "FALSE"),
            ("=XOR(TRUE,FALSE,TRUE)", "FALSE"),
            ("=TODAY(1)", "#VALUE!"),
            ("=PI(1/0)", "#VALUE!"),
            ("=COUNTIF(A1:A2)", "#VALUE!"),
            ("=COUNTIF(1,\">0\")", "#VALUE!"),
            // A value where a reference must be, which Excel refuses at entry.
            ("=COUNTBLANK(0)", "#VALUE!"),
            ("=COUNTIF(D1:D4,1/0)", "1"),
            ("=COUNTIFS()", "#VALUE!"),
            // One key per item fits the limits; 16,000 keys do not.
            (
                "=ROWS(SORT(SEQUENCE(60000),SEQUENCE(1,16000,1,0)))",
                "#NUM!",
            ),
            ("=COUNTIFS(A1:A2,\">0\",B1:B3,\">0\")", "#VALUE!"),
            ("=SUMIF(A1:A2)", "#VALUE!"),
            ("=SUMIF(1,\">0\")", "#VALUE!"),
            ("=SUMIFS(A1:A2)", "#VALUE!"),
            ("=SUMIFS(A1:A2,B1:B3,\">0\")", "#VALUE!"),
            ("=AVERAGEIF(A1:A2,\">9\")", "#DIV/0!"),
            ("=INDEX(A1:B2)", "#VALUE!"),
            ("=INDEX(A1:B2,-1,1)", "#VALUE!"),
            ("=INDEX(A1:B2,1)", "#REF!"),
            ("=INDEX(A1:B2,9,1)", "#REF!"),
            ("=MATCH(1,A1:A2,9)", "1"),
            ("=MATCH(1,1)", "#N/A"),
            ("=VLOOKUP(1,A1:B2)", "#VALUE!"),
            ("=VLOOKUP(1/0,A1:B2,2)", "#DIV/0!"),
            ("=VLOOKUP(1,1,2)", "#N/A"),
            ("=VLOOKUP(1,A1:B2,2,\"bad\")", "#VALUE!"),
            ("=XLOOKUP(1,A1:A2)", "#VALUE!"),
            ("=XLOOKUP(1,1,B1:C2)", "#VALUE!"),
            ("=XLOOKUP(1,A1:A2,B1:B2,,9)", "#VALUE!"),
            ("=XLOOKUP(1,A1:A2,B1:B2,,,0)", "#VALUE!"),
        ],
    );
}

/// Number text and wildcards each have one rule, so every function that reads
/// them answers alike: arithmetic and SUM read text the way VALUE does, and
/// criteria, wildcard lookups and SEARCH match patterns the same way, except
/// for Excel's two readings of `~`.
#[test]
fn number_text_and_wildcards_read_the_same_in_every_function() {
    assert_results_on(
        &[
            &["Alpha", "1", "4", "İ", "café", "inf"],
            &["a*", "2", "3"],
            &["ax", "3", "2"],
            &["a~b", "4", "1"],
        ],
        &[
            // Empty or blank text is not a number, in arithmetic and in SUM.
            ("=\"\"+1", "#VALUE!"),
            ("=\" \"*2", "#VALUE!"),
            ("=SUM(\"\",1)", "#VALUE!"),
            // A group separator, a percent and a date read alike everywhere.
            ("=VALUE(\"1,000\")", "1000"),
            ("=\"1,000\"+0", "1000"),
            ("=SUM(\"1,000\",1)", "1001"),
            ("=VALUE(\"50%\")*2", "1"),
            ("=\"50%\"*2", "1"),
            ("=VALUE(\"2024-01-31\")", "45322"),
            ("=\"2024-01-31\"+0", "45322"),
            // A date must be the whole text; a time may follow it after a
            // space, or stand alone.
            ("=\"2024-01-31 notes\"+0", "#VALUE!"),
            ("=VALUE(\"2024-01-31 notes\")", "#VALUE!"),
            ("=DAY(\"2024-01-31 notes\")", "#VALUE!"),
            ("=\"2024-01-31 12:00\"+0", "45322.5"),
            ("=VALUE(\"2024-01-31T06:00\")", "#VALUE!"),
            ("=\"12:00\"*2", "1"),
            // A space inside a number is text, as in Excel's VALUE.
            ("=VALUE(\"1 234\")", "#VALUE!"),
            ("=\"1 234\"+0", "#VALUE!"),
            // `inf` is text to Excel, not an infinite number.
            ("=\"inf\"+0", "#VALUE!"),
            ("=DAY(\"inf\")", "#VALUE!"),
            ("=COUNTIF(F1,\"inf\")", "1"),
            // `?` is one UTF-16 unit, and case folds per character.
            ("=SEARCH(\"?\",D1)", "1"),
            ("=COUNTIF(D1,\"?\")", "1"),
            ("=XMATCH(\"?\",D1:D1,2)", "1"),
            ("=SEARCH(\"CAFÉ\",E1)", "1"),
            ("=COUNTIF(E1,\"CAF?\")", "1"),
            ("=XMATCH(\"CAFÉ\",E1:E1,2)", "1"),
            // A wildcard match after multi-byte text is counted in characters.
            ("=SEARCH(\"z?\",\"ééz!\")", "3"),
            ("=XMATCH(\"??\",{\"😀\"},2)", "1"),
            ("=XMATCH(\"?\",{\"😀\"},2)", "#N/A"),
            // Criteria's `~` escapes a wildcard and stands for itself before
            // anything else; a lookup's `~` makes any character literal.
            ("=COUNTIF(A1:A4,\"a?\")", "2"),
            ("=COUNTIF(A1:A4,\"a~*\")", "1"),
            ("=COUNTIF(A1:A4,\"a~b\")", "1"),
            ("=XMATCH(\"a~~b\",A1:A4,2)", "4"),
            ("=MATCH(\"a~~b\",A1:A4,0)", "4"),
            // An empty cell matches no pattern, not even `*`.
            ("=COUNTIF(F2:F4,\"*\")", "0"),
            ("=COUNTIF(F2:F4,\"<>*\")", "3"),
            ("=XMATCH(\"*a*a*\",{\"banana\"},2)", "1"),
            ("=XMATCH(\"*x*\",{\"banana\"},2)", "#N/A"),
            ("=XMATCH(\"\",{\"\"},2)", "1"),
            ("=XMATCH(\"\",{\"a\"},2)", "#N/A"),
            ("=XMATCH(\"**\",{\"\"},2)", "1"),
            ("=XMATCH(\"a?\",{\"a\"},2)", "#N/A"),
            ("=XMATCH(\"a~b\",A1:A4,2)", "#N/A"),
            ("=MATCH(\"a~b\",A1:A4,0)", "#N/A"),
            ("=SUMIF(B1:B4,\">2\")", "7"),
            ("=XLOOKUP(\"a*\",A1:A4,B1:B4,,2)", "1"),
            ("=XLOOKUP(2.5,B1:B4,B1:B4,,-1,2)", "2"),
            ("=XLOOKUP(2.5,B1:B4,B1:B4,,1,2)", "3"),
            ("=MATCH(2.5,C1:C4,-1)", "2"),
        ],
    );
}

/// A typed error constant, such as `#N/A` typed into a cell, is an error
/// value to every reader, as in Excel: the information functions, folds over
/// literal columns, criteria and SUMPRODUCT read it as a formula's error
/// result, and the cell shows its code. It is no formula.
#[test]
fn typed_error_constants_are_errors_to_every_reader() {
    let na = u32_from_usize(FormulaError::Na.slot());
    let div_zero = u32_from_usize(FormulaError::DivZero.slot());
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 13);
    // A1:A4 hold 4, a typed #N/A, 8 and a typed #DIV/0!.
    store.set_number(sheet, 0, 0, 4.0, 0);
    assert!(store.set_error(sheet, 1, 0, na, 0));
    store.set_number(sheet, 2, 0, 8.0, 0);
    assert!(store.set_error(sheet, 3, 0, div_zero, 0));
    // A slot that names no error writes nothing.
    assert!(!store.set_error(sheet, 4, 0, u32::MAX, 0));
    assert_eq!(shown(&store, sheet, 1, 0), "#N/A");
    assert_eq!(shown(&store, sheet, 4, 0), "");
    assert_eq!(formula_text(&store, sheet, 1, 0), "");
    // The cell read keeps the typed error's kind, so the host can tell it
    // from text; a formula's error still reads as text.
    assert_eq!(store.get_cell(sheet, 1, 0).kind(), KIND_ERROR);
    // A packed block names an error by its slot, as the entry's number.
    let kinds = [KIND_ERROR; 2];
    assert_eq!(
        store.set_column_block_packed(
            sheet,
            5,
            0,
            2,
            1,
            &kinds,
            &[f64::from(na), f64::from(u32::MAX)],
            &[],
            &[0],
            &[0, 0],
            &[],
            Vec::new()
        ),
        store::BLOCK_OK,
    );
    assert_eq!(shown(&store, sheet, 5, 0), "#N/A");
    assert_eq!(shown(&store, sheet, 6, 0), "");
    // A window shows the error's code as its text.
    let window = decode_window(store.get_window(sheet, 1, 2, &[0]));
    let local = usize::try_from(window.string_index[0]).expect("the error's local string");
    assert_eq!(window.strings[local], "#N/A");
    // A saved workbook keeps the error: its persisted record has the error
    // kind, with the slot as its number. Literal records are seven numbers.
    let persisted = store.persisted_cell_data(sheet);
    let record = persisted
        .chunks(7)
        .find(|record| record[..2] == [1.0, 0.0])
        .expect("A2 is persisted");
    assert_eq!(record[2..4], [f64::from(KIND_ERROR), f64::from(na)]);

    assert_formulas(
        &mut store,
        sheet,
        2,
        &[
            ("=ISERROR(A2)", "TRUE"),
            ("=ISNA(A2)", "TRUE"),
            ("=ERROR.TYPE(A4)", "2"),
            ("=ISFORMULA(A2)", "FALSE"),
            ("=IFERROR(A2,\"x\")", "x"),
            ("=A2", "#N/A"),
            ("=SUM(A1:A3)", "#N/A"),
            ("=COUNTIF(A1:A4,\"#N/A\")", "1"),
            ("=SUMIF(A1:A4,\">0\")", "12"),
            ("=SUMPRODUCT(A1:A3,A1:A3)", "#N/A"),
            // Excel reads #GETTING_DATA, the value of data still loading, as
            // an error constant (verified in Excel 16.0.20625).
            ("=ERROR.TYPE(#getting_data)", "8"),
            ("=ISERROR(#GETTING_DATA)", "TRUE"),
            ("=#GETTING_DATA", "#GETTING_DATA"),
        ],
    );
}

/// A function that pairs the values of two lists gives an error when one is
/// longer: a loop over `zip` alone would leave out the rest without a word.
/// `x` and `y` are the lists, as ranges and as arrays, each once the longer
/// one. A new function that pairs lists gets a line here.
#[test]
fn paired_lists_of_different_length_are_an_error() {
    const LISTS: [(&str, &str); 2] = [("A1:A4", "B1:B3"), ("{1;2;3;5}", "{2;4;7}")];
    const PAIRED: &[(&str, &str)] = &[
        ("=SUMPRODUCT(x,y)", "#VALUE!"),
        ("=SUMX2MY2(x,y)", "#N/A"),
        ("=SUMX2PY2(x,y)", "#N/A"),
        ("=SUMXMY2(x,y)", "#N/A"),
        ("=CORREL(x,y)", "#N/A"),
        ("=PEARSON(x,y)", "#N/A"),
        ("=RSQ(x,y)", "#N/A"),
        ("=SLOPE(x,y)", "#N/A"),
        ("=INTERCEPT(x,y)", "#N/A"),
        ("=STEYX(x,y)", "#N/A"),
        ("=COVAR(x,y)", "#N/A"),
        ("=COVARIANCE.P(x,y)", "#N/A"),
        ("=COVARIANCE.S(x,y)", "#N/A"),
        ("=FORECAST(2,x,y)", "#N/A"),
        ("=FORECAST.LINEAR(2,x,y)", "#N/A"),
        ("=TREND(x,y)", "#REF!"),
        ("=GROWTH(x,y)", "#REF!"),
        ("=LINEST(x,y)", "#REF!"),
        ("=LOGEST(x,y)", "#REF!"),
        ("=FORECAST.ETS(9,x,y)", "#N/A"),
        ("=FORECAST.ETS.STAT(x,y,1)", "#N/A"),
        ("=FORECAST.ETS.CONFINT(9,x,y)", "#N/A"),
        ("=FORECAST.ETS.SEASONALITY(x,y)", "#N/A"),
        ("=T.TEST(x,y,2,1)", "#N/A"),
        ("=TTEST(x,y,2,1)", "#N/A"),
        ("=CHISQ.TEST(x,y)", "#N/A"),
        ("=CHITEST(x,y)", "#N/A"),
        ("=PROB(x,y,1)", "#N/A"),
        ("=XNPV(0.1,x,y)", "#NUM!"),
        ("=XIRR(x,y)", "#NUM!"),
        ("=SUMIFS(x,y,\">0\")", "#VALUE!"),
        ("=COUNTIFS(x,\">0\",y,\">0\")", "#VALUE!"),
        ("=AVERAGEIFS(x,y,\">0\")", "#VALUE!"),
        ("=MAXIFS(x,y,\">0\")", "#VALUE!"),
        ("=MINIFS(x,y,\">0\")", "#VALUE!"),
        ("=XLOOKUP(5,x,y)", "#VALUE!"),
        ("=FILTER(x,y>0)", "#VALUE!"),
        ("=SORTBY(x,y)", "#VALUE!"),
        ("=GROUPBY(x,y,SUM)", "#VALUE!"),
        ("=PIVOTBY(x,y,y,SUM)", "#VALUE!"),
        ("=SUM(x*y)", "#N/A"),
    ];

    let mut cases = Vec::with_capacity(PAIRED.len() * LISTS.len() * 2);
    for (long, short) in LISTS {
        for (first, second) in [(long, short), (short, long)] {
            for &(formula, error) in PAIRED {
                cases.push((formula.replace('x', first).replace('y', second), error));
            }
        }
    }

    assert_results_on(&[&["1", "2"], &["2", "4"], &["3", "7"], &["5", ""]], &cases);
}

/// Excel has no negative zero, and an empty float `sum()` is `-0.0`: the one
/// place that makes a number a result turns it into 0.
#[test]
fn a_result_is_never_negative_zero() {
    let Value::Number(zero) = Value::number(-0.0) else {
        panic!("a number");
    };
    assert_eq!(zero.to_bits(), 0.0_f64.to_bits());
}

/// LOOKUP reads on past a result range that is shorter than its list, so an
/// edit of a cell there must reach the formula.
#[test]
fn lookup_follows_the_cells_past_a_short_result_range() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    for row in 0..4 {
        store.set_number(sheet, row, 0, f64_from_usize(row), 0);
        store.set_number(sheet, row, 1, 10.0 + f64_from_usize(row), 0);
    }
    store.set_formula(sheet, 0, 3, "=LOOKUP(3,A1:A4,B1:B2)", 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 13.0);

    store.set_number(sheet, 3, 1, 99.0, 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 99.0);

    // Past the last row of the sheet the cells are empty.
    store.set_formula(sheet, 0, 3, "=LOOKUP(3,A1:A4,B3:B4)", 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 0.0);
}
