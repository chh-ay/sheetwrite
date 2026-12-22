//! Formulas that are calculated before the module with a function's code has
//! loaded, as on the first page of a browser. A native build has every module,
//! so these tests take them away.

use super::*;

const WAITING: &str = "#GETTING_DATA";

/// The loader's part: which modules it has loaded so far.
struct Loader {
    loaded: u32,
}

impl Loader {
    fn with_nothing_loaded() -> Self {
        // Everything loaded also forgets what an earlier test asked for.
        set_resident_families(u32::MAX);
        set_resident_families(0);

        Self { loaded: 0 }
    }

    /// Loads what the engine asked for, once. Returns whether it asked.
    fn load_requested(&mut self, store: &mut CellStore) -> bool {
        let requested = take_pending_families();
        self.loaded |= requested;
        set_resident_families(self.loaded);

        if requested != 0 {
            store.recalculate_families(requested);
        }

        requested != 0
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        set_resident_families(u32::MAX);
    }
}

/// A1:A4 hold 1, 2, 4 and 8.
fn store_with_numbers() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 8);
    write_cells(&mut store, sheet, &[&["1"], &["2"], &["4"], &["8"]]);

    (store, sheet)
}

#[test]
fn a_formula_waits_for_its_modules_whatever_it_returns_without_them() {
    // The values are Microsoft's definitions worked out by hand: QUARTILE.EXC
    // of 1, 2, 4 and 8 is 1.25, its first quarter between 1 and 2.
    const CASES: &[(&str, &str)] = &[
        ("=ERFC(0)", "1"),
        ("=IFERROR(ERFC(0),\"none\")", "1"),
        ("=IF(ISERROR(ERFC(0)),\"none\",\"value\")", "value"),
        // AGGREGATE's own module first, then the one that function 19 needs.
        ("=AGGREGATE(19,4,A1:A4,1)", "1.25"),
        ("=IFERROR(AGGREGATE(19,4,A1:A4,1),\"none\")", "1.25"),
        // A LAMBDA called where it is written has no name to be found by.
        ("=LAMBDA(q,q*{1;2})(3)", "3"),
        ("=IFERROR(SUM(LAMBDA(q,q*{1;2})(3)),\"none\")", "9"),
        ("=Waits+1", "2"),
    ];

    for &(formula, expected) in CASES {
        let (mut store, sheet) = store_with_numbers();
        assert!(store.set_named_formula("Waits", -1, "=IFERROR(ERFC(0),50)"));
        let mut loader = Loader::with_nothing_loaded();

        store.set_formula(sheet, 0, 2, formula, 0);
        store.set_formula(sheet, 0, 4, "=IFERROR(C1&\"!\",\"none\")", 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 2), WAITING, "{formula}");
        assert_eq!(shown(&store, sheet, 0, 4), WAITING, "reader of {formula}");

        while loader.load_requested(&mut store) {}
        assert_eq!(shown(&store, sheet, 0, 2), expected, "{formula}");
        assert_eq!(
            shown(&store, sheet, 0, 4),
            format!("{expected}!"),
            "reader of {formula}"
        );
    }
}

#[test]
fn a_formula_that_needs_no_missing_module_does_not_wait() {
    const CASES: &[(&str, &str)] = &[
        ("=IF(TRUE,1,ERFC(0))", "1"),
        ("=IFERROR(#GETTING_DATA,\"none\")", "none"),
        ("=SUM(A1:A4)", "15"),
    ];
    let (mut store, sheet) = store_with_numbers();
    let _loader = Loader::with_nothing_loaded();

    for &(formula, expected) in CASES {
        // One that waits comes first: it must not make the next one wait.
        store.set_formula(sheet, 0, 1, "=ERFC(0)", 0);
        store.set_formula(sheet, 0, 2, formula, 0);
        store.recompute(sheet);

        assert_eq!(shown(&store, sheet, 0, 1), WAITING);
        assert_eq!(shown(&store, sheet, 0, 2), expected, "{formula}");
    }
}

