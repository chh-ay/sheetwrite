use crate::host::clock::ChosenClock;
use crate::host::clock::Clock;
use crate::host::clock::ClockConflict;
use crate::store::CellStore;
use crate::tests::support::{test_clock, TEST_CLOCK};

#[test]
fn a_second_clock_is_refused_and_the_first_can_be_chosen_again() {
    static STOPPED: Clock = Clock::new(|| 0.0);

    test_clock();
    assert_eq!(
        ChosenClock::choose(&STOPPED).err(),
        Some(ClockConflict),
        "the tests' clock was chosen first"
    );
    assert!(ChosenClock::choose(&TEST_CLOCK).is_ok());
}

/// The clock says 2026-07-01 15:06, and the engine adds no time zone to it.
#[test]
fn today_and_now_are_what_the_clock_shows() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 1);
    for (column, formula) in ["=TODAY()", "=NOW()", "=YEAR(DATEVALUE(\"Jan 15\"))"]
        .into_iter()
        .enumerate()
    {
        store.set_formula(sheet, 0, column, formula, 0);
    }
    store.recompute(sheet);

    let shown = [0, 1, 2].map(|column| store.get_cell(sheet, 0, column).num());
    assert_eq!(shown[0], 46_204.0);
    assert!((shown[1] - (46_204.0 + (15.0 * 60.0 + 6.0) / 1_440.0)).abs() < 1e-9);
    assert_eq!(shown[2], 2_026.0);
}

#[test]
fn rand_follows_from_the_seed_of_its_store() {
    let drawn = |seed| {
        let mut store = CellStore::for_host(test_clock(), seed);
        let sheet = store.add_sheet(1, 1);

        store.set_formula(sheet, 0, 0, "=RAND()", 0);
        store.recompute(sheet);

        store.get_cell(sheet, 0, 0).num().to_bits()
    };

    assert_eq!(drawn(1), drawn(1));
    assert_ne!(drawn(1), drawn(2));
}
