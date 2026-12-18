//! The reference operators: intersection (space), implicit intersection
//! (`@`), union (comma inside parentheses), the range operator between any
//! references (`A1:A2:A3`), trim references (`A1:.A9`) and 3-D references
//! across a span of sheet tabs.

use super::*;

/// A1:E4 hold `10 * row + column`, both counted from 1: B2 is 22.
fn grid_sheet(store: &mut CellStore, formula_rows: usize) -> u32 {
    let sheet = store.add_sheet(7, 4.max(formula_rows));
    for row in 0..4 {
        for column in 0..5 {
            store.set_number(sheet, row, column, ((row + 1) * 10 + column + 1) as f64, 0);
        }
    }
    sheet
}

fn assert_results(store: &CellStore, sheet: u32, column: usize, cases: &[(&str, &str)]) {
    for (row, (formula, expected)) in cases.iter().enumerate() {
        let actual = match string(store, sheet, row, column) {
            Some(text) => text,
            None => number(store, sheet, row, column).to_string(),
        };
        assert_eq!(&actual, expected, "{formula}");
    }
}

fn set_formulas(store: &mut CellStore, sheet: u32, column: usize, cases: &[(&str, &str)]) {
    for (row, (formula, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.recompute(sheet);
}

#[test]
fn a_space_between_references_intersects_them_and_other_spaces_stay_insignificant() {
    let cases = [
        ("=SUM(A1:C3 B2:D4)", "110"),
        ("=A1:C3 C3:D4", "33"),
        ("=SUM(A1:C3 B1:D4 C2:C9)", "56"),
        ("=ROWS(A1:C3 B2:D4)", "2"),
        ("=SUM(A1:A2 C1:C2)", "#NULL!"),
        ("=A1:B2 C3:D4", "#NULL!"),
        ("=SUM(A1:C3 \"x\")", "#VALUE!"),
        ("=SUM( A1:A2 , B1 )", "44"),
        ("= A1 + B1 ", "23"),
        ("=IF( A1 > 5 , \"big\" , \"small\" )", "big"),
        ("=SUM (A1:A2)", "32"),
    ];
    let mut store = CellStore::new();
    let sheet = grid_sheet(&mut store, cases.len());
    set_formulas(&mut store, sheet, 6, &cases);
    assert_results(&store, sheet, 6, &cases);
    assert_eq!(
        store.formula_source(sheet, 0, 6).as_deref(),
        Some("=SUM(A1:C3 B2:D4)")
    );
}

#[test]
fn an_intersection_with_a_deleted_operand_parses_back_as_ref_error() {
    let mut store = CellStore::new();
    let data = store.add_sheet(4, 4);
    store.set_sheet_name(data, "Data", "Data");
    let main = grid_sheet(&mut store, 4);
    store.set_sheet_name(main, "Main", "Main");
    store.set_formula(main, 0, 6, "=SUM(Data!A1:C3 B2:D4)", 0);
    store.recompute(main);

    assert!(store.remove_sheet(data));
    let source = store.formula_source(main, 0, 6).unwrap_or_default();
    assert_eq!(source, "=SUM(#REF! B2:D4)");

    // A reload parses the stored text again.
    store.set_formula(main, 0, 6, &source, 0);
    store.recompute(main);
    assert_eq!(string(&store, main, 0, 6).as_deref(), Some("#REF!"));
}

/// `@` reads the cell of a range in the formula's row or column, `#VALUE!`
/// when there is none, and an array's top-left value, as Excel's implicit
/// intersection operator does.
#[test]
fn an_at_sign_reads_one_value_in_the_formula_row_or_column() {
    let cases = [
        ("=@A1:A4", "11"),
        ("=@A:A*2", "42"),
        ("=@OFFSET(A1,0,1,4,1)", "32"),
        ("=@A1:E1", "#VALUE!"),
        ("=@B1:B4", "#VALUE!"),
        ("=@SEQUENCE(3,1,7)", "7"),
        ("=SUM(@C1,@{5,6})", "18"),
    ];
    let mut store = CellStore::new();
    let sheet = grid_sheet(&mut store, cases.len());
    set_formulas(&mut store, sheet, 6, &cases);
    assert_results(&store, sheet, 6, &cases);
    assert_eq!(
        store.formula_source(sheet, 1, 6).as_deref(),
        Some("=@A:A*2")
    );
}

#[test]
fn a_comma_inside_parentheses_unites_references_for_the_functions_that_take_them() {
    let cases = [
        ("=SUM((A1:A2,C1:C2))", "68"),
        ("=SUM(A1:A2,C1:C2)", "68"),
        ("=COUNT((A1,B2,C3))", "3"),
        ("=INDEX((A1:B2,D1:E2),1,1,2)", "14"),
        ("=INDEX((A1:B2,D1:E2),2,2)", "22"),
        ("=INDEX((A1:B2,D1:E2),1,1,3)", "#REF!"),
        ("=INDEX(A1:B2,1,1,2)", "#REF!"),
        ("=AREAS((A1:B2,D1:E2,E4))", "3"),
        ("=AREAS(A1:C3 B2:D4)", "1"),
        ("=AREAS(A1:G20)", "1"),
        ("=SMALL((A1:A2,C1:C2),2)", "13"),
        ("=LARGE((A1:A2,C1:C2),1)", "23"),
        ("=(A1,B1)", "#VALUE!"),
        ("=VLOOKUP(11,(A1:B2,D1:E2),2)", "#VALUE!"),
        ("=ROWS((A1:A2,C1:C2))", "#REF!"),
        ("=SUM((A1,1))", "#VALUE!"),
        ("=SUMPRODUCT((A1:A2,C1:C2))", "#VALUE!"),
        ("=CORREL((A1:A2,C1:C2),A1:B2)", "#VALUE!"),
    ];
    let mut store = CellStore::new();
    let sheet = grid_sheet(&mut store, cases.len());
    set_formulas(&mut store, sheet, 6, &cases);
    assert_results(&store, sheet, 6, &cases);

    store.set_number(sheet, 1, 2, 100.0, 0);
    store.recompute(sheet);
    assert_close(number(&store, sheet, 0, 6), 145.0);
    assert_eq!(
        store.formula_source(sheet, 0, 6).as_deref(),
        Some("=SUM((A1:A2,C1:C2))")
    );
}

/// A1:A5 hold 1 to 5, B1:B3 10, 20 and 30, C3:C5 1, 2 and 3, K3 1 and L4 2,
/// as on the sheets these cases were checked on in Excel 16.0.20625.
const RANGE_DATA: &[&[&str]] = &[
    &["1", "10"],
    &["2", "20"],
    &["3", "30", "1", "", "", "", "", "", "", "", "1"],
    &["4", "", "2", "", "", "", "", "", "", "", "", "2"],
    &["5", "", "3"],
];

/// The column and first row of the cases: below and right of every row and
/// column a case reads, so whole rows and columns stay clear of them.
const RANGE_CASES_AT: (usize, usize) = (9, 15);

/// A workbook whose first sheet holds [`RANGE_DATA`] and room for `cases`
/// rows of cases, with a sheet `Data` after it and the names `pC` (A3) and
/// `pV` (5) on the first sheet.
fn range_workbook(cases: usize) -> (CellStore, u32) {
    let (first_row, column) = RANGE_CASES_AT;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(column + 1, first_row + cases);
    store.set_sheet_name(sheet, "Main", "Main");
    let data = store.add_sheet(2, 2);
    store.set_sheet_name(data, "Data", "Data");
    write_cells(&mut store, sheet, RANGE_DATA);
    assert!(store.set_named_formula("pC", -1, "=Main!$A$3"), "pC");
    assert!(store.set_named_formula("pV", -1, "=5"), "pV");
    (store, sheet)
}

/// Enters the cases from [`RANGE_CASES_AT`] and reports every mismatch.
fn assert_range_cases(store: &mut CellStore, sheet: u32, cases: &[(&str, &str)]) {
    let (first_row, column) = RANGE_CASES_AT;
    for (offset, (formula, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, first_row + offset, column, formula, 0);
    }
    store.commit_sources();
    let mismatches: Vec<String> = cases
        .iter()
        .enumerate()
        .filter_map(|(offset, (formula, expected))| {
            let actual = shown(store, sheet, first_row + offset, column);
            (actual != *expected).then(|| format!("{formula}: expected {expected}, got {actual}"))
        })
        .collect();
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

/// `:` between references that are not the two ends of one written range
/// covers the smallest range around them, whatever gives each reference,
/// as Excel 16.0.20625 does.
#[test]
fn a_colon_between_any_references_covers_the_range_around_them() {
    let cases = [
        ("=SUM(A1:A2:A3)", "6"),
        ("=SUM(A3:A1:A2)", "6"),
        ("=SUM(A1:B2:A3)", "66"),
        ("=ROWS(A1:A2:A5)", "5"),
        ("=COLUMNS(A1:A2:C1)", "3"),
        ("=COLUMNS(A:A:C:C)", "3"),
        ("=ROWS(A:A:C:C)", "1048576"),
        ("=ROWS(A1:A2:B:B)", "1048576"),
        ("=ROWS(1:2:5:5)", "5"),
        ("=COLUMNS(A1:A3:5:5)", "16384"),
        ("=SUM(A1:INDEX(A1:A5,3))", "6"),
        ("=SUM(INDEX(A1:A5,2):A4)", "9"),
        ("=SUM(INDEX(A1:A5,2):INDEX(A1:A5,4))", "9"),
        ("=SUM(A1:INDEX((A1:A5,B1:B3),2,1,2))", "33"),
        ("=SUM(A1:OFFSET(A1,2,0))", "6"),
        ("=SUM(A1:INDIRECT(\"A3\"))", "6"),
        ("=SUM(A1:IF(TRUE,A3,A4))", "6"),
        ("=SUM(A1:CHOOSE(2,A2,A4))", "10"),
        ("=SUM(A1:XLOOKUP(3,A1:A5,A1:A5))", "6"),
        ("=SUM(XLOOKUP(2,A1:A5,A1:A5):XLOOKUP(4,A1:A5,A1:A5))", "9"),
        ("=SUM(A1:XLOOKUP(3,A1:A5,A1:B5))", "66"),
        ("=SUM(A1:XLOOKUP(20,B1:B3,A1:A3))", "3"),
        ("=SUM(A1:XLOOKUP(2,A1:A5,A1:A5,,0,-1))", "3"),
        ("=SUM(A1:XLOOKUP(9,A1:A5,A1:A5,A4))", "10"),
        ("=SUM(A1:XLOOKUP(9,A1:A5,A1:A5))", "#N/A"),
        ("=SUM(A1:XLOOKUP(9,A1:A5,A1:A5,7))", "#VALUE!"),
        ("=SUM(A1:XLOOKUP(3,A1:A5,{1;2;3;4;5}))", "#VALUE!"),
        ("=SUM(C1..C8)", "6"),
        ("=SUM(A1..B3)", "66"),
        ("=ROWS(A1:Y1#)", "#REF!"),
        ("=SUM((A1:A2):A3)", "6"),
        ("=SUM(A1:(A3))", "6"),
        ("=LET(x,A3,SUM(A1:x))", "6"),
        ("=LET(x,A1:A2,SUM(x:A4))", "10"),
        ("=SUM(A1:pC)", "6"),
        ("=SUM(pC:A5)", "12"),
        ("=SUM((A1,B1):A4)", "70"),
        ("=ROWS((A1,A3):A2)", "3"),
        ("=SUM(A1:A3 A2:B2:B4)", "5"),
        ("=SUM((A1:A3 A2:B2):B3)", "55"),
        ("=SUM(A1:@A3)", "6"),
        ("=COUNTIF(A1:A2:A3,\">1\")", "2"),
        ("=COUNTIF(A1:INDEX(A1:A5,3),\">1\")", "2"),
        ("=SUMIF(A1:A2:A5,\">2\",B1:B2:B5)", "30"),
        ("=INDEX(A1:A2:A5,4)", "4"),
        ("=VLOOKUP(3,A1:A2:B5,2,FALSE)", "30"),
        ("=ISREF(A1:A2:A3)", "TRUE"),
        ("=AREAS(A1:A2:A3)", "1"),
        ("=SUM(A1:INDEX(A1:A5,9))", "#REF!"),
        ("=SUM(A1:IF(TRUE,1,2))", "#VALUE!"),
        ("=SUM(A1:INDEX({1,2},1))", "#VALUE!"),
        ("=LET(x,5,SUM(A1:x))", "#VALUE!"),
        ("=SUM(A1:pV)", "#VALUE!"),
        ("=SUM(A1:nope)", "#NAME?"),
        ("=SUM(A1:NOSUCHFN())", "#NAME?"),
        ("=SUM(#REF!:A3)", "#REF!"),
        ("=SUM(A1:INDIRECT(\"zz\"))", "#REF!"),
        ("=SUM(Data!A1:A2:A3)", "#VALUE!"),
        ("=SUM(A1:Data!A3)", "#VALUE!"),
        ("=@A1:A2:A3", "#VALUE!"),
    ];
    let (mut store, sheet) = range_workbook(cases.len());
    assert_range_cases(&mut store, sheet, &cases);
}

/// A LAMBDA call on either side of `:` gives the reference its body gives,
/// as in Excel 16.0.20625.
#[cfg(feature = "analysis")]
#[test]
fn a_colon_takes_the_reference_a_lambda_call_gives() {
    let cases = [
        ("=SUM(A1:LAMBDA(r,r)(A3))", "6"),
        ("=SUM(LAMBDA(r,r)(A2):A4)", "9"),
        ("=SUM(A1:LAMBDA(r,OFFSET(r,1,0))(A2))", "6"),
        ("=SUM(A1:LAMBDA(r,r)(A2:A3))", "6"),
        ("=SUM(A1:LAMBDA(x,A3)(1))", "6"),
        ("=SUM(A1:LAMBDA(x,x)(3))", "#VALUE!"),
    ];
    let (mut store, sheet) = range_workbook(cases.len());
    assert_range_cases(&mut store, sheet, &cases);
}

/// `:.`, `.:` and `.:.` leave the blank rows and columns after, before or
/// around the values out of a written range, as Excel 16.0.20625 does. Only
/// an empty cell is blank there: a formula that returns "" is not.
#[test]
fn a_trim_reference_leaves_out_the_blank_edges_of_its_range() {
    let cases = [
        ("=ROWS(C1:.C8)", "5"),
        ("=ROWS(C1.:C8)", "6"),
        ("=ROWS(C1.:.C8)", "3"),
        ("=ROWS(C:.C)", "5"),
        ("=ROWS(C.:C)", "1048574"),
        ("=ROWS(C.:.C)", "3"),
        ("=SUM(C:.C)", "6"),
        ("=ROWS(J1.:.M8)", "2"),
        ("=COLUMNS(J1.:.M8)", "2"),
        ("=COLUMNS(J1:.M8)", "3"),
        ("=COLUMNS(J1.:M8)", "3"),
        ("=COLUMNS(J:.M)", "3"),
        ("=COLUMNS(J.:.M)", "2"),
        ("=ROWS(1:.8)", "5"),
        ("=ROWS(1.:.8)", "5"),
        ("=COLUMNS(3.:.4)", "12"),
        ("=ROWS($C$1:.$C$8)", "5"),
        ("=ROWS(E1:.E8)", "#REF!"),
        ("=ROWS(C1.:C1)", "#REF!"),
        ("=C3:.C3", "1"),
        ("=ROWS(C1:.C4:C8)", "8"),
        ("=COUNTIF(C1:.C8,\">1\")", "2"),
        ("=SUMIF(C:.C,\">1\")", "5"),
        ("=ISREF(C1:.C8)", "TRUE"),
        ("=AREAS(C1:.C8)", "1"),
        ("=ROWS(OFFSET(C1.:.C8,0,0))", "3"),
        ("=INDEX(C1.:.C8,2)", "2"),
        ("=ROWS(C1.:.C8 C4:D4)", "1"),
        ("=COUNTIF(C1:.C8:D1,\">0\")", "3"),
        ("=@C1.:.C8", "#VALUE!"),
        ("=ROWS(D1:.D9)", "9"),
    ];
    let (mut store, sheet) = range_workbook(cases.len());
    store.set_formula(sheet, 8, 3, "=\"\"", 0);
    assert_range_cases(&mut store, sheet, &cases);
}

/// A range operator or trim reference depends on every cell it can cover,
/// so an edit between its operands or at its blank edges recalculates it,
/// and one in a formula's result spills the cells it covers.
#[test]
fn range_operators_follow_edits_between_and_around_their_operands() {
    const SPILL_ROWS: usize = 3;
    let (mut store, sheet) = range_workbook(4 + SPILL_ROWS);
    let (first_row, column) = RANGE_CASES_AT;
    for (offset, formula) in [
        "=SUM(A1:A2:A5)",
        "=SUM(A1:INDEX(B1:B5,3))",
        "=ROWS(C1:.C8)",
        "=A1:A2:A3",
    ]
    .into_iter()
    .enumerate()
    {
        store.set_formula(sheet, first_row + offset, column, formula, 0);
    }
    store.commit_sources();
    let spilled = |store: &CellStore| {
        (0..SPILL_ROWS)
            .map(|row| shown(store, sheet, first_row + 3 + row, column))
            .collect::<Vec<_>>()
    };
    assert_eq!(spilled(&store), ["1", "2", "3"]);

    store.set_number(sheet, 2, 0, 100.0, 0);
    store.set_number(sheet, 6, 2, 7.0, 0);
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, first_row, column), "112");
    assert_eq!(shown(&store, sheet, first_row + 1, column), "163");
    assert_eq!(shown(&store, sheet, first_row + 2, column), "7");
    assert_eq!(spilled(&store), ["1", "2", "100"]);
}

/// Sheets First, Middle and Last hold 1, 10 and 100 in A1; Summary is
/// the fourth tab.
fn span_workbook() -> (CellStore, [u32; 4]) {
    let mut store = CellStore::new();
    let mut sheets = [0; 4];
    for (index, (name, value)) in [("First", 1.0), ("Middle", 10.0), ("Last", 100.0)]
        .into_iter()
        .enumerate()
    {
        sheets[index] = store.add_sheet(2, 2);
        store.set_sheet_name(sheets[index], name, name);
        store.set_number(sheets[index], 0, 0, value, 0);
    }
    sheets[3] = store.add_sheet(3, 3);
    store.set_sheet_name(sheets[3], "Summary", "Summary");
    (store, sheets)
}

#[test]
fn sheet_numbers_follow_added_and_moved_tabs() {
    let (mut store, [first, middle, last, summary]) = span_workbook();
    store.set_formula(summary, 0, 0, "=SHEETS()", 0);
    store.set_formula(summary, 1, 0, "=SHEET()", 0);
    store.set_formula(summary, 2, 0, "=SHEET(\"middle\")", 0);
    store.commit_sources();
    assert_close(number(&store, summary, 0, 0), 4.0);
    assert_close(number(&store, summary, 1, 0), 4.0);
    assert_close(number(&store, summary, 2, 0), 2.0);

    let added = store.add_sheet(2, 2);
    assert_close(number(&store, summary, 0, 0), 5.0);

    assert!(store.set_sheet_order(&[summary, last, middle, first, added]));
    assert_close(number(&store, summary, 1, 0), 1.0);
    assert_close(number(&store, summary, 2, 0), 3.0);
}

#[test]
fn a_three_d_reference_aggregates_the_same_cells_on_every_sheet_of_the_span() {
    let (mut store, [_, middle, last, summary]) = span_workbook();
    let cases = [
        ("=SUM(First:Last!A1)", "111"),
        ("=COUNT(First:Last!A1:B2)", "3"),
        ("=MAX('First:Last'!A1)", "100"),
        ("=AVERAGE(Last:First!A1)", "37"),
        ("=VLOOKUP(1,First:Last!A1:B2,1)", "#VALUE!"),
        ("=First:Last!A1", "#VALUE!"),
        ("=SUM(First:Missing!A1)", "#REF!"),
    ];
    for (row, (formula, _)) in cases.iter().enumerate() {
        store.set_formula(summary, row % 3, row.div_euclid(3), formula, 0);
    }
    store.recompute(summary);
    for (index, (formula, expected)) in cases.iter().enumerate() {
        let (row, column) = (index % 3, index.div_euclid(3));
        let actual = string(&store, summary, row, column)
            .unwrap_or_else(|| number(&store, summary, row, column).to_string());
        assert_eq!(&actual, expected, "{formula}");
    }
    #[cfg(feature = "analysis")]
    {
        store.set_formula(summary, 1, 2, "=INDEX(HSTACK(First:Last!A1:B1),1,5)", 0);
        store.set_formula(summary, 2, 2, "=ROWS(VSTACK(First:Last!A1:B2))", 0);
        store.recompute(summary);
        assert_close(number(&store, summary, 1, 2), 100.0);
        assert_close(number(&store, summary, 2, 2), 6.0);
    }

    store.set_number(middle, 0, 0, 20.0, 0);
    store.recompute(middle);
    assert_close(number(&store, summary, 0, 0), 121.0);

    assert!(store.rename_sheet(last, "Last", "Last Tab"));
    assert_eq!(
        store.formula_source(summary, 0, 0).as_deref(),
        Some("=SUM('First:Last Tab'!A1)")
    );
    assert_close(number(&store, summary, 0, 0), 121.0);
}

#[test]
fn inserting_moving_and_removing_tabs_inside_a_span_patches_its_dependencies() {
    let (mut store, [first, middle, last, summary]) = span_workbook();
    store.set_formula(summary, 0, 0, "=SUM(First:Last!A1)", 0);
    store.commit_sources();
    assert_close(number(&store, summary, 0, 0), 111.0);

    let inserted = store.add_sheet(2, 2);
    store.set_sheet_name(inserted, "Inserted", "Inserted");
    store.set_number(inserted, 0, 0, 1000.0, 0);
    store.commit_sources();
    assert_close(number(&store, summary, 0, 0), 111.0);

    let epoch = store.graph.epoch();
    assert!(store.set_sheet_order(&[first, inserted, middle, last, summary]));
    assert_eq!(store.graph.epoch(), epoch, "a tab move patches the index");
    assert_close(number(&store, summary, 0, 0), 1111.0);

    // The new reads are in the index: an edit on the inserted tab reaches
    // the formula without any rebuild.
    store.set_number(inserted, 0, 0, 2000.0, 0);
    store.commit_sources();
    assert_close(number(&store, summary, 0, 0), 2111.0);

    assert!(store.set_sheet_order(&[first, inserted, last, summary, middle]));
    assert_close(number(&store, summary, 0, 0), 2101.0);
    store.set_number(middle, 0, 0, 5000.0, 0);
    store.commit_sources();
    assert_close(number(&store, summary, 0, 0), 2101.0);

    assert!(store.remove_sheet(inserted));
    assert_close(number(&store, summary, 0, 0), 101.0);
    assert_eq!(
        store.formula_source(summary, 0, 0).as_deref(),
        Some("=SUM(First:Last!A1)")
    );

    assert!(!store.set_sheet_order(&[first, last, summary]));
    assert!(!store.set_sheet_order(&[first, last, summary, middle, middle]));
    assert!(!store.set_sheet_order(&[first, last, summary, inserted]));
}

#[test]
fn moving_or_removing_an_endpoint_moves_the_span_edge_as_excel_does() {
    let (mut store, [first, middle, last, summary]) = span_workbook();
    store.set_formula(summary, 0, 0, "=SUM(First:Last!A1)", 0);
    store.set_formula(summary, 1, 0, "=SUM(First:Middle!A1)", 0);
    store.commit_sources();
    // Summary moves out of the way first; it never enters a span, which
    // would make the formulas read themselves.
    assert!(store.set_sheet_order(&[summary, first, middle, last]));
    assert_close(number(&store, summary, 0, 0), 111.0);

    // Moving the first endpoint past the last one drops it: its inner
    // neighbour becomes the endpoint.
    assert!(store.set_sheet_order(&[summary, middle, last, first]));
    let source = |store: &CellStore, row| store.formula_source(summary, row, 0);
    assert_eq!(source(&store, 0).as_deref(), Some("=SUM(Middle:Last!A1)"));
    assert_close(number(&store, summary, 0, 0), 110.0);
    assert_eq!(source(&store, 1).as_deref(), Some("=SUM(Middle:Middle!A1)"));
    assert_close(number(&store, summary, 1, 0), 10.0);

    // Moving an endpoint outward widens the span over the tab it passes.
    assert!(store.set_sheet_order(&[summary, middle, first, last]));
    assert_eq!(source(&store, 0).as_deref(), Some("=SUM(Middle:Last!A1)"));
    assert_close(number(&store, summary, 0, 0), 111.0);

    // Removing an endpoint gives way to its inner neighbour.
    assert!(store.remove_sheet(last));
    assert_eq!(source(&store, 0).as_deref(), Some("=SUM(Middle:First!A1)"));
    assert_close(number(&store, summary, 0, 0), 11.0);

    // Removing every sheet of a span leaves #REF!: `Middle:Middle` loses its
    // only sheet, while `Middle:First` keeps `First`.
    assert!(store.remove_sheet(middle));
    assert_eq!(source(&store, 0).as_deref(), Some("=SUM(First:First!A1)"));
    assert_close(number(&store, summary, 0, 0), 1.0);
    assert_eq!(source(&store, 1).as_deref(), Some("=SUM(#REF!)"));
    assert_eq!(string(&store, summary, 1, 0).as_deref(), Some("#REF!"));
}
