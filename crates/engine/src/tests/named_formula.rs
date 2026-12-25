//! Defined names that hold a formula, and named LAMBDAs. Excel is the reference:
//! <https://support.microsoft.com/en-us/office/define-and-use-names-in-formulas-4d0f13ac-53b7-422e-afd2-abd7ff379c64>
//! <https://support.microsoft.com/en-us/office/lambda-function-bd212d27-1cd1-4321-a34a-ccbf254b8b67>

use std::cell::Cell;

use crate::sheet_handle::SheetHandle;
use crate::store::names::NAME_READS;
use crate::store::CellStore;
use crate::tests::support::tree_address;
use crate::tests::support::{evaluations, number, shown as shown_text, string as text};

/// `sheet` as the scope argument of the name functions, where -1 is the
/// workbook.
fn sheet_scope(sheet: u32) -> i32 {
    // The tests' few sheets fit; a sheet past i32 would name no scope.
    i32::try_from(sheet).unwrap_or(i32::MAX)
}

/// A store with one sheet, `Data`, holding 1, 2, 3 in A1:A3 and 10, 20, 30
/// in B1:B3.
fn data_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 12);
    store.set_sheet_name(sheet, "data", "Data");
    for (row, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
        store.set_number(sheet, row, 1, value * 10.0, 0);
    }
    (store, sheet)
}

/// OFFSET and a call of a name make the engine write the names of a formula
/// out before it calculates it. A name inside its own formula ends that, or
/// the reads double with each of 256 levels.
#[test]
fn names_that_use_one_another_are_written_out_once() {
    let (mut store, sheet) = data_store();
    store.set_formula(sheet, 0, 2, "=One", 0);
    store.set_formula(sheet, 1, 2, "=IFERROR(One,7)", 0);
    store.set_formula(sheet, 2, 2, "=SUM(Alone)", 0);
    store.set_formula(sheet, 3, 2, "=Bound", 0);
    for (name, source) in [
        ("Alone", "=IFERROR(Alone,1)+OFFSET(Data!$A$1,1,0)"),
        ("Bound", "=LET(v,OFFSET(Data!$A$1,Bound,0),v+Bound)"),
        ("Two", "=One+OFFSET(Data!$A$1,0,0)"),
        ("One", "=Two+1"),
    ] {
        NAME_READS.with(|reads| reads.set(0));
        assert!(store.set_named_formula(name, -1, source));
        let reads = NAME_READS.with(Cell::get);
        assert!(reads < 100, "{name} took {reads} reads of a name");
    }

    assert_eq!(shown_text(&store, sheet, 0, 2), "#NAME?");
    assert_eq!(shown_text(&store, sheet, 1, 2), "7");
    assert_eq!(shown_text(&store, sheet, 2, 2), "3");
    assert_eq!(shown_text(&store, sheet, 3, 2), "#NAME?");

    // Each name twice in the other, and one of them called.
    assert!(store.set_named_formula("Two", -1, "=IF(One>1,One,4)+OFFSET(Data!$A$1,0,0)"));
    assert!(store.set_named_formula("One", -1, "=Two(2)+Two"));
    assert_eq!(shown_text(&store, sheet, 0, 2), "#VALUE!");
}

/// `SUM` without parentheses is parsed as a name, which has no definition.
#[test]
fn a_function_passed_by_its_name_stays_one_beside_offset() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("Amounts", -1, "=OFFSET(Data!$B$1,0,0,3,1)"));
    for (plain, moving) in [
        (
            "=SUM(GROUPBY(A1:A3,B1:B3,SUM))",
            "=SUM(GROUPBY(A1:A3,OFFSET(B1:B3,0,0),SUM))",
        ),
        (
            "=SUM(GROUPBY(A1:A3,B1:B3,MAX))",
            "=SUM(GROUPBY(A1:A3,Amounts,MAX))",
        ),
        (
            "=SUM(PIVOTBY(A1:A3,A1:A3,B1:B3,SUM))",
            "=SUM(PIVOTBY(A1:A3,A1:A3,INDIRECT(\"B1:B3\"),SUM))",
        ),
    ] {
        store.set_formula(sheet, 0, 3, plain, 0);
        store.set_formula(sheet, 0, 4, moving, 0);
        let expected = shown_text(&store, sheet, 0, 3);
        assert!(!expected.starts_with('#'), "{plain}: {expected}");
        assert_eq!(shown_text(&store, sheet, 0, 4), expected, "{moving}");
    }
}

#[test]
fn a_dynamic_name_reads_the_range_its_formula_returns() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("Filled", -1, "=OFFSET(Data!$A$1,0,0,COUNT(Data!$A:$A),1)"));
    store.set_formula(sheet, 0, 3, "=SUM(Filled)", 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 6.0);

    store.set_number(sheet, 3, 0, 4.0, 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 10.0);
}

