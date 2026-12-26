//! Formulas that are calculated before the module with a function's code has
//! loaded, as on the first page of a browser. A native build has every module,
//! so these tests take them away.

use super::*;
use crate::host::families::Module;
use crate::host::request_code_of;
use crate::host::set_resident_families;
use crate::host::take_pending_families;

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
        ("=IFERROR(SUM(MAP(A1:A2,LAMBDA(q,q*2))),\"none\")", "6"),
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

/// Functions of the first engine whose code is in a module, and their results.
const MOVED: &[(&str, &str)] = &[
    ("=ROUND(PV(0.01,12,-100),2)", "1125.51"),
    ("=ROUND(FV(0.01,12,-100),2)", "1268.25"),
    ("=ROUND(PMT(0.05/12,60,10000),2)", "-188.71"),
    ("=ROUND(NPV(0.1,A1:A4),2)", "11.03"),
    ("=ROUND(IRR({-10,4,8}),4)", "0.1165"),
    ("=ROUND(RATE(12,-100,1125.51),4)", "0.01"),
    ("=ROUND(IPMT(0.01,1,12,1000),2)", "-10"),
    ("=ROUND(PPMT(0.01,1,12,1000),2)", "-78.85"),
    ("=CLEAN(\"a\"&CHAR(7)&\"b\")", "ab"),
    ("=REPT(\"ab\",3)", "ababab"),
    ("=CODE(\"A\")", "65"),
    ("=UNICODE(\"é\")", "233"),
    ("=UNICHAR(233)", "é"),
    ("=PROPER(\"ada LOVELACE\")", "Ada Lovelace"),
    ("=NUMBERVALUE(\"1.234,5\",\",\",\".\")", "1234.5"),
    ("=WEEKNUM(DATE(2026,1,15))", "3"),
    ("=WORKDAY(DATE(2026,1,2),1)", "46027"),
    ("=NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,31))", "22"),
    ("=YEARFRAC(DATE(2026,1,1),DATE(2026,7,1))", "0.5"),
    ("=DAYS360(DATE(2026,1,1),DATE(2026,7,1))", "180"),
    ("=ROUND(DEGREES(PI()),0)", "180"),
    ("=ROMAN(9)", "IX"),
];

#[test]
fn a_formulas_code_is_asked_for_before_anything_calculates_it() {
    for &(formula, expected) in MOVED {
        let (mut store, sheet) = store_with_numbers();
        let _loader = Loader::with_nothing_loaded();

        request_code_of(formula);
        let requested = take_pending_families();
        assert_ne!(requested, 0, "{formula}");

        store.set_formula(sheet, 0, 2, formula, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 2), WAITING, "{formula}");
        assert_eq!(take_pending_families(), requested, "{formula}");

        set_resident_families(requested);
        store.recalculate_families(requested);
        assert_eq!(take_pending_families(), 0, "{formula}");
        assert_eq!(shown(&store, sheet, 0, 2), expected, "{formula}");
    }
}

