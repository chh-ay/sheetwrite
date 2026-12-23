//! Lookup results that must not drift: duplicates, text order, mixed types,
//! errors and search directions. Each formula runs once alone and once with
//! several copies, so both the single-reader path and the shared search of a
//! range with many readers give the listed result.

use crate::convert::f64_from_usize;
use crate::store::CellStore;
use crate::tests::support::shown;

/// Copies of a formula that give its ranges enough readers for an index.
const SHARED_COPIES: usize = 8;

/// L, the first column without a list.
const RESULT_COLUMN: usize = 11;

/// Columns: A mixed list, B ascending numbers with duplicates, C ascending
/// text, D a list with an error, E results, F a list with formula cells, G
/// descending numbers, H numbers around an infinity, I non-ASCII, mixed
/// case and "strasse" text, J unsorted with an empty cell in the middle, K
/// unsorted with text. Rows 1-10, K 1-12.
fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 20);

    // A: 3, "b", TRUE, blank, 0, "B", 3, "", FALSE, 2.5
    store.set_number(sheet, 0, 0, 3.0, 0);
    store.set_string(sheet, 1, 0, "b", 0);
    store.set_bool(sheet, 2, 0, true, 0);
    store.set_number(sheet, 4, 0, 0.0, 0);
    store.set_string(sheet, 5, 0, "B", 0);
    store.set_number(sheet, 6, 0, 3.0, 0);
    store.set_string(sheet, 7, 0, "", 0);
    store.set_bool(sheet, 8, 0, false, 0);
    store.set_number(sheet, 9, 0, 2.5, 0);

    for (row, value) in [1.0, 2.0, 2.0, 3.0, 5.0, 8.0].into_iter().enumerate() {
        store.set_number(sheet, row, 1, value, 0);
    }
    for (row, text) in ["apple", "Banana", "banana", "cherry", "date", "fig"]
        .into_iter()
        .enumerate()
    {
        store.set_string(sheet, row, 2, text, 0);
    }

    store.set_number(sheet, 0, 3, 1.0, 0);
    store.set_formula(sheet, 1, 3, "=1/0", 0);
    store.set_number(sheet, 2, 3, 3.0, 0);
    store.set_number(sheet, 3, 3, 4.0, 0);

    for row in 0..10 {
        store.set_number(sheet, row, 4, f64_from_usize((row + 1) * 10), 0);
    }

    store.set_formula(sheet, 0, 5, "=1+1", 0);
    store.set_number(sheet, 1, 5, 5.0, 0);
    store.set_formula(sheet, 2, 5, "=B2*3", 0);
    store.set_number(sheet, 3, 5, 7.0, 0);

    for (row, value) in [9.0, 7.0, 7.0, 4.0, 2.0, 1.0].into_iter().enumerate() {
        store.set_number(sheet, row, 6, value, 0);
    }

    // H: 1, an infinity (read as `#NUM!`), 2.
    store.set_number(sheet, 0, 7, 1.0, 0);
    store.set_number(sheet, 1, 7, f64::INFINITY, 0);
    store.set_number(sheet, 2, 7, 2.0, 0);

    store.set_string(sheet, 0, 8, "café", 0);
    store.set_string(sheet, 1, 8, "Key", 0);
    store.set_string(sheet, 2, 8, "strasse", 0);

    // J: 10, 2, -1, FALSE, blank, 1, 2, 5, 4, 0
    for (row, value) in [10.0, 2.0, -1.0].into_iter().enumerate() {
        store.set_number(sheet, row, 9, value, 0);
    }
    store.set_bool(sheet, 3, 9, false, 0);
    for (row, value) in [1.0, 2.0, 5.0, 4.0, 0.0].into_iter().enumerate() {
        store.set_number(sheet, row + 5, 9, value, 0);
    }

    // K: -1, 8, -1, -2, "c", 0, 8, 1.7, "~", 5.1, 8, 2
    for (row, value) in [-1.0, 8.0, -1.0, -2.0].into_iter().enumerate() {
        store.set_number(sheet, row, 10, value, 0);
    }
    store.set_string(sheet, 4, 10, "c", 0);
    for (row, value) in [0.0, 8.0, 1.7].into_iter().enumerate() {
        store.set_number(sheet, row + 5, 10, value, 0);
    }
    store.set_string(sheet, 8, 10, "~", 0);
    for (row, value) in [5.1, 8.0, 2.0].into_iter().enumerate() {
        store.set_number(sheet, row + 9, 10, value, 0);
    }

    (store, sheet)
}

