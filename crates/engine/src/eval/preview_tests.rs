//! Result previews: values, refusals, limits, and a store left as it was.

use super::preview::{FormulaPreview, FormulaPreviewKind, FormulaPreviewStatus, TrialValue};
use crate::convert::f64_from_usize;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tests::support::{evaluations, write_number_column};

fn preview(store: &CellStore, sheet: u32, source: &str) -> FormulaPreview {
    store.preview_formula(SheetHandle::from_raw(sheet), 4, 2, source)
}

fn number(preview: &FormulaPreview) -> f64 {
    assert_eq!(preview.status(), FormulaPreviewStatus::Value);
    assert_eq!(preview.kind(), FormulaPreviewKind::Number);
    preview.number()
}

/// A1:A3 hold 1, 2, 3; B1 holds `=SUM(A1:A3)`.
fn small_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 20);
    for row in 0..3 {
        store.set_number(sheet, row, 0, f64_from_usize(row + 1), 0);
    }
    store.set_formula(sheet, 0, 1, "=SUM(A1:A3)", 0);
    store.commit_sources();
    (store, sheet)
}

#[test]
fn values_errors_text_and_the_editing_position() {
    let (store, sheet) = small_store();
    assert_eq!(number(&preview(&store, sheet, "=SUM(A1:A3)*2")), 12.0);
    // ROW() and COLUMN() read the cell being edited, row 5 and column C.
    assert_eq!(number(&preview(&store, sheet, "=ROW()*10+COLUMN()")), 53.0);
    // A relative reference is relative to that cell too.
    assert_eq!(number(&preview(&store, sheet, "=OFFSET(A1,1,0)")), 2.0);
    assert_eq!(number(&preview(&store, sheet, "=INDIRECT(\"A3\")")), 3.0);

    let text = preview(&store, sheet, "=\"n=\"&B1");
    assert_eq!(text.kind(), FormulaPreviewKind::Text);
    assert_eq!(text.text(), Some("n=6"));

    let error = preview(&store, sheet, "=1/0");
    assert_eq!(error.kind(), FormulaPreviewKind::Error);
    assert_eq!(error.text(), Some("#DIV/0!"));

    assert_eq!(
        preview(&store, sheet, "=SUM(").status(),
        FormulaPreviewStatus::Syntax
    );
}

#[test]
fn an_array_reports_its_shape_and_first_value() {
    let (store, sheet) = small_store();
    let array = preview(&store, sheet, "=SEQUENCE(3,2,7)");
    assert_eq!(array.status(), FormulaPreviewStatus::Array);
    assert_eq!((array.rows(), array.columns()), (3, 2));
    assert_eq!(array.number(), 7.0);

    let range = preview(&store, sheet, "=A2:A3");
    assert_eq!(range.status(), FormulaPreviewStatus::Array);
    assert_eq!((range.rows(), range.columns(), range.number()), (2, 1, 2.0));
}

#[test]
fn referenced_formulas_give_their_stored_results_without_recalculating() {
    let (mut store, sheet) = small_store();
    // A changed input that has not been recalculated yet: B1 still holds 6.
    store.set_number(sheet, 0, 0, 100.0, 0);
    assert_eq!(number(&preview(&store, sheet, "=B1")), 6.0);
    // The input itself reads its new value.
    assert_eq!(number(&preview(&store, sheet, "=A1")), 100.0);
}

#[test]
fn a_preview_leaves_pending_edits_and_the_enclosing_reads_alone() {
    let (mut store, sheet) = small_store();
    store.set_number(sheet, 1, 0, 50.0, 0);
    let before = store.export_memory_state();

    // A nested preview must not add its dynamic references to the enclosing
    // formula's runtime dependency recording.
    let enclosing = super::reference::start_runtime_reads();
    assert_eq!(
        number(&preview(&store, sheet, r#"=SUM(INDIRECT("A1:A3"))"#)),
        54.0
    );
    let reads = super::reference::finish_runtime_reads(enclosing);
    assert!(reads.ranges.is_empty());
    assert_eq!(store.export_memory_state(), before);
    // The pending edit still recalculates as it would have.
    store.commit_sources();
    assert_eq!(store.get_cell(sheet, 0, 1).num(), 54.0);
}

#[test]
fn functions_that_change_state_are_refused_before_anything_runs() {
    let (store, sheet) = small_store();
    for source in [
        "=RAND()",
        "=RANDBETWEEN(1,6)",
        // An unchosen branch is refused too: the walk does not evaluate.
        "=IF(TRUE,1,RAND())",
        "=IFERROR(1,RANDBETWEEN(1,2))",
    ] {
        assert_eq!(
            preview(&store, sheet, source).status(),
            FormulaPreviewStatus::UnsafeFunction,
            "{source}"
        );
    }
}

#[test]
fn a_defined_name_that_draws_a_random_number_is_refused() {
    let (mut store, sheet) = small_store();
    assert!(store.set_named_formula("Dice", -1, "=RANDBETWEEN(1,6)"));
    assert!(store.set_named_formula("Safe", -1, "=$A$1+1"));
    assert_eq!(
        preview(&store, sheet, "=Safe+Dice").status(),
        FormulaPreviewStatus::UnsafeFunction
    );
    assert_eq!(number(&preview(&store, sheet, "=Safe*Safe")), 4.0);
}

#[test]
fn a_cell_that_is_not_loaded_makes_the_preview_wait() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, 8, 4, 0, 0);
    store.begin_page_load();
    write_number_column(&mut store, sheet, 0, 0, &[1.0, 2.0, 3.0, 4.0]);
    store.commit_sources();

    assert_eq!(number(&preview(&store, sheet, "=SUM(A1:A4)")), 10.0);
    assert_eq!(
        preview(&store, sheet, "=SUM(A1:A8)").status(),
        FormulaPreviewStatus::Loading
    );
}