/// Excel keeps a name's relative references relative to A1 and moves them
/// to the cell that uses the name, wrapping past the last column and row, so
/// `=Data!XFD1` reads the cell to the left of each cell that uses it, and
/// `$A1048575:$A1` is the two rows above a cell and the cell itself.
#[test]
fn relative_references_in_a_name_follow_the_cell_that_uses_it() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("SameRow", -1, "=Data!$A1"));
    assert!(store.set_named_formula("Left", -1, "=Data!XFD1"));
    assert!(store.set_named_formula("LastThree", -1, "=SUM(Data!$A1048575:$A1)"));
    store.set_formula(sheet, 1, 3, "=SameRow*100", 0);
    store.set_formula(sheet, 2, 3, "=SameRow*100", 0);
    store.set_formula(sheet, 2, 2, "=Left+1", 0);
    store.set_formula(sheet, 2, 4, "=LastThree", 0);
    store.recompute(sheet);

    assert_eq!(number(&store, sheet, 1, 3), 200.0);
    assert_eq!(number(&store, sheet, 2, 3), 300.0);
    assert_eq!(number(&store, sheet, 2, 2), 31.0);
    assert_eq!(
        number(&store, sheet, 2, 4),
        6.0,
        "LastThree in row 3 is A1:A3"
    );
}

/// A relative name is read in place, its references moved by the reading
/// cell's row and column. A spilling formula is evaluated before the plain
/// formulas of the pass, so a formula cell the name reads is evaluated
/// inside that read: it reads its own references where they are written.
#[test]
fn a_formula_a_relative_name_reads_first_reads_its_own_cells() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    assert!(store.set_named_formula("Right", -1, "=B1+0"));
    store.set_number(sheet, 1, 2, 10.0, 0);
    store.set_number(sheet, 2, 2, 100.0, 0);
    store.set_formula(sheet, 1, 0, "=Right*{1;2}", 0);
    store.set_formula(sheet, 1, 1, "=C2+1", 0);
    store.recompute(sheet);
    assert_eq!(
        number(&store, sheet, 2, 0),
        22.0,
        "A3 spills B2*2, and B2 reads C2"
    );

    store.set_number(sheet, 1, 2, 20.0, 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 1, 1), 21.0, "B2 reads C2");
    assert_eq!(number(&store, sheet, 2, 0), 42.0, "A3 spills B2*2");
}

#[test]
fn a_chain_of_names_that_doubles_at_each_step_is_bounded() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("Step_30", -1, "=1"));
    for step in 1..30 {
        let source = format!("=Step_{next}+Step_{next}", next = step + 1);
        assert!(store.set_named_formula(&format!("Step_{step}"), -1, &source));
    }
    store.set_formula(sheet, 0, 3, "=Step_21", 0);
    store.set_formula(sheet, 1, 3, "=Step_1", 0);
    store.recompute(sheet);

    assert_eq!(number(&store, sheet, 0, 3), 512.0);
    assert_eq!(text(&store, sheet, 1, 3).as_deref(), Some("#NUM!"));
}

#[test]
fn a_spill_shrinks_with_the_name_it_reads() {
    for (formula, wide, one) in [
        ("=Values", ["20", "30", "40"], "20"),
        ("=Values*2", ["40", "60", "80"], "40"),
        ("=IF(TRUE,Values)", ["20", "30", "40"], "20"),
        ("=LET(v,Values,v+1)", ["21", "31", "41"], "21"),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 6);
        store.set_sheet_name(sheet, "data", "Data");
        for (row, value) in [(1, 20.0), (2, 30.0), (3, 40.0)] {
            store.set_number(sheet, row, 1, value, 0);
        }
        assert!(store.set_named_formula("Values", -1, "=Data!$B$2:$B$4"));
        store.set_formula(sheet, 1, 3, formula, 0);
        store.commit_sources();
        let shown = |store: &CellStore| [1, 2, 3].map(|row| shown_text(store, sheet, row, 3));
        assert_eq!(shown(&store), wide, "{formula}");

        assert!(store.set_named_formula("Values", -1, "=Data!$B$2"));
        store.commit_sources();
        assert_eq!(shown(&store), [one, "", ""], "{formula}, one cell");

        assert!(store.set_named_formula("Values", -1, "=Data!$B$2:$B$4"));
        store.commit_sources();
        assert_eq!(shown(&store), wide, "{formula}, three again");
    }
}

/// Defines `Step_0` as 1 and `count` names after it, each with `formula` of
/// the name before it, and returns what the cells show that read `shown`.
fn shown_through_names(
    count: usize,
    last_first: bool,
    formula: fn(&str) -> String,
    shown: [usize; 2],
) -> [String; 2] {
    let (mut store, sheet) = data_store();
    let mut steps: Vec<usize> = (0..=count).collect();
    if last_first {
        steps.reverse();
    }
    store.begin_mutation();
    for step in steps {
        let source = match step {
            0 => "=1".to_owned(),
            _ => formula(&format!("Step_{}", step - 1)),
        };
        assert!(store.set_named_formula(&format!("Step_{step}"), -1, &source));
    }
    for (row, step) in shown.into_iter().enumerate() {
        store.set_formula(sheet, row, 3, &format!("=Step_{step}"), 0);
    }
    store.commit_sources();
    [0, 1].map(|row| shown_text(&store, sheet, row, 3))
}