/// The displayed result of `source` with `copies` identical formulas.
fn result(source: &str, copies: usize) -> String {
    let (mut store, sheet) = store();
    for copy in 0..copies {
        store.set_formula(sheet, copy, RESULT_COLUMN, source, 0);
    }
    store.recompute(sheet);
    let results: Vec<String> = (0..copies)
        .map(|copy| shown(&store, sheet, copy, RESULT_COLUMN))
        .collect();
    assert!(
        results.iter().all(|value| value == &results[0]),
        "{source}: copies disagree: {results:?}"
    );
    results[0].clone()
}

const CASES: &[(&str, &str)] = &[
    // Duplicates: the first match forwards, the last in reverse.
    ("=MATCH(3,A1:A10,0)", "1"),
    ("=XMATCH(3,A1:A10,0,-1)", "7"),
    ("=XMATCH(2,B1:B6,0,1)", "2"),
    ("=XMATCH(2,B1:B6,0,-1)", "3"),
    ("=XMATCH(2,B1:B6,0,2)", "2"),
    ("=XMATCH(2,B1:B6,0,-2)", "3"),
    ("=XLOOKUP(3,A1:A10,E1:E10,\"none\",0,-1)", "70"),
    // Text matches without case, in a mixed list and a sorted one.
    ("=MATCH(\"B\",A1:A10,0)", "2"),
    ("=XMATCH(\"b\",A1:A10,0,-1)", "6"),
    ("=MATCH(\"BANANA\",C1:C6,0)", "2"),
    ("=XMATCH(\"banana\",C1:C6,0,-1)", "3"),
    ("=VLOOKUP(\"Cherry\",C1:E6,3,FALSE)", "40"),
    ("=MATCH(\"CAFÉ\",I1:I2,0)", "1"),
    ("=XMATCH(\"k*\",I1:I2,2)", "2"),
    // XMATCH, XLOOKUP, COUNTIF and UNIQUE share the equality of `=`.
    ("=XMATCH(\"straße\",I1:I3)", "3"),
    ("=XLOOKUP(\"straße\",I1:I3,E1:E3)", "30"),
    // A regular expression compares the letters themselves.
    ("=XMATCH(\"straße\",I1:I3,3)", "#N/A"),
    ("=XMATCH(\"stra(ß|ss)e\",I1:I3,3)", "3"),
    ("=COUNTIF(I1:I3,\"straße\")", "1"),
    ("=ROWS(UNIQUE(VSTACK(\"straße\",I3)))", "1"),
    ("=\"straße\"=I3", "TRUE"),
    ("=MATCH(0,A1:A10,0)", "5"),
    ("=MATCH(FALSE,A1:A10,0)", "9"),
    ("=MATCH(\"\",A1:A10,0)", "8"),
    ("=MATCH(A4,A1:A10,0)", "5"),
    ("=XMATCH(A4,A1:A10)", "4"),
    ("=XMATCH(0,A1:A10,0,-1)", "5"),
    ("=XMATCH(FALSE,A1:A10,0,-1)", "9"),
    ("=XMATCH(\"\",A1:A10,0,-1)", "8"),
    ("=MATCH(TRUE,A1:A10,0)", "3"),
    ("=MATCH(2.5,A1:A10,0)", "10"),
    ("=MATCH(4,A1:A10,0)", "#N/A"),
    ("=MATCH(\"c\",A1:A10,0)", "#N/A"),
    // Approximate matches, both directions and both list orders. MATCH's
    // halving answers with the last position of the nearest value, as Excel
    // gives 3 for `MATCH(1,{1,1,1},1)`; XLOOKUP's linear search the first.
    ("=MATCH(2.5,B1:B6,1)", "3"),
    ("=MATCH(0,B1:B6,1)", "#N/A"),
    ("=MATCH(9,B1:B6,1)", "6"),
    ("=VLOOKUP(4,B1:E6,4,TRUE)", "40"),
    ("=MATCH(\"c\",C1:C6,1)", "3"),
    ("=MATCH(\"zz\",C1:C6,1)", "6"),
    ("=MATCH(5,G1:G6,-1)", "3"),
    ("=MATCH(10,G1:G6,-1)", "#N/A"),
    ("=XLOOKUP(6,B1:B6,E1:E6,\"none\",1)", "60"),
    ("=XLOOKUP(6,B1:B6,E1:E6,\"none\",-1)", "50"),
    ("=XLOOKUP(2.5,A1:A10,E1:E10,\"none\",1)", "100"),
    ("=XLOOKUP(2.6,A1:A10,E1:E10,\"none\",-1)", "100"),
    ("=XLOOKUP(6,B1:B6,E1:E6,\"none\",-1,2)", "50"),
    ("=XLOOKUP(6,G1:G6,E1:E6,\"none\",-1,-2)", "40"),
    ("=XLOOKUP(6,G1:G6,E1:E6,\"none\",1,-2)", "30"),
    // Binary search on a list in the wrong order.
    ("=XMATCH(5,G1:G6,0,2)", "#N/A"),
    ("=XMATCH(3,B1:B6,0,-2)", "#N/A"),
    // Mixed keys against a typed list: the halving compares the key with
    // values of its own type only.
    ("=MATCH(\"2\",B1:B6,0)", "#N/A"),
    ("=MATCH(TRUE,B1:B6,0)", "#N/A"),
    ("=MATCH(2,C1:C6,1)", "#N/A"),
    ("=VLOOKUP(\"x\",B1:E6,2,TRUE)", "#N/A"),
    ("=MATCH(3,D1:D4,0)", "3"),
    ("=VLOOKUP(4,D1:E4,2,FALSE)", "40"),
    ("=HLOOKUP(20,D2:G2,1,FALSE)", "20"),
    ("=XMATCH(9,D1:D4,1)", "2"),
    ("=MATCH(1,D1:D4,0)", "1"),
    ("=MATCH(5,D1:D4,1)", "4"),
    ("=XMATCH(4,D1:D4,0,-1)", "4"),
    ("=MATCH(1/0,B1:B6,0)", "#DIV/0!"),
    ("=XLOOKUP(1/0,B1:B6,E1:E6)", "#DIV/0!"),
    // Lists with formula cells.
    ("=MATCH(6,F1:F4,0)", "3"),
    ("=VLOOKUP(2,F1:F4,1,FALSE)", "2"),
    ("=XLOOKUP(7,F1:F4,E1:E4)", "40"),
    ("=XMATCH(\"b*\",C1:C6,2)", "2"),
    ("=XMATCH(\"?a*\",C1:C6,2,-1)", "5"),
    ("=XLOOKUP(\"*e\",C1:C6,E1:E6,\"none\",2)", "10"),
    ("=XMATCH(\"*\",A1:A10,2)", "2"),
    ("=VLOOKUP(3,B1:E6,5,FALSE)", "#REF!"),
    ("=VLOOKUP(3,B1:E6,0,FALSE)", "#VALUE!"),
    ("=HLOOKUP(2,B1:E1,2,FALSE)", "#N/A"),
    ("=HLOOKUP(10,B1:E1,2,FALSE)", "#REF!"),
    ("=HLOOKUP(\"apple\",C1:E2,2,FALSE)", "Banana"),
    ("=MATCH(1,H1:H3,0)", "1"),
    ("=MATCH(2,H1:H3,0)", "3"),
    ("=XMATCH(2,H1:H3,0,-1)", "3"),
    ("=XMATCH(1,H1:H3,0,-1)", "1"),
    // Lists of different shapes, and keys that are not found.
    ("=XLOOKUP(3,B1:B6,E1:E5)", "#VALUE!"),
    ("=MATCH(3,B1:C6,0)", "#N/A"),
    ("=XLOOKUP(99,B1:B6,E1:E6)", "#N/A"),
    ("=XLOOKUP(99,B1:B6,E1:E6,\"none\")", "none"),
    // An entry of another type in the middle, and an empty last argument.
    ("=MATCH(0,J1:J10)", "3"),
    ("=MATCH(3,J1:J10)", "7"),
    ("=LOOKUP(0,J1:J10,E1:E10)", "30"),
    ("=VLOOKUP(0,J1:J10,1)", "-1"),
    ("=MATCH(0,J1:J10,)", "10"),
    ("=MATCH(8,K1:K12)", "11"),
    ("=MATCH(8,K:K)", "12"),
    ("=VLOOKUP(0,J1:J10,1,)", "0"),
    // A list of one cell beside a longer return range.
    ("=XLOOKUP(4,D2,E1:E6)", "#N/A"),
    ("=XLOOKUP(4,B1,E1:E6)", "#N/A"),
    ("=XLOOKUP(4,B1:B2,E1:E6)", "#VALUE!"),
    ("=XLOOKUP(4,B1,A1:B6)", "#VALUE!"),
];