/// Everyday formulas over ranges show their value at once; only the functions
/// that return lists, and conditions over arrays, load the array module.
#[test]
fn calculating_with_arrays_needs_no_module() {
    // A1:A4 holds 1, 2, 4 and 8.
    const AT_ONCE: &[(&str, &str)] = &[
        ("=SUMPRODUCT((A1:A4>1)*A1:A4)", "14"),
        ("=SUMPRODUCT(--(A1:A4>1),A1:A4)", "14"),
        ("=SUM((A1:A4>1)*A1:A4)", "14"),
        ("=MATCH(1,(A1:A4>1)*(A1:A4<8),0)", "2"),
        ("=LOOKUP(2,1/(A1:A4<>\"\"),A1:A4)", "8"),
        ("=SUM({1,2,3})", "6"),
        ("=SUM(COUNTIF(A1:A4,{1,2}))", "2"),
        ("=SUM(LARGE(A1:A4,{1,2}))", "12"),
        ("=SUM(LEN(A1:A4))", "4"),
        ("=A1:A4*2", "2"),
        ("=A1:A4", "1"),
        ("=SUM(ROW(A1:A4))", "10"),
        ("=SUM(INDEX(A1:B4,0,1))", "15"),
        ("=SUM(TAKE(A1:A4,2))", "3"),
    ];
    const LISTS: &[(&str, &str)] = &[
        ("=SUM(FILTER(A1:A4,A1:A4>1))", "14"),
        ("=SORT(A1:A4,,-1)", "8"),
        ("=ROWS(UNIQUE(A1:A4))", "4"),
        ("=SUM(SEQUENCE(4))", "10"),
        ("=SUM(TRANSPOSE(A1:A4))", "15"),
        ("=SUM(IF(A1:A4>1,A1:A4))", "14"),
    ];

    for &(formula, expected) in AT_ONCE {
        let (mut store, sheet) = store_with_numbers();
        let _loader = Loader::with_nothing_loaded();

        store.set_formula(sheet, 0, 2, formula, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 2), expected, "{formula}");
        assert_eq!(take_pending_families(), 0, "{formula}");
    }

    for &(formula, expected) in LISTS {
        let (mut store, sheet) = store_with_numbers();
        let mut loader = Loader::with_nothing_loaded();

        store.set_formula(sheet, 0, 2, formula, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 2), WAITING, "{formula}");

        while loader.load_requested(&mut store) {}
        assert_eq!(shown(&store, sheet, 0, 2), expected, "{formula}");
    }
}

/// Every order of `modules`.
fn orders(modules: &[Module]) -> Vec<Vec<Module>> {
    if modules.is_empty() {
        return vec![Vec::new()];
    }

    (0..modules.len())
        .flat_map(|first| {
            let mut rest = modules.to_vec();
            let module = rest.remove(first);

            orders(&rest).into_iter().map(move |mut order| {
                order.insert(0, module);
                order
            })
        })
        .collect()
}

#[test]
fn modules_can_arrive_in_every_order() {
    const FORMULAS: &[(&str, &str)] = &[
        ("=PROPER(\"ada\")", "Ada"),
        ("=WEEKNUM(DATE(2026,1,15))", "3"),
        ("=REPT(\"x\",WEEKNUM(DATE(2026,1,15)))", "xxx"),
        (
            "=ROMAN(WEEKNUM(DATE(2026,1,15)))&ROUND(PV(0.01,12,-100),2)",
            "III1125.51",
        ),
        ("=IFERROR(PROPER(ROMAN(9)),\"none\")", "Ix"),
    ];
    let modules = [Module::Finance, Module::Text, Module::Dates, Module::Math];

    for order in orders(&modules) {
        let (mut store, sheet) = store_with_numbers();
        let _loader = Loader::with_nothing_loaded();
        for (row, &(formula, _)) in FORMULAS.iter().enumerate() {
            store.set_formula(sheet, row, 2, formula, 0);
        }
        store.recompute(sheet);

        let mut loaded = 0;
        for module in &order {
            loaded |= module.bit();
            set_resident_families(loaded);
            store.recalculate_families(module.bit());

            for (row, &(formula, expected)) in FORMULAS.iter().enumerate() {
                let value = shown(&store, sheet, row, 2);
                assert!(
                    value == expected || value == WAITING,
                    "{formula} shows {value} after {module:?} in {order:?}"
                );
            }
        }

        for (row, &(formula, expected)) in FORMULAS.iter().enumerate() {
            assert_eq!(
                shown(&store, sheet, row, 2),
                expected,
                "{formula} in {order:?}"
            );
        }
    }
}