#[test]
fn a_long_chain_of_names_is_a_number_error() {
    let add_one = |name: &str| format!("={name}+1");
    let qualified = |name: &str| format!("=Data!{name}+1");
    let nested = |name: &str| format!("={}{name}{}", "ABS(".repeat(60), ")".repeat(60));
    for last_first in [false, true] {
        let shown = shown_through_names(300, last_first, add_one, [300, 40]);
        assert_eq!(shown, ["#NUM!", "41"], "last first: {last_first}");
    }
    assert_eq!(
        shown_through_names(1_500, false, add_one, [1_500, 40]),
        ["#NUM!", "41"]
    );
    assert_eq!(
        shown_through_names(1_500, false, qualified, [1_500, 40]),
        ["#NUM!", "41"]
    );
    assert_eq!(
        shown_through_names(200, false, nested, [200, 2]),
        ["#NUM!", "1"]
    );
}

#[test]
fn a_chain_of_qualified_names_that_doubles_at_each_step_is_bounded() {
    let double = |name: &str| format!("=Data!{name}+Data!{name}");
    assert_eq!(
        shown_through_names(40, false, double, [40, 9]),
        ["#NUM!", "512"]
    );
}

/// The name reads ([`NAME_READS`]) `run` takes on this thread.
fn name_reads(run: impl FnOnce()) -> usize {
    let before = NAME_READS.with(Cell::get);
    run();
    NAME_READS.with(Cell::get) - before
}

/// Define `Rate` for the workbook as 1, and with `sheet_rate` for the sheet
/// `Other` as 2 too; then a chain of 22 names over it, each using the next
/// twice, and formulas over the chain on both sheets. Returns the name reads
/// that defining the chain and binding and calculating the formulas take.
fn chain_over_rate(sheet_rate: bool) -> usize {
    let (mut store, sheet) = data_store();
    let other = store.add_sheet(2, 2);
    store.set_sheet_name(other, "other", "Other");
    assert!(store.set_named_formula("Rate", -1, "=1"), "define Rate");
    if sheet_rate {
        assert!(
            store.set_named_formula("Rate", sheet_scope(other), "=2"),
            "define Other's Rate"
        );
    }
    let reads = name_reads(|| {
        assert!(
            store.set_named_formula("Step_22", -1, "=Rate"),
            "define Step_22"
        );
        for step in 1..22 {
            let source = format!("=Step_{next}+Step_{next}", next = step + 1);
            assert!(
                store.set_named_formula(&format!("Step_{step}"), -1, &source),
                "define Step_{step}"
            );
        }
        store.set_formula(sheet, 0, 3, "=Step_1", 0);
        store.set_formula(sheet, 1, 3, "=Step_13", 0);
        store.set_formula(other, 0, 0, "=Step_13", 0);
        store.recompute(sheet);
        store.recompute(other);
    });

    assert_eq!(
        text(&store, sheet, 0, 3).as_deref(),
        Some("#NUM!"),
        "Step_1 is past the expansion bound"
    );
    assert_eq!(number(&store, sheet, 1, 3), 512.0, "Step_13 on Data");
    let on_other = if sheet_rate { 1024.0 } else { 512.0 };
    assert_eq!(number(&store, other, 0, 0), on_other, "Step_13 on Other");
    reads
}

/// A sheet's own name changes what the names over it read on that sheet,
/// not how often they are read: a chain over it is read about as often as
/// a chain over a workbook name, not once per path through the chain.
#[test]
fn a_chain_of_names_over_a_sheets_own_name_reads_as_often_as_over_a_workbook_name() {
    let workbook = chain_over_rate(false);
    let sheet = chain_over_rate(true);
    assert!(
        sheet <= 2 * workbook,
        "{sheet} name reads over a sheet's own name, {workbook} over a workbook name"
    );
}

/// Names hold constants and refer to other names; a cycle through names is
/// a name error. Excel gives each slicer and timeline a name that holds
/// `#N/A`, and writes `Sheet!#REF!` for a name whose cells were deleted; a
/// formula that uses either reads the error.
#[test]
fn names_refer_to_other_names_and_a_cycle_through_names_is_a_name_error() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("Rate", -1, "=0.1"));
    assert!(store.set_named_formula("Total", -1, "=SUM(Data!$B$1:$B$3)*(1+Rate)"));
    assert!(store.set_named_formula("Loop", -1, "=Loop+1"));
    assert!(store.set_named_formula("Slicer_Region", -1, "=#N/A"));
    assert!(store.set_named_formula("Deleted", -1, "=Data!#REF!"));
    store.set_formula(sheet, 0, 3, "=Total", 0);
    store.set_formula(sheet, 1, 3, "=Loop", 0);
    store.set_formula(sheet, 2, 3, "=Slicer_Region", 0);
    store.set_formula(sheet, 3, 3, "=Deleted", 0);
    store.recompute(sheet);

    assert!((number(&store, sheet, 0, 3) - 66.0).abs() < 1e-9);
    assert_eq!(text(&store, sheet, 1, 3).as_deref(), Some("#NAME?"));
    assert_eq!(text(&store, sheet, 2, 3).as_deref(), Some("#N/A"));
    assert_eq!(text(&store, sheet, 3, 3).as_deref(), Some("#REF!"));
    assert_eq!(
        store.named_formula_source("Slicer_Region", -1).as_deref(),
        Some("=#N/A")
    );
}