#[test]
fn a_waiting_formula_does_not_hold_up_one_it_reads() {
    let (mut store, sheet) = store_with_numbers();
    let mut loader = Loader::with_nothing_loaded();

    // OFFSET calculates D1 in the middle of C1, which waits already.
    store.set_formula(sheet, 0, 2, "=IFERROR(ERFC(0),50)+OFFSET(D1,0,0)", 0);
    store.set_formula(sheet, 0, 3, "=SUM(A1:A4)", 0);
    store.recompute(sheet);
    assert_eq!(shown(&store, sheet, 0, 2), WAITING);
    assert_eq!(shown(&store, sheet, 0, 3), "15");

    while loader.load_requested(&mut store) {}
    assert_eq!(shown(&store, sheet, 0, 2), "16");
}

#[test]
fn a_loop_that_waited_calculates_once_its_module_has_loaded() {
    // Column A and B hold the loop. ERFC(0) is 1.
    const LOOPS: &[(&str, &str, &str, &str)] = &[
        ("=IFERROR(ERFC(0),50)+A1*0", "=A1+1", "1", "2"),
        ("=ERFC(0)+B1*0", "=A1+1", "1", "2"),
        // A loop that only the calculation finds.
        ("=IFERROR(ERFC(0),50)+OFFSET(B1,0,0)*0", "=A1+1", "1", "2"),
    ];

    for &(first, second, first_value, second_value) in LOOPS {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 2);
        assert!(store.set_iterative_calculation(true, 100, 0.001));
        let mut loader = Loader::with_nothing_loaded();

        store.set_formula(sheet, 0, 0, first, 0);
        store.set_formula(sheet, 0, 1, second, 0);
        store.set_formula(sheet, 0, 2, "=A1+10", 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 0), WAITING, "{first}");

        while loader.load_requested(&mut store) {}
        assert_eq!(shown(&store, sheet, 0, 0), first_value, "{first}");
        assert_eq!(shown(&store, sheet, 0, 1), second_value, "{first}");
        assert_eq!(shown(&store, sheet, 0, 2), "11", "reader of {first}");
    }
}

#[test]
fn a_formula_edited_before_its_module_arrives_is_not_calculated_again() {
    let (mut store, sheet) = store_with_numbers();
    let mut loader = Loader::with_nothing_loaded();

    store.set_formula(sheet, 0, 2, "=ERFC(0)", 0);
    store.recompute(sheet);
    store.set_formula(sheet, 0, 2, "=SUM(A1:A4)", 0);
    store.recompute(sheet);

    let calculated = evaluations(|| {
        assert!(loader.load_requested(&mut store));
    });
    assert_eq!(calculated, 0);
    assert_eq!(shown(&store, sheet, 0, 2), "15");
}

#[test]
fn a_formula_asks_again_after_its_module_failed_to_load() {
    let (mut store, sheet) = store_with_numbers();
    let mut loader = Loader::with_nothing_loaded();

    store.set_formula(sheet, 0, 2, "=IFERROR(ERFC(A1-1),\"none\")", 0);
    store.recompute(sheet);

    let failed = take_pending_families();
    assert_ne!(failed, 0);
    assert_eq!(shown(&store, sheet, 0, 2), WAITING);

    store.set_number(sheet, 0, 0, 1.0, 0);
    store.recompute(sheet);
    assert!(loader.load_requested(&mut store));
    assert_eq!(shown(&store, sheet, 0, 2), "1");
}

#[test]
fn a_conditional_rule_does_not_match_until_its_module_has_loaded() {
    let (mut store, sheet) = store_with_numbers();
    let mut loader = Loader::with_nothing_loaded();

    // True for 1 and 2 only; without the module it would be true everywhere.
    store.set_conditional_rules(
        sheet,
        &[6],
        &[0, 0, 3, 0],
        &[0.0],
        vec!["=IFERROR(BITAND(A1,3)>0,TRUE)".to_owned()],
        &[0],
        &[],
        Vec::new(),
        &[],
    );

    let matches = |shown_store: &CellStore| {
        decode_window(shown_store.get_window(sheet, 0, 4, &[0])).cond_matches
    };

    assert_eq!(matches(&store), [0, 0, 0, 0]);
    assert!(loader.load_requested(&mut store));
    assert_eq!(matches(&store), [1, 1, 0, 0]);
}
