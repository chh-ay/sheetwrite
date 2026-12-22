use crate::clock::{ChosenClock, Clock, ClockConflict, SYSTEM_CLOCK};
use crate::store::CellStore;
use crate::tests::support::test_clock;

#[test]
fn a_second_clock_is_refused_and_the_first_can_be_chosen_again() {
    static STOPPED: Clock = Clock::new(|| 0.0);

    test_clock();
    assert_eq!(
        ChosenClock::choose(&STOPPED).err(),
        Some(ClockConflict),
        "the tests' clock was chosen first"
    );
    assert!(ChosenClock::choose(&SYSTEM_CLOCK).is_ok());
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