#[test]
fn invalid_names_and_formulas_are_refused() {
    let (mut store, _) = data_store();
    assert!(!store.set_named_formula("A1", -1, "=1"));
    assert!(!store.set_named_formula("Rate", -1, "=1+"));
    assert!(!store.set_named_formula("Rate", -1, "=Missing!A1"));
    assert!(!store.set_named_formula("Rate", 7, "=1"));
}

/// Excel keeps a name whose formula is a union of areas, written without
/// parentheses as Name Manager and XLSX hold it. The functions that read a
/// union read every area, INDEX picks one, AREAS counts them, and a value
/// position is `#VALUE!`, as for `(A1,A3)` in a cell. Row edits move the
/// areas and keep the formula as written.
#[test]
fn a_name_holds_a_union_of_areas() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("Picked", -1, "=Data!$A$1,Data!$B$2:$B$3"));
    assert!(store.set_named_formula("Grouped", -1, "=(Data!$A$1,Data!$A$3)"));
    assert!(store.set_named_formula("Alias", -1, "=Picked"));
    let cases = [
        ("=SUM(Picked)", 51.0),
        ("=COUNT(Picked)", 3.0),
        ("=MAX(Grouped)", 3.0),
        ("=SUM(Alias)", 51.0),
        ("=LARGE(Picked,2)", 20.0),
        ("=AVERAGE(Picked)", 17.0),
        ("=AREAS(Picked)", 2.0),
        ("=INDEX(Picked,2,1,2)", 30.0),
        ("=SUM((Picked,Data!$A$2))", 53.0),
        ("=IF(ISREF(Picked),1,0)", 1.0),
    ];
    for (row, (formula, _)) in cases.iter().enumerate() {
        store.set_formula(sheet, row, 3, formula, 0);
    }
    store.set_formula(sheet, 0, 4, "=Picked", 0);
    store.recompute(sheet);

    for (row, (formula, expected)) in cases.iter().enumerate() {
        assert_eq!(number(&store, sheet, row, 3), *expected, "{formula}");
    }
    assert_eq!(text(&store, sheet, 0, 4).as_deref(), Some("#VALUE!"));

    store.set_number(sheet, 0, 0, 5.0, 0);
    store.recompute(sheet);
    assert_eq!(
        number(&store, sheet, 0, 3),
        55.0,
        "a union name's cells are read again"
    );

    store.add_rows(sheet, 0, 1);
    assert_eq!(
        store.named_formula_source("Picked", -1).as_deref(),
        Some("=Data!$A$2,Data!$B$3:$B$4")
    );
}

/// `data_store` and a second sheet, `Other`, holding 4, 5, 6 in A1:A3 and 7
/// in B1.
fn two_sheet_store() -> (CellStore, u32, u32) {
    let (mut store, data) = data_store();
    let other = store.add_sheet(6, 12);
    store.set_sheet_name(other, "other", "Other");
    for (row, value) in [4.0, 5.0, 6.0].into_iter().enumerate() {
        store.set_number(other, row, 0, value, 0);
    }
    store.set_number(other, 0, 1, 7.0, 0);
    (store, data, other)
}

/// A sheet named `Summary`, for formulas that use names from another sheet.
fn add_summary(store: &mut CellStore) -> u32 {
    let summary = store.add_sheet(6, 6);
    store.set_sheet_name(summary, "summary", "Summary");
    summary
}

/// A formula and the values it must read on `Data` and on `Other`.
struct FormulaReads {
    formula: &'static str,
    on_data: f64,
    on_other: f64,
}

/// Defines the workbook `names` on `two_sheet_store`, writes each formula
/// of `reads` in column E, one per row, on `Data` and on `Other`, and
/// requires it to read its values there.
fn assert_workbook_names_read_each_sheet(names: &[(&str, &str)], reads: &[FormulaReads]) {
    let (mut store, data, other) = two_sheet_store();
    for (name, formula) in names {
        assert!(store.set_named_formula(name, -1, formula), "define {name}");
    }
    for sheet in [data, other] {
        for (row, read) in reads.iter().enumerate() {
            store.set_formula(sheet, row, 4, read.formula, 0);
        }
        store.recompute(sheet);
    }

    for (row, read) in reads.iter().enumerate() {
        let formula = read.formula;
        assert_eq!(
            number(&store, data, row, 4),
            read.on_data,
            "{formula} on Data"
        );
        assert_eq!(
            number(&store, other, row, 4),
            read.on_other,
            "{formula} on Other"
        );
    }
}

