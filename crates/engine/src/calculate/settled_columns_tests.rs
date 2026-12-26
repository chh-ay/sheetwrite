//! Lists of formulas, such as `=IF(B1="","",B1)`, that many lookups read: each
//! is read once per recalculation, with the results of reading it cell by cell.

use super::lookup::ENTRIES_INDEXED;
use super::range_reader::LITERAL_COLUMNS_OFF;
use super::settled_columns::{BYTE_LIMIT, CELLS_READ};
use crate::store::CellStore;
use crate::tests::support::shown;

const ROWS: usize = 60;

/// Columns: A the list, B its inputs, C numbers as formulas, D keys, E lookups.
const INPUT: usize = 1;
const KEY: usize = 3;
const LOOKUP: usize = 4;

const LOOKUPS: [&str; 12] = [
    "MATCH(D#,A$1:A$~,0)",
    "MATCH(D#,A$1:A$~,1)",
    "MATCH(D#&\"*\",A$1:A$~,0)",
    "VLOOKUP(D#,A$1:C$~,3,FALSE)",
    "XMATCH(D#,A$1:A$~,0,-1)",
    "XMATCH(D#,A$1:A$~,1)",
    "XLOOKUP(D#,A$1:A$~,C$1:C$~,\"none\")",
    "COUNTIF(A$1:A$~,D#)",
    "COUNTIFS(A$1:A$~,D#,C$1:C$~,\">20\")",
    "SUMIFS(C$1:C$~,A$1:A$~,D#)",
    "SUMIF(A$1:A$~,\"<>\"&D#,C$1:C$~)",
    "MAXIFS(C$1:C$~,A$1:A$~,D#)",
];

/// A sheet with a list of formulas and `lookup` in every row. `#` stands for
/// the row and `~` for the last row of the list.
fn store(lookup: &str) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, ROWS);
    let set = |store: &mut CellStore, row: usize, column: usize, source: &str| {
        let formula = source.replace('#', &(row + 1).to_string());
        store.set_formula(sheet, row, column, &formula, 0);
    };

    for row in 0..ROWS {
        if row % 10 == 3 {
            store.set_string(sheet, row, INPUT, &format!("Item {row}"), 0);
        }
        set(&mut store, row, 0, "=IF(B#=\"\",\"\",B#)");
        set(&mut store, row, 2, "=ROW()*2");
        match row % 4 {
            0 => store.set_string(sheet, row, KEY, "item 13", 0),
            1 => store.set_string(sheet, row, KEY, "nowhere", 0),
            2 => set(&mut store, row, KEY, "=\"\""),
            _ => store.set_number(sheet, row, KEY, 7.0, 0),
        }
        let written = lookup.replace('~', &ROWS.to_string());
        set(&mut store, row, LOOKUP, &format!("={written}"));
    }
    store.recompute(sheet);
    (store, sheet)
}

/// What `lookup` shows in every row, at first and after each of the edits.
fn results_after_edits(lookup: &str) -> Vec<Vec<String>> {
    type Edit = fn(&mut CellStore, u32);
    const EDITS: [Edit; 7] = [
        |_, _| {},
        |store, sheet| store.set_string(sheet, 5, INPUT, "nowhere", 0),
        |store, sheet| store.set_number(sheet, 6, INPUT, 7.0, 0),
        |store, sheet| {
            store.set_formula(sheet, 7, INPUT, "=1/0", 0);
        },
        |store, sheet| {
            store.set_formula(sheet, 7, INPUT, "=SEQUENCE(2,1,7)", 0);
        },
        // The list reads a lookup that reads the list.
        |store, sheet| {
            store.set_formula(sheet, 7, INPUT, "=E1", 0);
        },
        |store, sheet| store.set_string(sheet, 7, INPUT, "item 13", 0),
    ];

    let (mut store, sheet) = store(lookup);
    let mut results = Vec::new();
    for edit in EDITS {
        edit(&mut store, sheet);
        store.recompute(sheet);
        let shows = |row| shown(&store, sheet, row, LOOKUP);
        results.push((0..ROWS).map(shows).collect());
    }
    results
}

/// How many cells `edit` and its recalculation read into settled columns.
fn cells_read(store: &mut CellStore, sheet: u32, edit: impl FnOnce(&mut CellStore)) -> usize {
    CELLS_READ.with(|count| count.set(0));
    edit(store);
    store.recompute(sheet);
    CELLS_READ.with(std::cell::Cell::get)
}

#[test]
fn a_list_read_once_gives_the_same_results() {
    for lookup in LOOKUPS {
        let read_once = results_after_edits(lookup);
        LITERAL_COLUMNS_OFF.with(|off| off.set(true));
        let cell_by_cell = results_after_edits(lookup);
        LITERAL_COLUMNS_OFF.with(|off| off.set(false));
        for (step, (once, by_cell)) in read_once.iter().zip(&cell_by_cell).enumerate() {
            assert_eq!(once, by_cell, "{lookup} after edit {step}");
        }
    }
}

#[test]
fn one_edit_reads_a_shared_list_once() {
    for lookup in LOOKUPS {
        let (mut store, sheet) = store(lookup);
        let read = cells_read(&mut store, sheet, |edited| {
            edited.set_string(sheet, 5, INPUT, "nowhere", 0);
        });
        assert!(read > 0, "{lookup} reads the list alone for each formula");

        // The list, and a table or the numbers beside it, for 60 formulas.
        assert!(read <= 4 * ROWS, "{lookup}: {read} cells read");
    }
}

