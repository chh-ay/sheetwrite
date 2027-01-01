//! The order in which spills, and the formulas that read them, calculate.

use std::collections::BTreeMap;

use super::*;
use crate::convert::u32_from_usize;
use crate::tests::live_bytes::most_bytes;

const ROWS: usize = 9;
const COLUMNS: usize = 6;

type Inputs = BTreeMap<(usize, usize), String>;

fn write(store: &mut CellStore, (row, column): (usize, usize), input: &str) {
    match input.parse() {
        Ok(number) => {
            store.set_number(0, row, column, number, 0);
        }
        Err(_) if input.is_empty() => {
            store.clear_cell(0, row, column, 0);
        }
        Err(_) => {
            store.set_formula(0, row, column, input, 0);
        }
    }
}

/// Room for every spill of [`random_input`] beside and below its cells, so
/// that none runs over the sheet's edge.
fn sheet_with(inputs: &Inputs) -> CellStore {
    let mut store = CellStore::new();
    store.add_sheet(2 * COLUMNS, 2 * ROWS);
    for (&cell, input) in inputs {
        write(&mut store, cell, input);
    }
    store.commit_sources();
    store
}

fn sheet_of(cells: &[(&str, &str)]) -> CellStore {
    let inputs = cells
        .iter()
        .map(|&(name, input)| (cell_named(name), input.to_owned()));
    sheet_with(&inputs.collect())
}

fn shown_at<const N: usize>(store: &CellStore, names: [&str; N]) -> [String; N] {
    names.map(|name| {
        let (row, column) = cell_named(name);
        shown(store, 0, row, column)
    })
}

fn all_shown(store: &CellStore) -> Vec<String> {
    let cells = (0..2 * ROWS).flat_map(|row| (0..2 * COLUMNS).map(move |column| (row, column)));
    cells
        .map(|(row, column)| shown(store, 0, row, column))
        .collect()
}

/// Spills that size each other, fill cells that others read, and get into
/// each other's way, with readers of every kind.
fn random_input(seed: &mut u32) -> String {
    let mut draw = |limit| xorshift(seed, limit);
    if draw(10) > 5 {
        let number = draw(6);
        return if number == 5 {
            String::new()
        } else {
            number.to_string()
        };
    }

    let mut cell = || {
        format!(
            "{}{}",
            ["A", "B", "C", "D", "E", "F"][draw(COLUMNS)],
            draw(ROWS) + 1
        )
    };
    let (one, other, size) = (cell(), cell(), format!("MOD(ABS(N({})),3)+1", cell()));
    match draw(15) {
        0 => format!("=SEQUENCE({})", draw(4) + 1),
        1 => format!("=SEQUENCE({size})"),
        2 => format!("=SEQUENCE(1,{size})"),
        3 => format!("=SEQUENCE({size})+N({one})"),
        4 => format!("=SEQUENCE(IF(COUNT({one}:{other})>2,1,3))"),
        5 => format!("=SEQUENCE(IF(ISERROR({one}),1,2))"),
        6 => format!("=SUM({one}:{other})"),
        7 => format!("=COUNT({one}:{other})"),
        8 => format!("={one}+1"),
        9 => format!("=IFERROR({one},7)"),
        10 => format!("={one}:{other}"),
        11 => format!("=SUM({one}#)"),
        12 => format!("=INDIRECT(\"{one}\")+1"),
        13 => format!("=OFFSET({one},0,0,{size},1)"),
        _ => format!("=IF(N({one})>2,SUM({one}:{other}),1)"),
    }
}

/// Whether two spills want one cell. Who holds it depends on who had it before.
fn is_contested(store: &CellStore) -> bool {
    store.sheets[SheetHandle::from_raw(0)]
        .spill
        .blocked_ranges()
        .next()
        .is_some()
}