#[test]
fn a_workbook_name_without_a_sheet_reads_the_sheet_of_each_formula() {
    assert_workbook_names_read_each_sheet(
        &[("First", "=$B$1"), ("FirstTwice", "=$B$1*2")],
        &[
            FormulaReads {
                formula: "=First",
                on_data: 10.0,
                on_other: 7.0,
            },
            FormulaReads {
                formula: "=FirstTwice",
                on_data: 20.0,
                on_other: 14.0,
            },
        ],
    );
}

/// The name inside reads the sheet of the formula that uses the outer name.
#[test]
fn a_workbook_name_used_inside_another_name_reads_the_sheet_of_each_formula() {
    assert_workbook_names_read_each_sheet(
        &[
            ("Column", "=$A$1:$A$3"),
            ("ColumnTotal", "=SUM(Column)"),
            ("ColumnSecond", "=INDEX(Column,2)"),
            ("ColumnHeight", "=ROWS(Column)"),
            ("Alias", "=Column"),
        ],
        &[
            FormulaReads {
                formula: "=ColumnTotal",
                on_data: 6.0,
                on_other: 15.0,
            },
            FormulaReads {
                formula: "=ColumnSecond",
                on_data: 2.0,
                on_other: 5.0,
            },
            FormulaReads {
                formula: "=ColumnHeight",
                on_data: 3.0,
                on_other: 3.0,
            },
            FormulaReads {
                formula: "=SUM(Alias)",
                on_data: 6.0,
                on_other: 15.0,
            },
        ],
    );
}

#[test]
fn a_name_that_may_give_an_array_can_end_in_one_value() {
    let (mut store, data) = data_store();
    assert!(store.set_named_formula("Total", -1, "=LET(r,Data!$A$1:$A$3,SUM(r))"));
    store.set_formula(data, 0, 4, "=SUM(MAP(A1:A3,LAMBDA(a,Total)))", 0);
    store.set_formula(data, 1, 4, "=ROWS(VSTACK(Total,1))", 0);
    store.recompute(data);
    assert_eq!(shown_text(&store, data, 0, 4), "18");
    assert_eq!(shown_text(&store, data, 1, 4), "2");
}

/// Once the sheet's own name is removed, the workbook's applies on that sheet
/// again.
#[test]
fn a_workbook_name_reads_a_sheets_own_name_on_that_sheet() {
    let (mut store, data, other) = two_sheet_store();
    assert!(store.set_named_formula("Rate", -1, "=1"));
    assert!(store.set_named_formula("Rate", sheet_scope(other), "=2"));
    assert!(store.set_named_formula("Calc", -1, "=Rate*10"));
    store.set_formula(data, 0, 4, "=Calc", 0);
    store.set_formula(other, 0, 4, "=Calc", 0);
    store.recompute(data);
    store.recompute(other);
    assert_eq!(number(&store, data, 0, 4), 10.0);
    assert_eq!(number(&store, other, 0, 4), 20.0);

    assert!(store.remove_named_range("Rate", sheet_scope(other)));
    store.set_formula(other, 1, 4, "=Calc", 0);
    store.recompute(other);
    assert_eq!(number(&store, other, 0, 4), 10.0);
    assert_eq!(number(&store, other, 1, 4), 10.0);
}

#[test]
fn names_follow_row_and_column_edits_for_formulas_before_and_after_them() {
    let (mut store, data) = data_store();
    let summary = add_summary(&mut store);
    assert!(store.set_named_formula("Sales", -1, "=SUM(Data!$B$1:$B$3)"));
    assert!(store.set_named_formula("Second", -1, "=Data!$B$2"));
    assert!(store.set_named_formula("NextRow", -1, "=Data!$B2"));
    store.set_formula(summary, 0, 0, "=Sales", 0);
    store.set_formula(summary, 0, 1, "=Second", 0);
    store.set_formula(summary, 0, 2, "=NextRow", 0);

    store.add_rows(data, 0, 1);
    store.insert_cols(data, 0, 1);
    store.set_formula(summary, 1, 0, "=Sales", 0);
    store.set_formula(summary, 1, 1, "=Second", 0);
    store.set_formula(summary, 1, 2, "=NextRow", 0);
    store.recompute(summary);

    assert_eq!(
        store.named_formula_source("Second", -1).as_deref(),
        Some("=Data!$C$3")
    );
    for row in [0, 1] {
        assert_eq!(number(&store, summary, row, 0), 60.0);
        assert_eq!(number(&store, summary, row, 1), 20.0);
    }
    assert_eq!(number(&store, summary, 0, 2), 20.0);
    assert_eq!(number(&store, summary, 1, 2), 30.0);
}

