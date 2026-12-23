//! Which sheet a reference means: a cell, a range, a 3-D reference and a name
//! follow their sheet alike when it is added, renamed or removed.

use super::*;

/// Each formula with its value once `Late` is there, where A1 is 5, A2 is 7, B1 is 5,
/// `Total` is 40, `Fn` doubles its argument and `Uses` is `=Late!Total+1`.
const THROUGH_LATE: [(&str, &str); 9] = [
    ("=Late!A1", "5"),
    ("=SUM(late!A1:A2)", "12"),
    ("=SUM(Data:Late!B1)", "6"),
    ("=Late!Total", "40"),
    ("=LATE!Total*2", "80"),
    ("='Late'!Fn(3)", "6"),
    ("=IFERROR(Late!Total,-1)", "40"),
    ("=IFERROR(Late!A1,-1)", "5"),
    ("=Uses", "41"),
];

/// A store with the sheets `Data` (B1 is 1) and `Plan` (A1 is 5, A2 is 7), and
/// the formulas of [`THROUGH_LATE`] in the first column of `Report`.
fn waiting_store(names: &[(&str, &str)]) -> (CellStore, [u32; 3]) {
    let mut store = CellStore::new();
    let sheets = ["Data", "Plan", "Report"].map(|name| {
        let sheet = store.add_sheet(3, 12);
        assert!(store.set_sheet_name(sheet, &name.to_lowercase(), name));
        sheet
    });
    let [data, plan, report] = sheets;
    store.set_number(data, 0, 1, 1.0, 0);
    fill_late(&mut store, plan);
    define(&mut store, names);

    for ((formula, _), row) in THROUGH_LATE.iter().zip(0..) {
        store.set_formula(report, row, 0, formula, 0);
    }
    store.recompute(report);
    (store, sheets)
}

fn fill_late(store: &mut CellStore, sheet: u32) {
    store.set_number(sheet, 0, 0, 5.0, 0);
    store.set_number(sheet, 1, 0, 7.0, 0);
    store.set_number(sheet, 0, 1, 5.0, 0);
}

fn define(store: &mut CellStore, names: &[(&str, &str)]) {
    for (name, formula) in names {
        assert!(store.set_named_formula(name, -1, formula), "{name}");
    }
}

const NAMES: [(&str, &str); 3] = [
    ("Total", "=40"),
    ("Fn", "=LAMBDA(x,x*2)"),
    ("Uses", "=Late!Total+1"),
];

fn assert_through_late(store: &CellStore, report: u32, when: &str) {
    for ((formula, expected), row) in THROUGH_LATE.iter().zip(0..) {
        assert_eq!(shown(store, report, row, 0), *expected, "{formula} {when}");
        assert_eq!(
            store.formula_source(report, row, 0).as_deref(),
            Some(*formula),
            "its text {when}"
        );
    }
}

#[test]
fn references_that_wait_for_a_sheet_find_it_when_it_is_added() {
    let (mut store, [_, _, report]) = waiting_store(&NAMES);
    for ((formula, _), row) in THROUGH_LATE.iter().zip(0..) {
        let missing = match *formula {
            "='Late'!Fn(3)" => "#VALUE!",
            protected if protected.contains("IFERROR") => "-1",
            _ => "#REF!",
        };
        assert_eq!(
            shown(&store, report, row, 0),
            missing,
            "{formula} without Late"
        );
    }

    let late = store.add_sheet(3, 12);
    fill_late(&mut store, late);
    assert!(store.set_sheet_name(late, "late", "Late"));
    store.recompute(report);

    for ((formula, expected), row) in THROUGH_LATE.iter().zip(0..) {
        // The span from `Data` to the new last sheet holds `Plan` too.
        if formula.contains(':') && formula.contains("Data") {
            assert_eq!(shown(&store, report, row, 0), "11", "{formula} with Late");
        } else {
            assert_eq!(
                shown(&store, report, row, 0),
                *expected,
                "{formula} with Late"
            );
        }
    }
}

#[test]
fn references_that_wait_for_a_sheet_find_one_that_gets_its_name() {
    let (mut store, [_, plan, report]) = waiting_store(&NAMES);
    assert!(store.rename_sheet(plan, "plan", "Late"));
    store.recompute(report);

    assert_through_late(&store, report, "after Plan is called Late");
}

