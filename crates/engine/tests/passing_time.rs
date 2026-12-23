//! What TODAY and NOW give while time passes. This test binary has a clock of its
//! own, which is a day further each time someone reads it.

use std::sync::atomic::{AtomicU32, Ordering};

use sheetwrite_engine::{CellStore, ChosenClock, Clock};

const DAY_IN_MILLISECONDS: f64 = 86_400_000.0;
const FORMULA_KIND: u8 = 6;

static DAYS: AtomicU32 = AtomicU32::new(0);
static PASSING_TIME: Clock = Clock::new(|| {
    let days = DAYS.fetch_add(1, Ordering::Relaxed);
    f64::from(days) * DAY_IN_MILLISECONDS
});

/// Whether the rule marks the first cell.
fn is_marked(store: &mut CellStore, sheet: u32, formula: &str) -> bool {
    let mut window_with = |source: &str| {
        store.set_conditional_rules(
            sheet,
            &[FORMULA_KIND],
            &[0, 0, 0, 0],
            &[0.0],
            vec![source.to_owned()],
            &[0],
            &[],
            Vec::new(),
            &[],
        );
        store.get_window(sheet, 0, 1, &[0]).take_packed()
    };

    let asked = window_with(formula);
    let marked = window_with("=TRUE");
    let plain = window_with("=FALSE");
    assert_ne!(marked, plain, "a mark shows in the window");
    assert!(
        asked == marked || asked == plain,
        "the windows differ only in the mark"
    );
    asked == marked
}

/// Writes a number that no formula reads.
fn edit(store: &mut CellStore, sheet: u32) {
    store.begin_mutation();
    store.set_number(sheet, 3, 0, 1.0, 0);
    store.commit_sources();
}

#[test]
fn a_rule_follows_the_date_and_agrees_with_the_cells() {
    let clock = ChosenClock::choose(&PASSING_TIME).unwrap();
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(2, 4).unwrap();

    // No cell has a formula, and nobody has edited anything yet: 1970-01-01.
    assert!(is_marked(&mut store, sheet, "=TODAY()=25569"));
    // Looking again doesn't move the time, an edit does.
    assert!(is_marked(&mut store, sheet, "=TODAY()=25569"));
    edit(&mut store, sheet);
    assert!(is_marked(&mut store, sheet, "=TODAY()=25570"));

    store.set_formula(sheet, 0, 0, "=NOW()", 0);
    store.set_formula(sheet, 1, 0, "=NOW()", 0);
    for _ in 0..2 {
        edit(&mut store, sheet);
        // All cells of a calculation, and the rules after it, have one time.
        assert!(is_marked(&mut store, sheet, "=AND(A1=A2,A1=NOW())"));
    }
}
