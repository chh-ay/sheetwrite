//! What TODAY and NOW give while time passes. This test binary has a clock of its
//! own, which is a day further each time a test reads it.

use std::cell::Cell;

use sheetwrite_engine::{CellStore, ChosenClock, Clock, MadeBy};

const DAY_IN_MILLISECONDS: f64 = 86_400_000.0;

thread_local! {
    /// Since 1970-01-01. Every test runs in a thread of its own.
    static DAYS: Cell<u32> = const { Cell::new(0) };
}

static PASSING_TIME: Clock = Clock::new(|| {
    let days = DAYS.replace(DAYS.get() + 1);
    f64::from(days) * DAY_IN_MILLISECONDS
});

/// Whether the rule marks the first cell.
fn is_marked(store: &mut CellStore, sheet: u32, formula: &str) -> bool {
    let mut window_with = |source: &str| {
        let change = format!(
            r#"[{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"c1","areas":["A1"],"priority":1,"condition":{{"formula":"{source}"}},"style":{{}}}}}}]"#
        );
        let answer = store.change_objects_made_by(&change, MadeBy::Peer);
        assert!(!answer.contains("refused"), "{answer}");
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
    store.set_sheet_name(sheet, "s1", "Data");

    // No cell has a formula, and nobody has edited anything yet: 1970-01-01.
    assert!(is_marked(&mut store, sheet, "=TODAY()=25569"));
    // Looking again doesn't move the time, an edit does.
    assert!(is_marked(&mut store, sheet, "=TODAY()=25569"));
    edit(&mut store, sheet);
    assert!(is_marked(&mut store, sheet, "=TODAY()=25570"));
    // Another person's edit, too.
    store.begin_peer_edit();
    store.set_number(sheet, 3, 0, 2.0, 0);
    store.commit_sources();
    assert!(is_marked(&mut store, sheet, "=TODAY()=25571"));

    store.set_formula(sheet, 0, 0, "=NOW()", 0);
    store.set_formula(sheet, 1, 0, "=NOW()", 0);
    for _ in 0..2 {
        edit(&mut store, sheet);
        // All cells of a calculation, and the rules after it, have one time.
        assert!(is_marked(&mut store, sheet, "=AND(A1=A2,A1=NOW())"));
    }
}

/// Such an edit calculates nothing. The cells follow with the next calculation.
#[test]
fn after_an_edit_of_styles_only_rules_can_be_ahead_of_the_cells() {
    let clock = ChosenClock::choose(&PASSING_TIME).unwrap();
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(2, 4).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.set_formula(sheet, 0, 0, "=TODAY()", 0);
    edit(&mut store, sheet);
    assert!(is_marked(&mut store, sheet, "=A1=TODAY()"));

    store.begin_mutation();
    assert!(store.remap_range_styles(sheet, 1, 1, 1, 1, &[0], &[7]));
    store.commit_sources();
    assert!(is_marked(&mut store, sheet, "=A1<TODAY()"));

    edit(&mut store, sheet);
    assert!(is_marked(&mut store, sheet, "=A1=TODAY()"));
}

/// The clock is the host's, and asking it costs more than a typed number.
#[test]
fn an_edit_that_needs_no_time_does_not_ask_the_clock() {
    let clock = ChosenClock::choose(&PASSING_TIME).unwrap();
    let mut store = CellStore::for_host(clock, 0);
    let sheet = store.new_sheet(2, 4).unwrap();
    store.set_sheet_name(sheet, "s1", "Data");
    store.set_formula(sheet, 0, 0, "=A4+RAND()", 0);
    assert!(is_marked(&mut store, sheet, "=A1<2"));

    for _ in 0..10 {
        edit(&mut store, sheet);
    }
    assert_eq!(DAYS.get(), 0, "nobody asked for the time");

    store.set_formula(sheet, 1, 0, "=NOW()", 0);
    store.set_formula(sheet, 2, 0, "=TODAY()", 0);
    edit(&mut store, sheet);
    assert!(is_marked(&mut store, sheet, "=AND(A2=NOW(),A3=TODAY())"));
    assert_eq!(DAYS.get(), 1, "all of them share one moment");
}