/// The name can also be defined last.
#[test]
fn a_name_on_a_sheet_that_came_later_can_be_defined_later() {
    let (mut store, [_, plan, report]) = waiting_store(&[]);
    assert!(store.rename_sheet(plan, "plan", "Late"));
    store.recompute(report);
    assert_eq!(
        shown(&store, report, 3, 0),
        "#NAME?",
        "Late has no Total yet"
    );

    define(&mut store, &NAMES);
    store.recompute(report);
    assert_through_late(&store, report, "after the names are defined");
}

#[test]
fn every_reference_takes_the_new_name_of_its_sheet() {
    let mut store = CellStore::new();
    let sheets = ["Data", "Plan"].map(|name| {
        let sheet = store.add_sheet(3, 12);
        assert!(store.set_sheet_name(sheet, &name.to_lowercase(), name));
        sheet
    });
    define(
        &mut store,
        &[("Total", "=40"), ("Uses", "=plan!Total+Total")],
    );
    // `Nothing` and `Later` are defined nowhere.
    let formulas = [
        ("=Plan!A1", "='Q1 Plan'!A1"),
        ("=Plan!Total+Total", "='Q1 Plan'!Total+Total"),
        ("=plan!TOTAL", "='Q1 Plan'!TOTAL"),
        ("=Plan!Nothing", "='Q1 Plan'!Nothing"),
        ("=Plan!Later(2)", "='Q1 Plan'!Later(2)"),
        (
            "=IFERROR(plan!Nothing,plan!A1)",
            "=IFERROR('Q1 Plan'!Nothing,'Q1 Plan'!A1)",
        ),
    ];
    for ((formula, _), row) in formulas.iter().zip(0..) {
        store.set_formula(sheets[0], row, 0, formula, 0);
    }
    store.recompute(sheets[0]);

    assert!(store.rename_sheet(sheets[1], "plan", "Q1 Plan"));
    for ((formula, renamed), row) in formulas.iter().zip(0..) {
        assert_eq!(
            store.formula_source(sheets[0], row, 0).as_deref(),
            Some(*renamed),
            "{formula}"
        );
    }
    assert_eq!(
        store.named_formula_source("Uses", -1).as_deref(),
        Some("='Q1 Plan'!Total+Total")
    );
}

/// As in Excel, only undo brings a removed sheet's references back.
#[test]
fn references_to_a_removed_sheet_stay_ref_errors_when_its_name_returns() {
    let (mut store, [_, plan, report]) = waiting_store(&NAMES);
    assert!(store.rename_sheet(plan, "plan", "Late"));
    assert!(store.remove_sheet(plan));
    let late = store.add_sheet(3, 12);
    fill_late(&mut store, late);
    assert!(store.set_sheet_name(late, "late", "Late"));
    store.recompute(report);

    for ((formula, _), row) in THROUGH_LATE.iter().zip(0..) {
        // The span lost one of its sheets, and `Uses` names no sheet itself.
        if row == 2 || row == 8 {
            continue;
        }
        let source = store.formula_source(report, row, 0).unwrap_or_default();
        assert!(source.contains("#REF!"), "{formula} is {source}");
    }
    assert_eq!(
        store.named_formula_source("Uses", -1).as_deref(),
        Some("=#REF!+1")
    );
    assert_eq!(shown(&store, report, 8, 0), "#REF!");
}

/// The sheet is added before it has a name, so only the name can tell.
#[test]
fn indirect_finds_a_sheet_once_it_gets_its_name() {
    let mut store = CellStore::new();
    let data = store.add_sheet(3, 3);
    store.set_formula(data, 0, 0, "=INDIRECT(\"Late!A2\")", 0);
    store.recompute(data);
    assert_eq!(shown(&store, data, 0, 0), "#REF!");

    let late = store.add_sheet(3, 3);
    store.set_number(late, 1, 0, 7.0, 0);
    assert!(store.set_sheet_name(late, "late", "Late"));
    assert_eq!(shown(&store, data, 0, 0), "7");
}