/// Formulas written before and after the edit give the same result.
#[test]
fn names_follow_a_sheet_rename_and_removal() {
    let (mut store, data) = data_store();
    let summary = add_summary(&mut store);
    assert!(store.set_named_formula("Sales", -1, "=SUM(Data!$B$1:$B$3)"));
    assert!(store.set_named_formula("First", -1, "=Data!$B$1"));
    store.set_formula(summary, 0, 0, "=Sales", 0);
    store.set_formula(summary, 0, 1, "=First", 0);

    assert!(store.rename_sheet(data, "data", "Sales Data"));
    store.set_formula(summary, 1, 0, "=Sales", 0);
    store.set_formula(summary, 1, 1, "=First", 0);
    store.recompute(summary);
    for row in [0, 1] {
        assert_eq!(number(&store, summary, row, 0), 60.0);
        assert_eq!(number(&store, summary, row, 1), 10.0);
    }
    assert_eq!(
        store.formula_source(summary, 1, 0).as_deref(),
        Some("=Sales")
    );

    assert!(store.remove_sheet(data));
    store.set_formula(summary, 2, 0, "=Sales", 0);
    store.set_formula(summary, 2, 1, "=First", 0);
    store.recompute(summary);
    for row in 0..3 {
        assert_eq!(text(&store, summary, row, 0).as_deref(), Some("#REF!"));
        assert_eq!(text(&store, summary, row, 1).as_deref(), Some("#REF!"));
    }
}

/// `data_store` and a sheet `5 Day Roll` whose own names are `RollLiquids`
/// (7) and `Rate` (10); the workbook's `Rate` is 1, and `Doubled` is
/// `'5 Day Roll'!RollLiquids*2`. Data!D1:D5 read them through the sheet.
fn roll_store() -> (CellStore, u32, u32) {
    let (mut store, data) = data_store();
    let roll = store.add_sheet(6, 6);
    store.set_sheet_name(roll, "roll", "5 Day Roll");
    for (name, scope, source) in [
        ("RollLiquids", sheet_scope(roll), "=7"),
        ("Rate", sheet_scope(roll), "=10"),
        ("Rate", -1, "=1"),
        ("Doubled", -1, "='5 Day Roll'!RollLiquids*2"),
    ] {
        assert!(
            store.set_named_formula(name, scope, source),
            "{name} {source}"
        );
    }
    store.set_formula(data, 0, 3, "='5 Day Roll'!RollLiquids*2", 0);
    store.set_formula(data, 1, 3, "='5 Day Roll'!Rate+Rate", 0);
    store.set_formula(data, 2, 3, "=Data!Rate", 0);
    store.set_formula(data, 3, 3, "='5 Day Roll'!Missing", 0);
    store.set_formula(data, 4, 3, "=Doubled", 0);
    store.recompute(data);
    (store, data, roll)
}

/// `Sheet!Name` reads the name as a formula on that sheet does, its own
/// definition first, then the workbook's, as in Excel; also inside a name.
#[test]
fn sheet_qualified_names_read_that_sheets_definition() {
    let (mut store, data, roll) = roll_store();
    assert_eq!(number(&store, data, 0, 3), 14.0);
    assert_eq!(number(&store, data, 1, 3), 11.0);
    assert_eq!(
        number(&store, data, 2, 3),
        1.0,
        "Data has no Rate of its own"
    );
    assert_eq!(text(&store, data, 3, 3).as_deref(), Some("#NAME?"));
    assert_eq!(number(&store, data, 4, 3), 14.0);

    assert!(store.set_named_formula("Rate", sheet_scope(roll), "=20"));
    store.recompute(data);
    assert_eq!(number(&store, data, 1, 3), 21.0);
}

/// A sheet-qualified name follows a rename of its sheet, in a cell and in a
/// name, and is `#REF!` once the sheet is removed, as in Excel.
#[test]
fn sheet_qualified_names_follow_their_sheet() {
    let (mut store, data, roll) = roll_store();
    assert!(store.rename_sheet(roll, "roll", "Roll"));
    store.recompute(data);
    assert_eq!(number(&store, data, 0, 3), 14.0);
    assert_eq!(
        store.formula_source(data, 0, 3).as_deref(),
        Some("=Roll!RollLiquids*2")
    );
    assert_eq!(
        store.named_formula_source("Doubled", -1).as_deref(),
        Some("=Roll!RollLiquids*2")
    );

    assert!(store.remove_sheet(roll));
    store.recompute(data);
    assert_eq!(text(&store, data, 0, 3).as_deref(), Some("#REF!"));
    assert_eq!(
        store.formula_source(data, 1, 3).as_deref(),
        Some("=#REF!+Rate")
    );
}

#[test]
fn recursion_past_the_call_limit_is_a_num_error() {
    let (mut store, sheet) = data_store();
    assert!(store.set_named_formula("SumTo", -1, "=LAMBDA(n,IF(n=0,0,n+SumTo(n-1)))"));
    store.set_formula(sheet, 0, 3, "=SumTo(10)", 0);
    store.set_formula(sheet, 1, 3, "=SumTo(100000)", 0);
    store.set_formula(sheet, 2, 3, "=SumTo(100)", 0);
    store.recompute(sheet);

    assert_eq!(number(&store, sheet, 0, 3), 55.0);
    assert_eq!(text(&store, sheet, 1, 3).as_deref(), Some("#NUM!"));
    assert_eq!(number(&store, sheet, 2, 3), 5050.0);
}

