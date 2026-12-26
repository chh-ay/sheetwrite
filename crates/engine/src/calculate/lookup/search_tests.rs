//! How many entries a search of a shared list reads. A list may hold one value
//! many times, so a search must not walk through its copies.

use std::cell::Cell;

use super::search::{find_match, Fallback, Occurrence, Search, SearchState};
use super::{compare, Entry, SearchList};

const LIST_LENGTH: usize = 10_000;

/// The found entry, and room for a rare one that only shares its hash.
const MOST_READS: usize = 3;

const VALUES: [Entry<'static>; 11] = [
    Entry::Blank,
    Entry::Number(0.0),
    Entry::Number(-0.0),
    Entry::Number(5.0),
    Entry::Bool(false),
    Entry::Bool(true),
    Entry::Text(""),
    Entry::Text("0"),
    Entry::Text("straße"),
    Entry::Text("strasse"),
    Entry::Text("STRASSE"),
];

struct CountedList {
    repeated: Entry<'static>,
    reads: Cell<usize>,
}

impl SearchList for CountedList {
    fn len(&self) -> usize {
        LIST_LENGTH
    }

    fn written_len(&self) -> usize {
        LIST_LENGTH
    }

    /// The first two entries are out of order, so no search can halve the list.
    fn entry(&self, position: usize) -> Entry<'_> {
        self.reads.set(self.reads.get() + 1);
        match position {
            0 => Entry::Text("z"),
            1 => Entry::Number(-1.0),
            _ => self.repeated,
        }
    }
}

impl CountedList {
    fn of(repeated: Entry<'static>) -> Self {
        Self {
            repeated,
            reads: Cell::new(0),
        }
    }

    /// Searches twice, because the first search builds the index.
    fn check(&self, state: &SearchState, key: Entry<'_>, search: Search, expected: Option<usize>) {
        let find = || {
            find_match(self, key, search, Some(state), None)
                .ok()
                .flatten()
        };
        find();
        self.reads.set(0);

        let case = format!("{key:?} in a list of {:?}", self.repeated);
        assert_eq!(find(), expected, "{case}");
        let reads = self.reads.get();
        assert!(reads <= MOST_READS, "{case}: {reads} reads");
    }
}

fn has_same_letters(left: Entry<'_>, right: Entry<'_>) -> bool {
    matches!((left, right), (Entry::Text(one), Entry::Text(other)) if one.to_lowercase() == other.to_lowercase())
}

#[test]
fn an_exact_search_does_not_walk_through_a_repeated_value() {
    const NOTHING: Fallback = Fallback::Nothing;

    for repeated in VALUES {
        let list = CountedList::of(repeated);
        let state = SearchState::default();
        for key in VALUES {
            let is_equal = compare(repeated, key).is_eq();
            let first = is_equal.then_some(2);
            let last = is_equal.then_some(LIST_LENGTH - 1);
            let first_letters = has_same_letters(repeated, key).then_some(2);

            list.check(&state, key, Search::Scan(NOTHING, Occurrence::First), first);
            list.check(&state, key, Search::Scan(NOTHING, Occurrence::Last), last);
            list.check(&state, key, Search::SameLetters, first_letters);
        }
    }
}