#[test]
fn typed_range_reads_reach_a_million_cells_and_no_further() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1_000_001);
    write_number_column(&mut store, sheet, 0, 0, &vec![1.0; 1_000_001]);
    store.commit_sources();

    assert_eq!(
        number(&preview(&store, sheet, "=SUM(A1:A1000000)")),
        1_000_000.0
    );
    // The scans of one formula share one budget.
    for source in [
        "=SUM(A1:A600000)+SUM(A2:A600001)",
        "=SUM(A1:A600000,A2:A600001)",
        "=COUNT(A1:A600000)+COUNTIF(A2:A600001,1)",
    ] {
        assert_eq!(
            preview(&store, sheet, source).status(),
            FormulaPreviewStatus::CostLimit,
            "{source}"
        );
    }
}

/// CORREL reads two literal columns pair by pair, and leaves a range with a
/// formula cell to the general reader. The read is charged once: 600,000
/// typed cells fit the budget, twice that would not.
#[test]
fn a_paired_read_that_falls_back_is_charged_once() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 300_000);
    let numbers: Vec<f64> = (0..300_000).map(f64::from).collect();
    write_number_column(&mut store, sheet, 0, 0, &numbers);
    write_number_column(&mut store, sheet, 1, 0, &numbers);
    store.set_formula(sheet, 0, 1, "=0", 0);
    store.commit_sources();

    let correlation = number(&preview(&store, sheet, "=CORREL(A1:A300000,B1:B300000)"));
    assert!(correlation > 0.999_999, "{correlation}");
}

/// Kind entries the typed scans of one preview of `source` read.
fn kinds_scanned(store: &CellStore, sheet: u32, source: &str) -> (FormulaPreviewStatus, usize) {
    let scanned = &super::preview_limits::KINDS_SCANNED;
    scanned.with(|count| count.set(0));
    let status = preview(store, sheet, source).status();
    (status, scanned.with(std::cell::Cell::get))
}

#[test]
fn a_refused_preview_scans_no_more_cells() {
    use super::preview_limits::PREVIEW_TYPED_CELLS;

    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, PREVIEW_TYPED_CELLS);
    write_number_column(&mut store, sheet, 0, 0, &vec![1.0; PREVIEW_TYPED_CELLS]);
    store.commit_sources();

    // The first whole-column read spends the typed budget; IFERROR catches
    // each later refusal, and none of them scans the column again.
    let caught = "IFERROR(SUM(A:A),0)";
    let source = format!("=SUM({caught},{caught},{caught})");
    assert_eq!(
        kinds_scanned(&store, sheet, &source),
        (FormulaPreviewStatus::CostLimit, PREVIEW_TYPED_CELLS)
    );
    // A read after a refusal elsewhere scans nothing either.
    assert_eq!(
        kinds_scanned(
            &store,
            sheet,
            "=IFERROR(ROWS(SEQUENCE(20000)),0)+SUM(A1:A10)"
        ),
        (FormulaPreviewStatus::CostLimit, 0)
    );
}