#[test]
fn every_function_of_a_formula_is_asked_for() {
    let _loader = Loader::with_nothing_loaded();

    request_code_of("=IF(A1>0,PROPER(\"a\"),SUM(1,PMT(1,1,1)))");
    let both = take_pending_families();
    request_code_of("=PROPER(\"a\")");
    let text = take_pending_families();
    request_code_of("=PMT(1,1,1)");
    assert_eq!(both, text | take_pending_families());

    request_code_of("=SUM(A1:A4)");
    request_code_of("=PROPER(");
    assert_eq!(take_pending_families(), 0);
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

/// A file can hold `#GETTING_DATA` as a value. Excel 16.0.20625 treats it as
/// any other error, also when another formula passes it on.
#[test]
fn a_getting_data_value_from_a_file_makes_no_formula_wait() {
    const CASES: &[(&str, &str)] = &[
        ("=IFERROR(A1,\"x\")", "x"),
        ("=IFERROR(B1,\"x\")", "x"),
        ("=IFERROR(C1,\"x\")", "x"),
        ("=COUNTIF(B1,1)", "0"),
        ("=ISERROR(B1)", "TRUE"),
        ("=ERROR.TYPE(B1)", "8"),
        ("=ISNA(B1)", "FALSE"),
        ("=IFNA(B1,\"x\")", "#GETTING_DATA"),
        ("=SUM(A1:B1)", "#GETTING_DATA"),
        ("=AGGREGATE(9,6,A1:B1)", "0"),
        ("=B1&\"\"", "#GETTING_DATA"),
        ("=TYPE(B1)", "16"),
    ];
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, CASES.len());
    let slot = u32::try_from(FormulaError::GettingData.slot()).expect("a small number");

    assert!(store.set_error(sheet, 0, 0, slot, 0));
    store.set_formula(sheet, 0, 1, "=A1", 0);
    store.set_formula(sheet, 0, 2, "=B1+1", 0);
    assert_formulas(&mut store, sheet, 3, CASES);

    // It paints as text: a loading bar would never end.
    let window = decode_window(store.get_window(sheet, 0, 1, &[0, 1, 2]));
    assert_eq!(window.kinds, [KIND_ERROR; 3]);
}

/// The first page is loaded, A5001 is on another one.
#[test]
fn a_formula_waits_for_a_cell_that_is_not_loaded_whatever_it_returns_without_it() {
    const CASES: &[(&str, &str)] = &[
        ("=IFERROR(A5001,0)", "41"),
        ("=IFERROR(SUM(A5001:A5002),0)", "83"),
        ("=IFERROR(SUMSQ(A5001:A5002),0)", "3445"),
        ("=COUNT(A5001:A5002)", "2"),
        ("=AGGREGATE(9,6,A5001:A5002)", "83"),
        ("=IF(ISERROR(A5001),\"none\",\"value\")", "value"),
        ("=IFERROR(SUM(+A5001:A5002),0)", "83"),
    ];
    for &(formula, expected) in CASES {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(2, 6000, 4096, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
        store.set_formula(sheet, 0, 1, formula, 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 1), WAITING, "{formula}");

        store.begin_page_load();
        write_number_column(&mut store, sheet, 0, 5000, &[41.0, 42.0]);
        store.commit_sources();
        assert_eq!(shown(&store, sheet, 0, 1), expected, "{formula}");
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
    // The formula of A1; B1 is `=A1+1` and C1 `=A1+10`. ERFC(0) is 1.
    const LOOPS: &[&str] = &[
        "=IFERROR(ERFC(0),50)+A1*0",
        "=ERFC(0)+B1*0",
        // A loop that only the calculation finds.
        "=IFERROR(ERFC(0),50)+OFFSET(B1,0,0)*0",
    ];

    for &formula in LOOPS {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 2);
        assert!(store.set_iterative_calculation(true, 100, 0.001));
        let mut loader = Loader::with_nothing_loaded();

        store.set_formula(sheet, 0, 0, formula, 0);
        store.set_formula(sheet, 0, 1, "=A1+1", 0);
        store.set_formula(sheet, 0, 2, "=A1+10", 0);
        store.recompute(sheet);
        assert_eq!(shown(&store, sheet, 0, 0), WAITING, "{formula}");

        while loader.load_requested(&mut store) {}
        let values = [0, 1, 2].map(|column| shown(&store, sheet, 0, column));
        assert_eq!(values, ["1", "2", "11"], "{formula}");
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