#[test]
fn after_each_edit_every_formula_shows_what_it_gives_alone() {
    let mut seed = 0x2545_F491;
    let (mut checked, mut with_loops) = (0, 0);
    for _ in 0..400 {
        let mut inputs = Inputs::new();
        let mut store = sheet_with(&inputs);
        for step in 0..6 {
            let count = if step == 0 { 9 } else { 2 };
            for _ in 0..count {
                let cell = (xorshift(&mut seed, ROWS), xorshift(&mut seed, COLUMNS));
                let input = random_input(&mut seed);
                write(&mut store, cell, &input);
                inputs.insert(cell, input);
            }
            store.commit_sources();

            // Beside some loops, COUNT or IFERROR can read an error that the
            // loop's cells don't show.
            let loops = store.circular_references();
            with_loops += usize::from(!loops.is_empty());
            if store.circular.formulas().is_empty() {
                let alone = store.check_alone();
                assert!(alone.wrong.is_empty(), "{:?}\n{inputs:?}", alone.wrong);
                checked += alone.checked;
            }

            let mut fresh = sheet_with(&inputs);
            if !is_contested(&store) && !is_contested(&fresh) {
                assert_eq!(all_shown(&store), all_shown(&fresh), "{inputs:?}");
                assert_eq!(loops, fresh.circular_references(), "{inputs:?}");
            }
        }
    }
    assert!(
        checked > 5_000 && with_loops > 500,
        "{checked}, {with_loops}"
    );
}

/// Running sums have as many connections as the square of their number. Kept in a list,
/// they would fill the memory of a tab at some 30,000 rows.
#[test]
fn a_typed_number_beside_a_spill_runs_only_what_reads_it() {
    for (spill, beside) in [
        ("=A1:A200*2", ""),
        ("=B1:B200*2", ""),
        ("=A1:A200*2", "=INDIRECT(\"A1\")"),
        ("=B1:B200*2", "=INDIRECT(\"A1\")"),
    ] {
        let mut store = CellStore::new();
        store.add_sheet(8, 200);
        for row in 1..=200 {
            store.set_number(0, row - 1, 0, 1.0, 0);
            store.set_formula(0, row - 1, 1, &format!("=A{row}+0"), 0);
            store.set_formula(0, row - 1, 4, &format!("=D{row}*A{row}"), 0);
        }
        store.set_formula(0, 0, 3, spill, 0);
        store.set_formula(0, 0, 5, "=SUM(E1:E200)", 0);
        store.set_formula(0, 0, 7, beside, 0);
        store.commit_sources();

        store.set_number(0, 99, 0, 3.0, 0);
        let runs = evaluations(|| {
            store.commit_sources();
        });
        assert_close(number(&store, 0, 0, 5), 416.0);
        assert!(runs <= 10, "{spill} beside {beside}: {runs} runs");
    }
}

#[test]
fn a_spill_beside_running_sums_takes_no_memory_for_their_connections() {
    const SUMS: usize = 1500;
    for (above, below) in [
        ("=A1", "=SEQUENCE(3,1,A1)"),
        ("=SEQUENCE(1500,1,A1)", "=SEQUENCE(MIN(3,D2))"),
    ] {
        let mut store = CellStore::new();
        store.add_sheet(6, SUMS);
        store.set_number(0, 0, 0, 1.0, 0);
        store.set_formula(0, 0, 1, above, 0);
        store.set_formula(0, 0, 5, below, 0);
        for row in 1..=SUMS {
            store.set_formula(0, row - 1, 2, &format!("=$A$1+B{row}"), 0);
            store.set_formula(0, row - 1, 3, &format!("=SUM(C$1:C{row})"), 0);
        }
        store.commit_sources();
        store.set_number(0, 0, 0, 2.0, 0);
        let needed = most_bytes(|| {
            store.commit_sources();
        });
        let for_each = needed / (2 * SUMS);
        assert!(
            for_each < 250,
            "{above} {below}: {for_each} bytes for each formula"
        );
    }
}