#[test]
fn cell_by_cell_reads_and_arrays_have_smaller_limits() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 60_001);
    write_number_column(&mut store, sheet, 0, 0, &vec![1.0; 60_001]);
    store.commit_sources();

    // Copying a range into an array reads each cell; 50,000 at most.
    assert_eq!(
        preview(&store, sheet, "=ROWS(A1:A60000*1)").status(),
        FormulaPreviewStatus::CostLimit
    );
    // An array holds 10,000 cells at most, even when IFERROR catches the
    // refusal: no partial answer is shown.
    assert_eq!(
        preview(&store, sheet, "=SEQUENCE(10001)").status(),
        FormulaPreviewStatus::CostLimit
    );
    assert_eq!(
        preview(&store, sheet, "=IFERROR(ROWS(SEQUENCE(20000)),0)").status(),
        FormulaPreviewStatus::CostLimit
    );
    assert_eq!(
        number(&preview(&store, sheet, "=ROWS(SEQUENCE(10000))")),
        10_000.0
    );
    #[cfg(feature = "analysis")]
    {
        // SUMSQ scans numeric payloads directly, but evaluates logical cells
        // individually; these must use the smaller read budget.
        for row in 0..50_001 {
            store.set_bool(sheet, row, 0, true, 0);
        }
        store.commit_sources();
        assert_eq!(
            preview(&store, sheet, "=SUMSQ(A1:A50001)").status(),
            FormulaPreviewStatus::CostLimit
        );
    }
    // Ordinary evaluation keeps its own, larger limits.
    store.set_formula(sheet, 0, 1, "=ROWS(SEQUENCE(20000))", 0);
    store.commit_sources();
    assert_eq!(store.get_cell(sheet, 0, 1).num(), 20_000.0);
}

#[test]
fn text_output_has_a_limit() {
    let (mut store, sheet) = small_store();
    store.set_string(sheet, 0, 0, &"x".repeat(1_048_577), 0);
    store.commit_sources();
    for source in ["=A1", "=LEN(UPPER(A1))", "=LEN(CLEAN(A1))"] {
        assert_eq!(
            preview(&store, sheet, source).status(),
            FormulaPreviewStatus::CostLimit,
            "{source}"
        );
    }
    assert_eq!(
        preview(&store, sheet, "=LEN(REPT(\"ab\",600000))").status(),
        FormulaPreviewStatus::CostLimit
    );
    assert_eq!(
        number(&preview(&store, sheet, "=LEN(REPT(\"ab\",1000))")),
        2_000.0
    );
}

#[test]
fn long_sources_are_not_previewed() {
    let (store, sheet) = small_store();
    let long = format!("={}", "1+".repeat(4_100) + "1");
    assert_eq!(
        preview(&store, sheet, &long).status(),
        FormulaPreviewStatus::CostLimit
    );
}

/// A store with spills, lookups, criteria, a defined name and settled results.
fn settled_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 20);
    for row in 0..3 {
        store.set_number(sheet, row, 0, f64_from_usize(row + 1), 0);
    }
    store.set_formula(sheet, 0, 1, "=SEQUENCE(3)", 0);
    store.set_formula(sheet, 0, 2, "=XLOOKUP(2,A1:A3,B1:B3)", 0);
    store.set_formula(sheet, 1, 2, "=COUNTIF(A1:A3,\">1\")", 0);
    store.set_formula(sheet, 2, 2, "=SUM(B1#)", 0);
    store.set_string(sheet, 3, 0, "text", 0);
    assert!(store.set_named_formula("Base", -1, "=$A$1+1"));
    store.commit_sources();
    (store, sheet)
}

#[test]
fn previews_leave_values_spills_dirty_state_strings_and_dependencies_unchanged() {
    let (mut previewed, sheet) = settled_store();
    let (mut untouched, _) = settled_store();
    let before = previewed.export_memory_state();
    let strings = previewed.strings.len();

    let mut sources = vec![
        (
            "=INDIRECT(\"E5\")+INDIRECT(\"A2\")",
            FormulaPreviewStatus::Value,
        ),
        ("=OFFSET(A1,2,0)", FormulaPreviewStatus::Value),
        ("=SUM(B1#)*2", FormulaPreviewStatus::Value),
        ("=XLOOKUP(3,A1:A3,B1:B3)", FormulaPreviewStatus::Value),
        ("=COUNTIF(A1:A4,\"new text\")", FormulaPreviewStatus::Value),
        ("=Base*2&\"other text\"", FormulaPreviewStatus::Value),
        ("=LET(x,A1:A3,SUM(x*2))", FormulaPreviewStatus::Value),
        ("=TODAY()+NOW()*0", FormulaPreviewStatus::Value),
        ("=OFFSET(A1,0,0,3,1)", FormulaPreviewStatus::Array),
        ("=SEQUENCE(2,2)", FormulaPreviewStatus::Array),
        ("=SEQUENCE(20000)", FormulaPreviewStatus::CostLimit),
        ("=A1+RAND()", FormulaPreviewStatus::UnsafeFunction),
    ];
    if cfg!(feature = "analysis") {
        sources.push(("=LAMBDA(x,x*2)(A1)", FormulaPreviewStatus::Value));
        sources.push(("=MAP(A1:A3,LAMBDA(v,v&\"!\"))", FormulaPreviewStatus::Array));
    }
    for (source, status) in sources {
        assert_eq!(
            preview(&previewed, sheet, source).status(),
            status,
            "{source}"
        );
    }

    // Cells, formula results, spills, dirty sets, the string pool and the
    // random state are all in the exported state.
    assert_eq!(previewed.export_memory_state(), before);
    assert_eq!(previewed.strings.len(), strings);

    // The same edits recalculate the same formulas in a store that was never
    // previewed: no preview read registered a dependency.
    for (row, column, value) in [(4, 4, 5.0), (1, 0, 10.0), (0, 0, 7.0)] {
        previewed.set_number(sheet, row, column, value, 0);
        untouched.set_number(sheet, row, column, value, 0);
        let previewed_runs = evaluations(|| previewed.recompute(sheet));
        let untouched_runs = evaluations(|| untouched.recompute(sheet));
        assert_eq!(previewed_runs, untouched_runs, "edit at {row},{column}");
        assert_eq!(
            previewed.export_memory_state(),
            untouched.export_memory_state()
        );
    }
}