/// MATCH ignores the case of every letter, also of those that Excel's order
/// keeps apart from their small form, such as "ϴ" and "θ".
#[test]
fn a_shared_match_ignores_the_case_of_every_letter() {
    let capitals: Vec<String> = ('\0'..=char::MAX)
        .map(String::from)
        .filter(|letter| letter.to_lowercase() != *letter)
        .collect();
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, capitals.len());
    for (row, capital) in capitals.iter().enumerate() {
        store.set_string(sheet, row, 0, capital, 0);
        store.set_string(sheet, row, 1, &capital.to_lowercase(), 0);
        let source = format!("=MATCH(B{},A$1:A${},0)", row + 1, capitals.len());
        store.set_formula(sheet, row, 2, &source, 0);
    }
    store.recompute(sheet);

    for (row, capital) in capitals.iter().enumerate() {
        let small = capital.to_lowercase();
        let first = capitals
            .iter()
            .position(|other| other.to_lowercase() == small)
            .map(|position| (position + 1).to_string());
        assert_eq!(Some(shown(&store, sheet, row, 2)), first, "{capital}");
    }
}

/// Many cells that equal the key in Excel's order but have other letters hide
/// neither the one that matches nor a miss.
#[test]
fn a_shared_match_passes_equal_texts_with_other_letters() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 40);
    for row in 0..40 {
        store.set_string(
            sheet,
            row,
            0,
            if row == 30 { "STRASSE" } else { "straße" },
            0,
        );
        store.set_formula(sheet, row, 1, "=MATCH(\"strasse\",A$1:A$40,0)", 0);
        store.set_formula(sheet, row, 2, "=MATCH(\"strasse\",A$1:A$30,0)", 0);
    }
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, 5, 1), "31");
    assert_eq!(shown(&store, sheet, 5, 2), "#N/A");
}