/// A list can hold a lookup in another list, which is then calculated later in
/// the same pass.
#[test]
fn a_list_that_waits_for_another_list_is_read_when_it_is_done() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, ROWS);
    store.set_number(sheet, 0, 3, 1.0, 0);
    for row in 0..ROWS {
        let number = row + 1;
        store.set_formula(sheet, row, 0, &format!("={number}*D$1"), 0);
        let second = format!("=MATCH({number}*D$1,A$1:A${ROWS},0)*D$1");
        store.set_formula(sheet, row, 1, &second, 0);
        let third = format!("=MATCH({number}*D$1,B$1:B${ROWS},0)");
        store.set_formula(sheet, row, 2, &third, 0);
    }
    store.recompute(sheet);

    let read = cells_read(&mut store, sheet, |edited| {
        edited.set_number(sheet, 0, 3, 2.0, 0);
    });
    for row in 0..ROWS {
        assert_eq!(shown(&store, sheet, row, 2), (row + 1).to_string());
    }
    assert_eq!(read, 2 * ROWS);
}

/// Two columns of running ranges, `A$1:A5` in row 5, over a list of formulas:
/// each cell is read once, and no row builds an index of its own.
#[test]
fn running_ranges_read_and_index_a_list_once() {
    const RUNNING_ROWS: usize = 400;
    const RUNNING: [[&str; 2]; 2] = [
        [
            "=MATCH(A#,A$1:A#,0)",
            "=IF(MATCH(A#,A$1:A#,0)=#,\"first\",\"again\")",
        ],
        ["=COUNTIF(A$1:A#,A#)", "=SUMIF(A$1:A#,A#)"],
    ];

    for formulas in RUNNING {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, RUNNING_ROWS);
        store.set_number(sheet, 0, 3, 1.0, 0);
        for row in 0..RUNNING_ROWS {
            store.set_formula(sheet, row, 0, &format!("=MOD({row}*7,97)+D$1"), 0);
            for (column, formula) in formulas.iter().enumerate() {
                let source = formula.replace('#', &(row + 1).to_string());
                store.set_formula(sheet, row, column + 1, &source, 0);
            }
        }
        store.recompute(sheet);

        ENTRIES_INDEXED.with(|count| count.set(0));
        let read = cells_read(&mut store, sheet, |edited| {
            edited.set_number(sheet, 0, 3, 2.0, 0);
        });
        assert_eq!(read, RUNNING_ROWS, "{formulas:?}");
        assert_eq!(
            ENTRIES_INDEXED.with(std::cell::Cell::get),
            0,
            "{formulas:?}"
        );
        assert_eq!(
            shown(&store, sheet, 97, 1),
            if formulas[0].contains("MATCH") {
                "1"
            } else {
                "2"
            }
        );
    }
}

/// Past the byte limit a list is neither read ahead nor kept, and the lookups
/// give the same results. The second limit has room for one list, not two.
#[test]
fn lists_past_the_byte_limit_are_read_by_each_lookup() {
    for lookup in LOOKUPS {
        let kept = results_after_edits(lookup);
        for limit in [ROWS, 12 * ROWS] {
            let usual = BYTE_LIMIT.with(|now| now.replace(limit));
            CELLS_READ.with(|count| count.set(0));
            let limited = results_after_edits(lookup);
            BYTE_LIMIT.with(|now| now.set(usual));

            assert_eq!(kept, limited, "{lookup} with {limit} bytes");
            let read = CELLS_READ.with(std::cell::Cell::get);
            assert!(limit > ROWS || read == 0, "{lookup}: {read} cells read");
        }
    }
}

/// A sheet with a list in column A, typed or as formulas, and the same texts in
/// the opposite order in column B.
fn searched_store(is_typed: bool) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, ROWS);
    for row in 0..ROWS {
        if is_typed {
            store.set_string(sheet, row, 0, &format!("Item {row}"), 0);
        } else {
            store.set_formula(sheet, row, 0, &format!("=\"Item \"&{row}"), 0);
        }
        store.set_string(sheet, row, 1, &format!("item {}", ROWS - 1 - row), 0);
    }
    (store, sheet)
}

/// Formulas that look up many keys count every key as a search: one index serves
/// all keys, over typed values and over formulas, also for one formula alone. A
/// few formulas with one key each build none.
#[test]
fn an_index_depends_on_searches_not_on_formulas() {
    let many = format!("=MATCH(B1:B{ROWS},A1:A{ROWS},0)");
    let mapped = format!("=MAP(B1:B{ROWS},LAMBDA(key,XMATCH(key,A1:A{ROWS})))");
    let one = format!("=MATCH(B1,A1:A{ROWS},0)");
    let cases = [
        (vec![many.clone()], ROWS),
        (vec![many.clone(), many], 2 * ROWS),
        (vec![mapped], ROWS),
        (vec![one; 7], 0),
    ];

    for (formulas, most_indexed) in cases {
        for is_typed in [true, false] {
            let (mut store, sheet) = searched_store(is_typed);
            ENTRIES_INDEXED.with(|count| count.set(0));
            for (column, source) in formulas.iter().enumerate() {
                store.set_formula(sheet, 0, column + 2, source, 0);
            }
            store.recompute(sheet);

            let case = format!("{formulas:?}, typed: {is_typed}");
            assert_eq!(
                shown(&store, sheet, 0, formulas.len() + 1),
                ROWS.to_string(),
                "{case}"
            );
            let indexed = ENTRIES_INDEXED.with(std::cell::Cell::get);
            assert!(indexed <= most_indexed, "{case}: {indexed} entries indexed");
            assert_eq!(indexed == 0, most_indexed == 0, "{case}");
        }
    }
}