#[cfg(feature = "analysis")]
mod full_engine {
    use std::rc::Rc;

    use super::{number, preview, small_store};
    use crate::eval::custom::CustomFunction;
    use crate::eval::preview::FormulaPreviewStatus;
    use crate::types::Value;

    #[test]
    fn lambdas_preview_within_the_call_budget() {
        let (store, sheet) = small_store();
        assert_eq!(number(&preview(&store, sheet, "=LAMBDA(x,x+1)(2)")), 3.0);
        assert_eq!(
            number(&preview(&store, sheet, "=REDUCE(0,A1:A3,LAMBDA(a,b,a+b))")),
            6.0
        );
        // 60,000 calls over arrays of at most 600 cells: past the preview's
        // 50,000 calls, well within the normal limits.
        let calls = "=SUM(MAP(SEQUENCE(100),LAMBDA(x,REDUCE(0,SEQUENCE(600),LAMBDA(a,b,a+b)))))";
        assert_eq!(
            preview(&store, sheet, calls).status(),
            FormulaPreviewStatus::CostLimit
        );
        assert_eq!(
            number(&preview(
                &store,
                sheet,
                "=SUM(MAP(SEQUENCE(10),LAMBDA(x,REDUCE(0,SEQUENCE(600),LAMBDA(a,b,a+b)))))"
            )),
            1_803_000.0
        );
        assert_eq!(
            preview(&store, sheet, "=MAP(A1:A3,LAMBDA(x,x*RAND()))").status(),
            FormulaPreviewStatus::UnsafeFunction
        );
    }

    #[test]
    fn a_host_function_is_refused_and_never_called() {
        let (mut store, sheet) = small_store();
        let calls = Rc::new(std::cell::Cell::new(0));
        let counted = Rc::clone(&calls);
        assert!(store.insert_custom_function(
            "HOSTVALUE",
            CustomFunction {
                implementation: Rc::new(move |_, _| {
                    counted.set(counted.get() + 1);
                    Value::Number(1.0)
                }),
                volatile: false,
            },
        ));
        assert_eq!(
            preview(&store, sheet, "=IF(FALSE,HOSTVALUE(),2)").status(),
            FormulaPreviewStatus::UnsafeFunction
        );
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn a_trial_value_is_what_formulas_read_in_its_cell_and_the_cell_keeps_its_content() {
    let (mut store, sheet) = small_store();
    let before = store.export_memory_state();
    // A2 holds 2. Data validation's "no duplicates" rule, tried with 1 in A2.
    let trial = |store: &mut CellStore, source: &str, value: TrialValue<'_>| {
        store.preview_formula_with((SheetHandle::from_raw(sheet), 1, 0), source, value)
    };
    let count = "=COUNTIF($A$1:$A$3,A2)";
    assert_eq!(
        number(&trial(&mut store, count, TrialValue::Number(1.0))),
        2.0
    );
    assert_eq!(
        number(&trial(&mut store, count, TrialValue::Number(7.0))),
        1.0
    );
    // B1's SUM keeps its stored result: nothing recalculates.
    assert_eq!(
        number(&trial(&mut store, "=B1+A2", TrialValue::Number(10.0))),
        16.0
    );
    assert_eq!(
        number(&trial(&mut store, "=ISBLANK(A2)+0", TrialValue::Blank)),
        1.0
    );
    assert_eq!(store.export_memory_state(), before);
    assert_eq!(store.get_cell(sheet, 1, 0).num(), 2.0);

    // A trial in a formula cell leaves the formula and its result in place.
    assert_eq!(
        number(&trial_at_formula(
            &mut store,
            sheet,
            TrialValue::Text("abc")
        )),
        3.0
    );
    assert_eq!(store.get_cell(sheet, 0, 1).num(), 6.0);
}

fn trial_at_formula(store: &mut CellStore, sheet: u32, value: TrialValue<'_>) -> FormulaPreview {
    store.preview_formula_with((SheetHandle::from_raw(sheet), 0, 1), "=LEN(B1)", value)
}