/// `=SUM(Rate)*A1` in D1, `=Total*2` in D2, `=B1*2` in D3, `=Ratio+1` in D4
/// and `=Step` in D5, where `Total` is `=Rate*10`, `Step` is a LET whose own
/// variable is spelled `Rate`, and `Ratio` is not defined yet.
fn name_users() -> (CellStore, u32) {
    let (mut store, sheet) = data_store();
    assert!(
        store.set_named_range("Rate", -1, sheet, 0, 1, 0, 1),
        "Rate is B1"
    );
    assert!(
        store.set_named_formula("Total", -1, "=Rate*10"),
        "Total is set"
    );
    assert!(
        store.set_named_formula("Step", -1, "=LET(Rate,2,Rate+1)"),
        "Step is set"
    );
    store.set_formula(sheet, 0, 3, "=SUM(Rate)*A1", 0);
    store.set_formula(sheet, 1, 3, "=Total*2", 0);
    store.set_formula(sheet, 2, 3, "=B1*2", 0);
    store.set_formula(sheet, 3, 3, "=Ratio+1", 0);
    store.set_formula(sheet, 4, 3, "=Step", 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 10.0, "SUM(Rate)*A1");
    assert_eq!(number(&store, sheet, 1, 3), 200.0, "Total*2");
    assert_eq!(
        text(&store, sheet, 3, 3).as_deref(),
        Some("#NAME?"),
        "Ratio is not defined yet"
    );
    (store, sheet)
}

#[test]
fn a_name_change_binds_only_the_formulas_that_use_it() {
    let (mut store, sheet) = name_users();
    let unrelated = tree_address(&store, sheet, 2, 3);
    let waiting = tree_address(&store, sheet, 3, 3);
    let reader = first_operand_address(&store, sheet, 0, 3);
    let through_total = first_operand_address(&store, sheet, 1, 3);
    assert!(unrelated.is_some(), "B1*2 has a tree");
    assert!(
        reader.is_some() && through_total.is_some(),
        "SUM(Rate)*A1 and Total*2 have operands"
    );

    // Rate moves to B2; Total uses Rate, so `=Total*2` follows it too. Step's
    // LET reads its own `Rate`, so `=Step` is not bound again.
    let recalculated = evaluations(|| {
        assert!(
            store.set_named_range("Rate", -1, sheet, 1, 1, 1, 1),
            "Rate is B2"
        );
        store.recompute(sheet);
    });
    assert_eq!(recalculated, 2, "only SUM(Rate)*A1 and Total*2 recalculate");
    assert_eq!(number(&store, sheet, 0, 3), 20.0, "SUM(Rate)*A1 reads B2");
    assert_eq!(number(&store, sheet, 1, 3), 400.0, "Total*2 reads B2");
    assert_eq!(tree_address(&store, sheet, 2, 3), unrelated, "B1*2 is kept");
    assert_eq!(
        tree_address(&store, sheet, 3, 3),
        waiting,
        "Ratio+1 is kept"
    );
    // A formula holds a name's id, so its readers get new reads without
    // being parsed again.
    assert_eq!(first_operand_address(&store, sheet, 0, 3), reader);
    assert_eq!(first_operand_address(&store, sheet, 1, 3), through_total);

    store.set_number(sheet, 1, 1, 5.0, 0);
    store.recompute(sheet);
    assert_eq!(
        number(&store, sheet, 1, 3),
        100.0,
        "the new reads reach the graph"
    );
}

/// The first operand of the operator at the root of the formula at (`row`,
/// `column`), as an address that changes when the formula is parsed again.
fn first_operand_address(
    store: &CellStore,
    sheet: u32,
    row: u32,
    column: u32,
) -> Option<*const crate::calc::Ast> {
    let entry = store.sheets[SheetHandle::from_raw(sheet)]
        .formulas
        .get((row, column), &store.formula_slots)?;
    let crate::calc::Ast::Bin(_, left, _, _) = entry.ast.as_ref()? else {
        return None;
    };
    Some(std::ptr::from_ref(&**left))
}

/// A formula holds a named range's id, not a copy of the name or of its
/// range: it retains less than the same formula with the range written in
/// a call, whose reads are the same.
#[test]
fn a_name_use_retains_no_copy_of_the_name() {
    const FORMULAS: usize = 1_000;
    let retained = |formula: &dyn Fn(usize) -> String| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, FORMULAS);
        assert!(
            store.set_named_range("Rate", -1, sheet, 0, 2, 0, 2),
            "Rate is C1"
        );
        for row in 0..FORMULAS {
            store.set_formula(sheet, row, 1, &formula(row), 0);
        }
        store.recompute(sheet);
        assert_eq!(number(&store, sheet, FORMULAS - 1, 1), 0.0, "C1 is blank");
        retained_bytes(&store)
    };
    let named = retained(&|row| format!("=A{}*Rate", row + 1));
    let written = retained(&|row| format!("=A{}*SUM($C$1:$C$1)", row + 1));
    assert!(
        named < written,
        "a name use retains {named} bytes, the written range {written}"
    );
}