/// Excel's longest cell text, in bytes for ASCII.
const LONGEST_CELL_TEXT: usize = 32_767;

/// Rows of long text whose bytes, with the range's values, pass the 64 MiB
/// range limit (2,100 x 32,767 bytes is about 69 MB).
const LONG_TEXT_ROWS: usize = 2_100;

/// A sheet whose column `long_column` holds [`LONG_TEXT_ROWS`] cells of the
/// longest text, and whose column B holds `short_column` in the same rows.
fn long_text_store(long_column: usize, short_column: &[&str]) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, LONG_TEXT_ROWS);
    let long_text = "x".repeat(LONGEST_CELL_TEXT);
    for row in 0..LONG_TEXT_ROWS {
        store.set_string(sheet, row, long_column, &long_text, 0);
    }
    for (row, text) in short_column.iter().enumerate() {
        store.set_string(sheet, row, 1, text, 0);
    }
    (store, sheet)
}

/// The displayed result of `source`, written in column C of `store`.
fn long_text_result((mut store, sheet): (CellStore, u32), source: &str) -> String {
    store.set_formula(sheet, 0, 2, source, 0);
    store.recompute(sheet);
    shown(&store, sheet, 0, 2)
}

/// A lookup's range limit counts the text of its own cells: the long text
/// of the column beside it doesn't fail the lookup, and its own long text
/// does, as for any range read.
#[test]
fn lookup_range_limit_counts_the_range_own_text() {
    let beside = long_text_store(0, &["a", "b", "c"]);
    assert_eq!(long_text_result(beside, "=MATCH(\"c\",B1:B2100,0)"), "3");

    let own = long_text_store(1, &[]);
    assert_eq!(long_text_result(own, "=MATCH(\"c\",B1:B2100,0)"), "#NUM!");
}

#[test]
fn lookup_results_match_the_recorded_rules() {
    let mut failures = Vec::new();
    for &(source, expected) in CASES {
        for copies in [1, SHARED_COPIES] {
            let actual = result(source, copies);
            if actual != expected {
                failures.push(format!(
                    "{source} x{copies}: expected {expected}, got {actual}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
