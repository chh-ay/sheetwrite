//! SUBTOTAL over hidden rows and nested subtotals, and the recalculation that
//! a hidden-row change starts.

use sheetwrite_document::MadeBy;

use crate::store::CellStore;
use crate::tests::support::hide_rows;
use crate::types::FormulaError;

const DATA_COLUMN: usize = 0;
const FORMULA_COLUMN: usize = 2;

/// The Microsoft SUBTOTAL example: 120, 10, 150 and 23 in A1:A4.
/// <https://support.microsoft.com/en-us/excel/functions/subtotal-function>
fn microsoft_example(formulas: &[&str]) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    for (row, value) in [120.0, 10.0, 150.0, 23.0].into_iter().enumerate() {
        store.set_number(sheet, row, DATA_COLUMN, value, 0);
    }
    for (row, formula) in formulas.iter().enumerate() {
        store.set_formula(sheet, row, FORMULA_COLUMN, formula, 0);
    }
    store.commit_sources();
    (store, sheet)
}

/// Results rounded to ten decimals, since the running AVERAGE can differ from
/// the exact quotient in the last bit.
fn results(store: &CellStore, sheet: u32, count: usize) -> Vec<String> {
    const TEN_DECIMALS: f64 = 1e10;

    (0..count)
        .map(|row| {
            let cell = store.get_cell(sheet, row, FORMULA_COLUMN);
            cell.string()
                .unwrap_or_else(|| ((cell.num() * TEN_DECIMALS).round() / TEN_DECIMALS).to_string())
        })
        .collect()
}

#[test]
fn a_cell_argument_is_a_reference_whose_row_can_be_hidden() {
    let formulas = ["=SUBTOTAL(109,A1,A2)", "=SUBTOTAL(9,A2)"];
    let (mut store, sheet) = microsoft_example(&formulas);
    assert_eq!(results(&store, sheet, formulas.len()), ["130", "10"]);

    hide_rows(&mut store, sheet, 1, 1);

    assert_eq!(results(&store, sheet, formulas.len()), ["120", "10"]);
}

#[test]
fn nested_subtotals_and_errors_in_hidden_rows_are_skipped() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    store.set_number(sheet, 0, 0, 10.0, 0);
    store.set_number(sheet, 1, 0, 20.0, 0);
    store.set_formula(sheet, 2, 0, "=SUBTOTAL(9,A1:A2)", 0);
    store.set_formula(sheet, 3, 0, "=1/0", 0);
    store.set_formula(sheet, 0, FORMULA_COLUMN, "=SUBTOTAL(9,A1:A3)", 0);
    store.set_formula(sheet, 1, FORMULA_COLUMN, "=SUBTOTAL(109,A1:A4)", 0);
    store.set_formula(sheet, 2, FORMULA_COLUMN, "=SUBTOTAL(9,A1:A4)", 0);
    store.commit_sources();

    hide_rows(&mut store, sheet, 3, 3);

    assert_eq!(
        results(&store, sheet, 3),
        ["30", "30", FormulaError::DivZero.shown_text()]
    );
}

#[test]
fn inside_a_mutation_the_commit_barrier_recalculates() {
    let (mut store, sheet) = microsoft_example(&["=SUBTOTAL(109,A1:A4)"]);

    store.begin_mutation();
    hide_rows(&mut store, sheet, 2, 3);
    assert_eq!(results(&store, sheet, 1), ["303"]);

    store.commit_sources();
    assert_eq!(results(&store, sheet, 1), ["130"]);
}

#[test]
fn rejects_kept_rows_out_of_order_and_missing_sheets() {
    let (mut store, sheet) = microsoft_example(&["=SUBTOTAL(9,A1:A4)"]);

    for kept in [&[2, 1][..], &[1, 1], &[12]] {
        assert!(!store.set_filtered_rows(sheet, Some(kept)), "{kept:?}");
    }
    assert!(!store.set_filtered_rows(sheet + 1, Some(&[0])));
    assert_eq!(results(&store, sheet, 1), ["303"]);
}

/// A row that goes to another place takes its mark along, and an undo shows it again.
#[test]
fn a_hidden_row_is_left_out_where_it_goes_and_comes_back_with_an_undo() {
    let (mut store, sheet) = microsoft_example(&["=SUBTOTAL(109,A1:A8)"]);
    let hide = r#"[{"type":"settings","sheetId":"s1","put":{"rows":[
        {"firstIndex":1,"lastIndex":1,"settings":{"isHidden":true}}]}}]"#;
    let answer = store.change_objects(hide);
    assert_eq!(results(&store, sheet, 1), ["293"]);

    store.move_rows(sheet, 1, 1, 6, MadeBy::ThisPerson);
    store.commit_sources();
    assert_eq!(results(&store, sheet, 1), ["293"]);
    store.move_rows(sheet, 6, 1, 1, MadeBy::ThisPerson);
    store.commit_sources();
    assert_eq!(results(&store, sheet, 1), ["293"]);

    let undo = answer.split_once(r#""undo":"#).unwrap().1;
    store.change_objects(undo.strip_suffix('}').unwrap());
    assert_eq!(results(&store, sheet, 1), ["303"]);
}