#[test]
fn a_name_defined_after_its_formulas_binds_them() {
    let (mut store, sheet) = name_users();
    assert!(
        store.set_named_formula("Ratio", -1, "=Total/2"),
        "Ratio is set"
    );
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 3, 3), 51.0, "Ratio+1");
    assert_eq!(
        store.formula_source(sheet, 3, 3).as_deref(),
        Some("=Ratio+1"),
        "the text stays as typed"
    );

    // Redefining a name that another name uses rebinds that name's users.
    assert!(
        store.set_named_formula("Total", -1, "=Rate*100"),
        "Total changes"
    );
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 1, 3), 2000.0, "Total*2");
    assert_eq!(number(&store, sheet, 3, 3), 501.0, "Ratio+1 through Total");

    assert!(store.remove_named_range("Ratio", -1), "Ratio is removed");
    store.recompute(sheet);
    assert_eq!(
        text(&store, sheet, 3, 3).as_deref(),
        Some("#NAME?"),
        "a removed name is unknown again"
    );
}

#[test]
fn a_sheets_own_name_binds_the_formulas_on_that_sheet() {
    let (mut store, sheet) = name_users();
    let other = store.add_sheet(2, 2);
    store.set_sheet_name(other, "other", "Other");
    store.set_formula(other, 0, 0, "=Rate*3", 0);
    store.recompute(other);
    assert_eq!(number(&store, other, 0, 0), 30.0, "the workbook's Rate");

    assert!(
        store.set_named_formula("Rate", sheet_scope(other), "=7"),
        "Other has its own Rate"
    );
    store.recompute(other);
    store.recompute(sheet);
    assert_eq!(number(&store, other, 0, 0), 21.0, "Other's own Rate");
    assert_eq!(
        number(&store, sheet, 0, 3),
        10.0,
        "Data keeps the workbook's"
    );
}

#[test]
fn a_name_over_a_table_follows_the_table() {
    let (mut store, sheet) = data_store();
    let table = |store: &mut CellStore, last_row: usize| {
        store.give_ids();
        store.set_table(
            "amounts",
            "Amounts",
            sheet,
            0,
            0,
            last_row,
            0,
            false,
            false,
            vec!["a".to_owned()],
            vec!["Amount".to_owned()],
            crate::MadeBy::ThisPerson,
        )
    };
    assert!(table(&mut store, 1), "Amounts is A1:A2");
    assert!(
        store.set_named_formula("Sum", -1, "=SUM(Amounts[Amount])"),
        "Sum is set"
    );
    store.set_formula(sheet, 0, 3, "=Sum*2", 0);
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 6.0, "Sum of A1:A2");

    assert!(table(&mut store, 2), "Amounts grows to A1:A3");
    store.recompute(sheet);
    assert_eq!(number(&store, sheet, 0, 3), 12.0, "Sum of A1:A3");
}

/// The bytes the store retains, as the formula gate reads them.
fn retained_bytes(store: &CellStore) -> f64 {
    store.memory_stats().last().copied().unwrap_or_default()
}

/// A name edit patches its users' reads in the dependency index, which keeps
/// some spare capacity that a rebuild would not. That growth comes with the
/// first edit and stays flat after it: 50 edits that move `Rate` back and
/// forth over the formulas that use it retain what the first one did. The
/// index rebuilds instead of patching past 256 changed formulas
/// ([`crate::graph::FormulaGraph::replace_entry`]), so 200 and 300 users take
/// each path.
#[test]
fn name_edits_retain_bounded_index_capacity() {
    const EDITS: usize = 50;
    const MEASURED_AFTER: [usize; 4] = [1, 2, 10, EDITS];

    for formulas in [200, 300] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, formulas);
        for row in 0..formulas {
            store.set_number(sheet, row, 0, 1.0, 0);
            store.set_formula(sheet, row, 1, &format!("=A{}*Rate", row + 1), 0);
        }
        store.set_number(sheet, 0, 2, 2.0, 0);
        store.set_number(sheet, 1, 2, 3.0, 0);
        store.recompute(sheet);

        let mut retained = Vec::new();
        for edit in 1..=EDITS {
            let row = edit % 2;
            assert!(
                store.set_named_range("Rate", -1, sheet, row, 2, row, 2),
                "Rate moves"
            );
            store.recompute(sheet);
            if MEASURED_AFTER.contains(&edit) {
                retained.push(retained_bytes(&store));
            }
        }
        assert_eq!(
            number(&store, sheet, formulas - 1, 1),
            2.0,
            "the last edit put Rate on C1"
        );
        assert!(
            retained.iter().all(|&bytes| bytes == retained[0]),
            "{formulas} formulas, retained bytes after edits {MEASURED_AFTER:?}: {retained:?}"
        );
    }
}