/// Each case: how row `row` of `rows` is filled, and what the first or last row
/// shows in column B after F1 went from 1 to 2.
#[test]
fn chains_of_spills_run_each_formula_at_most_three_times() {
    type Chain = (&'static str, fn(usize, usize) -> String, bool, f64);
    let rows = 300;
    let chains: [Chain; 4] = [
        (
            "each size reads the spill above",
            |row, _| match row {
                1 => "=SEQUENCE(1,F1)".to_owned(),
                _ => format!("=SEQUENCE(1,IF(B{}=2,2,1))", row - 1),
            },
            false,
            2.0,
        ),
        (
            "each size reads the spill below",
            |row, rows| match row {
                _ if row == rows => "=SEQUENCE(1,F1)".to_owned(),
                _ => format!("=SEQUENCE(1,IF(B{}=2,2,1))", row + 1),
            },
            true,
            2.0,
        ),
        (
            "each reads the spill below through OFFSET",
            |row, rows| match row {
                _ if row == rows => "=SEQUENCE(1,2,F1)".to_owned(),
                _ => format!("=OFFSET(A{row},1,0,1,2)+1"),
            },
            true,
            302.0,
        ),
        (
            "each reads all spills below",
            |row, rows| format!("=SEQUENCE(1,2,F1+COUNT(B{}:B{}))", row + 1, rows + 1),
            true,
            302.0,
        ),
    ];

    for (name, formula, shows_first, expected) in chains {
        let mut store = CellStore::new();
        store.add_sheet(6, rows + 2);
        store.set_number(0, 0, 5, 1.0, 0);
        for row in 1..=rows {
            store.set_formula(0, row - 1, 0, &formula(row, rows), 0);
        }
        store.commit_sources();

        store.set_number(0, 0, 5, 2.0, 0);
        let runs = evaluations(|| {
            store.commit_sources();
        });
        let row = if shows_first { 0 } else { rows - 1 };
        assert_close(number(&store, 0, row, 1), expected);
        assert!(runs <= 3 * rows, "{name}: {runs} runs for {rows} formulas");
    }
}

#[test]
fn readers_of_a_blocked_spill_see_it_once_it_has_room() {
    let mut store = sheet_of(&[
        ("B6", "=SEQUENCE(4,2)"),
        ("A7", "=SEQUENCE(2,2)*10"),
        ("D2", "=A7+1"),
        ("D3", "=SUM(A7:B8)"),
        ("D4", "=ROWS(A7#)"),
        ("E1", "=SEQUENCE(IF(ISERROR(A7),1,2))"),
    ]);
    let read = |store: &CellStore| shown_at(store, ["A7", "D2", "D3", "E2"]);
    let blocked = ["#SPILL!", "#SPILL!", "#SPILL!", ""];
    assert_eq!(read(&store), blocked);

    write(&mut store, cell_named("B6"), "");
    store.commit_sources();
    assert_eq!(read(&store), ["10", "11", "100", "2"]);
    assert_eq!(shown_at(&store, ["D4"]), ["2"]);

    write(&mut store, cell_named("B8"), "5");
    store.commit_sources();
    assert_eq!(read(&store), blocked);
}

/// A5's spill loses no cell, but A3, which wants some of them, changes.
#[test]
fn a_reader_of_a_whole_column_sees_a_spill_become_blocked() {
    for reader in ["=UNIQUE(A:A)", "=A1:A9*1"] {
        let typed = [
            ("C2", reader),
            ("A5", "=SEQUENCE(5)"),
            ("A3", "=SEQUENCE(3)"),
        ];
        let mut store = sheet_of(&[]);
        for (name, input) in typed {
            write(&mut store, cell_named(name), input);
            store.commit_own_edit();
        }
        assert_eq!(all_shown(&store), all_shown(&sheet_of(&typed)), "{reader}");
    }
}

/// B2 wants C2, which the spill in C1 holds, and B3, which isn't loaded.
#[test]
fn a_spill_kept_out_twice_shows_the_same_whichever_was_typed_first() {
    let typed = [((1, 1), "=SEQUENCE(2,2)"), ((0, 2), "=SEQUENCE(2)")];
    for order in [[0, 1], [1, 0]] {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(5, 8, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
        for (row, column) in [(1, 2), (2, 2)] {
            store.clear_cell(sheet, row, column, 0);
        }
        for ((row, column), formula) in order.map(|at| typed[at]) {
            store.set_formula(sheet, row, column, formula, 0);
            store.commit_sources();
        }
        assert_eq!(shown(&store, sheet, 1, 1), "#GETTING_DATA", "{order:?}");
        assert_eq!(shown(&store, sheet, 1, 2), "2", "{order:?}");
    }
}

/// What Excel shows without iteration, whichever formula was typed last: the
/// spill keeps its cells, and the formula that closes the loop shows 0.
#[test]
fn a_loop_through_a_spill_shows_0_only_beside_the_spill() {
    let cases = [
        ("=SEQUENCE(3)+B1*0", "=A2", ["1", "2", "3"]),
        ("=SEQUENCE(IF(B1=0,3,1))", "=A2", ["1", "2", "3"]),
        ("=SEQUENCE(2)+B1", "=A2/2", ["1", "2", ""]),
    ];
    for (spill, reader, expected) in cases {
        let typed = [("A1", spill), ("B1", reader)];
        for order in [[0, 1], [1, 0]] {
            let mut store = sheet_of(&[]);
            for (name, input) in order.map(|at| typed[at]) {
                write(&mut store, cell_named(name), input);
                store.commit_sources();
            }

            let spilled = [0, 1, 2].map(|row| shown(&store, 0, row, 0));
            assert_eq!(spilled, expected, "{spill}, {order:?}");
            assert_eq!(shown(&store, 0, 0, 1), "0", "{spill}, {order:?}");
        }
    }
}

/// What Excel shows with iteration on, whichever formula was typed last. The
/// second loop swings between two states.
#[test]
fn a_loop_through_a_spill_iterates() {
    type Case = (TypedCells, [&'static str; 6]);
    let cases: [Case; 4] = [
        (
            &[("A1", "=SEQUENCE(3)+B1*0"), ("B1", "=A2")],
            ["1", "2", "3", "2", "", ""],
        ),
        (
            &[("A1", "=SEQUENCE(IF(B1=0,3,1))"), ("B1", "=A2")],
            ["1", "2", "3", "2", "", ""],
        ),
        (
            &[("A1", "=SEQUENCE(2)+B1"), ("B1", "=A2/2")],
            ["2.9990234375", "3.9990234375", "", "1.99951171875", "", ""],
        ),
        (
            &[
                ("A1", "=SEQUENCE(2)+D1*0"),
                ("B1", "=A2"),
                ("C1", "=SEQUENCE(2)+B1*0"),
                ("D1", "=C2"),
            ],
            ["1", "2", "", "2", "2", "2"],
        ),
    ];
    for (cells, expected) in cases {
        let reversed: Vec<_> = cells.iter().rev().copied().collect();
        for typed in [cells, &reversed] {
            let mut store = sheet_of(&[]);
            assert!(store.set_iterative_calculation(true, 100, 0.001));
            for &(name, input) in typed {
                write(&mut store, cell_named(name), input);
                store.commit_sources();
            }

            let read = |store: &CellStore| shown_at(store, ["A1", "A2", "A3", "B1", "C2", "D1"]);
            assert_eq!(read(&store), expected, "{typed:?}");
            assert_eq!(store.circular_references(), [], "{cells:?}");

            write(&mut store, (13, 9), "1");
            store.commit_sources();
            assert_eq!(read(&store), expected, "after an edit elsewhere, {cells:?}");
        }
    }
}

/// The formula in E2 is in the spill's way, and it also reads the spill.
#[test]
fn a_formula_in_a_loop_blocks_the_spill_that_it_reads() {
    for reader in ["=SUM(E1:E3)", "=E1+E2"] {
        let typed = [("E1", "=SEQUENCE(3)"), ("E2", reader)];
        for order in [&[0, 1][..], &[1, 0], &[0, 1, 0], &[1, 0, 1]] {
            let mut store = sheet_of(&[]);
            assert!(store.set_iterative_calculation(true, 100, 0.001));
            for (name, input) in order.iter().map(|&at| typed[at]) {
                write(&mut store, cell_named(name), input);
                store.commit_sources();
            }

            let spilled = shown_at(&store, ["E1", "E2", "E3"]);
            assert_eq!(spilled, ["#SPILL!", "#SPILL!", ""], "{reader}, {order:?}");
        }
    }
}

/// A load keeps what the file saved for a loop, but no value from its own
/// calculation.
#[test]
fn a_spill_over_cells_it_reads_shows_0_typed_and_loaded() {
    let formula = "=SEQUENCE(IFERROR(IF(D2>1,3,2),1),2)*10";
    let typed = sheet_of(&[("C1", formula)]);

    let mut loaded = CellStore::new();
    loaded.add_sheet(2 * COLUMNS, 2 * ROWS);
    loaded.begin_page_load();
    write(&mut loaded, cell_named("C1"), formula);
    loaded.commit_sources();

    for store in [typed, loaded] {
        assert_eq!(shown_at(&store, ["C1", "D1", "C2"]), ["0", "", ""]);
    }
}

/// Each loop closes only through cells that a spill fills. In the third, the
/// spill also runs because a formula of the loop reads it through OFFSET. The
/// last column is what the spill shows first, in the loop and after the edit.
#[test]
fn a_loop_through_a_spill_is_listed_until_an_edit_ends_it() {
    type Case = (
        TypedCells,
        &'static str,
        (&'static str, &'static str),
        [&'static str; 2],
    );
    let cases: [Case; 4] = [
        (&[("B4", "=C3:D5*2")], "B4", ("B4", "=D3:E5*2"), ["0", "0"]),
        (
            &[("A1", "=SEQUENCE(2)*0+B1"), ("B1", "=A2+1")],
            "A1 B1",
            ("B1", "=A3+1"),
            ["0", "1"],
        ),
        (
            &[
                ("B6", "=COUNT(C2:D5)"),
                ("C5", "=SUM(OFFSET(C8,1,0,2,1))"),
                ("C9", "=SEQUENCE(IF(ISERROR(B6),1,2))"),
            ],
            "C5 B6 C9",
            ("B6", "3"),
            ["1", "1"],
        ),
        (
            &[("A1", "=SEQUENCE(C9)*0+B1"), ("B1", "=A2+1"), ("C9", "2")],
            "A1 B1",
            ("C9", "1"),
            ["0", "1"],
        ),
    ];

    for (cells, in_loop, (edited, input), [during, after]) in cases {
        let mut store = sheet_of(cells);
        let names: Vec<_> = in_loop.split(' ').map(cell_named).collect();
        let mut listed = vec![u32_from_usize(names.len())];
        listed.extend(
            names
                .iter()
                .flat_map(|&(row, column)| [0, u32_from_usize(row), u32_from_usize(column)]),
        );
        assert_eq!(store.circular_references(), listed, "{cells:?}");
        let spill = cells
            .iter()
            .find(|(_, formula)| formula.contains("SEQUENCE") || formula.contains("*2"));
        let (row, column) = cell_named(spill.unwrap().0);
        assert_eq!(shown(&store, 0, row, column), during, "{cells:?}");

        // An edit elsewhere finds the loop again.
        write(&mut store, (13, 9), "1");
        store.commit_sources();
        assert_eq!(store.circular_references(), listed, "{cells:?}");

        write(&mut store, cell_named(edited), input);
        store.commit_sources();
        assert_eq!(store.circular_references(), [], "{cells:?}");
        assert_eq!(shown(&store, 0, row, column), after, "{cells:?}");
    }
}

/// The formula typed last closes the loop, and the spill then gives the cells it
/// had, so C7, which reads them, doesn't run.
#[test]
fn a_loop_that_changes_no_cell_is_found() {
    for last in ["=C7", "=SUM(OFFSET(C5,1,0,2,1))"] {
        let cells = [
            ("B5", "=SEQUENCE(IF(COUNT(B2:B4)>2,1,3))"),
            ("C7", "=SUM(B6:B6)"),
            ("B3", last),
        ];
        let mut at_once = sheet_of(&cells);
        let mut typed = sheet_of(&cells[..2]);
        write(&mut typed, cell_named("B3"), last);
        typed.commit_sources();

        assert_ne!(typed.circular_references(), [], "{last}");
        assert_eq!(typed.circular_references(), at_once.circular_references());
        assert_eq!(all_shown(&typed), all_shown(&at_once), "{last}");
    }
}