#[test]
fn hidden_rows_move_with_inserted_and_deleted_rows() {
    let (mut store, sheet) = microsoft_example(&["=SUBTOTAL(109,A1:A4)"]);
    hide_rows(&mut store, sheet, 1, 1);

    assert!(store.add_rows(sheet, 0, 1).is_some());
    store.commit_sources();
    assert_eq!(store.get_cell(sheet, 1, FORMULA_COLUMN).num(), 293.0);

    assert!(store.remove_rows(sheet, 2, 1).is_some());
    store.commit_sources();
    assert_eq!(store.get_cell(sheet, 1, FORMULA_COLUMN).num(), 293.0);
}

/// AGGREGATE's odd options skip rows hidden by hand or by a filter; option 4
/// and option 6 do not.
#[test]
fn aggregate_odd_options_skip_rows_hidden_by_hand_or_by_a_filter() {
    let formulas = [
        "=AGGREGATE(9,1,A1:A4)",
        "=AGGREGATE(9,3,A1:A5)",
        "=AGGREGATE(9,5,A1:A5)",
        "=AGGREGATE(9,7,A1:A5)",
        "=AGGREGATE(9,6,A1:A5)",
        "=AGGREGATE(9,4,A1:A4)",
        "=AGGREGATE(14,5,A1:A5,1)",
    ];
    let (mut store, sheet) = microsoft_example(&formulas);
    store.set_formula(sheet, 4, DATA_COLUMN, "=1/0", 0);
    // Row 2 is hidden by hand, rows 3 and 5 by a filter.
    let kept = vec![0, 1, 3, 5, 6, 7, 8, 9, 10, 11];
    hide_rows(&mut store, sheet, 1, 1);
    assert!(store.set_filtered_rows(sheet, Some(&kept)));
    store.commit_sources();

    assert_eq!(
        results(&store, sheet, formulas.len()),
        ["143", "143", "143", "143", "303", "303", "120"]
    );
}

#[test]
fn a_returned_reference_leaves_out_hidden_rows_and_nested_subtotals() {
    let formulas = [
        "=SUBTOTAL(109,INDEX(A1:B5,0,1))",
        "=SUBTOTAL(109,IF(TRUE,A1:A5))",
        "=SUBTOTAL(109,CHOOSE(2,B1:B5,A1:A5))",
        "=SUBTOTAL(109,TAKE(A1:A9,5))",
        "=SUBTOTAL(109,XLOOKUP(1,B1:B2,A1:A2,A1:A5))",
        "=SUBTOTAL(109,(A1:A2,A3:A5))",
        "=SUBTOTAL(109,A1:.A9)",
        "=AGGREGATE(9,1,OFFSET(INDEX(A1:B5,1,1),0,0,5))",
        "=AGGREGATE(9,1,LET(r,A1:A5,r))",
        "=SUM(BYROW(A1:A5,LAMBDA(r,SUBTOTAL(109,r))))",
        "=AGGREGATE(9,1,IFERROR(A1:A5,0))",
        "=AGGREGATE(9,1,A1:A5*1)",
        "=AGGREGATE(9,1,TAKE(A1:A5,{1;2}))",
        "=AGGREGATE(9,1,XLOOKUP({1;2},B1:B5,A1:A5))",
    ];

    let mut expected = ["143"; 14];
    expected[10..].fill(FormulaError::Value.shown_text());

    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, formulas.len());
    store.set_sheet_name(sheet, "s1", "Data");
    for (row, value) in [120.0, 10.0, 150.0, 23.0].into_iter().enumerate() {
        store.set_number(sheet, row, DATA_COLUMN, value, 0);
    }

    store.set_formula(sheet, 4, DATA_COLUMN, "=SUBTOTAL(9,A1:A4)", 0);
    for (row, formula) in formulas.iter().enumerate() {
        store.set_formula(sheet, row, FORMULA_COLUMN, formula, 0);
    }

    store.commit_sources();

    hide_rows(&mut store, sheet, 1, 2);

    assert_eq!(results(&store, sheet, formulas.len()), expected);
}

/// Excel passes a range to a LAMBDA as a reference, so SUBTOTAL and
/// AGGREGATE of the parameter skip the rows a filter hides, named or not.
#[test]
fn a_lambda_reads_a_range_parameter_without_its_hidden_rows() {
    let formulas = [
        "=Total(A1:A4)",
        "=LAMBDA(r,SUBTOTAL(9,r))(A1:A4)",
        "=LAMBDA(r,AGGREGATE(9,5,r))(A1:A4)",
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 12);
    store.set_sheet_name(sheet, "s1", "Data");
    assert!(store.set_named_formula("Total", -1, "=LAMBDA(r,SUBTOTAL(9,r))"));
    for (row, value) in [120.0, 10.0, 150.0, 23.0].into_iter().enumerate() {
        store.set_number(sheet, row, DATA_COLUMN, value, 0);
    }
    for (row, formula) in formulas.iter().enumerate() {
        store.set_formula(sheet, row, FORMULA_COLUMN, formula, 0);
    }
    store.commit_sources();
    assert_eq!(
        results(&store, sheet, formulas.len()),
        ["303", "303", "303"]
    );
    assert!(store.reads_row_visibility());

    // The filter keeps rows 1 and 3: 120 and 150.
    assert!(store.set_filtered_rows(sheet, Some(&[0, 2])));

    assert_eq!(
        results(&store, sheet, formulas.len()),
        ["270", "270", "270"]
    );
}
