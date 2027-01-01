//! Chains of formulas, each reading the one before: a running balance has as
//! many links as rows.

use super::*;
use crate::convert::f64_from_usize;

/// Far more links than one formula may nest, and than a test thread's stack
/// holds.
const LINKS: usize = 3_000;
const AMOUNT: usize = 0;
const BALANCE: usize = 1;

/// The formula of a row, which adds the amount beside it to the cell named.
type Link = fn(row: usize, previous: &str) -> String;

struct Chain {
    name: &'static str,
    link: Link,
    /// Whether the last row holds the first link.
    runs_up: bool,
    /// Whether links alternate between two sheets.
    changes_sheets: bool,
}

const fn down(name: &'static str, link: Link) -> Chain {
    Chain {
        name,
        link,
        runs_up: false,
        changes_sheets: false,
    }
}

const CHAINS: &[Chain] = &[
    down("a running balance", |row, previous| {
        format!("={previous}+$A{row}")
    }),
    Chain {
        runs_up: true,
        ..down("a balance from the bottom up", |row, previous| {
            format!("={previous}+$A{row}")
        })
    },
    Chain {
        changes_sheets: true,
        ..down("links on two sheets", |row, previous| {
            format!("={previous}+$A{row}")
        })
    },
    down("a name for the cell above", |row, _| {
        format!("=Above+$A{row}")
    }),
    down("the running range above", |row, _| {
        format!("=MAX($B$1:$B{})+$A{row}", row - 1)
    }),
    down("a LAMBDA over the cell above", |row, previous| {
        format!("=LAMBDA(balance,balance+$A{row})({previous})")
    }),
    down("INDIRECT to the cell above", |row, previous| {
        format!("=INDIRECT(\"{previous}\")+$A{row}")
    }),
    down("OFFSET to the cell above", |row, _| {
        format!("=OFFSET($A{row},-1,1)+$A{row}")
    }),
    down("OFFSET from its own cell", |row, _| {
        format!("=OFFSET($B{row},-1,0)+$A{row}")
    }),
    Chain {
        runs_up: true,
        ..down("INDIRECT to the cell below", |row, previous| {
            format!("=INDIRECT(\"{previous}\")+$A{row}")
        })
    },
    Chain {
        runs_up: true,
        ..down("OFFSET to the cell below", |row, _| {
            format!("=OFFSET($A{row},1,1)+$A{row}")
        })
    },
];

struct Sheets {
    store: CellStore,
    ids: [u32; 2],
}

impl Chain {
    /// The sheet and the 1-based row of the `link`th formula.
    const fn place(&self, link: usize) -> (usize, usize) {
        let sheet = if self.changes_sheets { link % 2 } else { 0 };
        let row = if self.runs_up { LINKS - link } else { link + 1 };
        (sheet, row)
    }

    fn formula(&self, link: usize) -> String {
        let (_, row) = self.place(link);
        let Some(before) = link.checked_sub(1) else {
            return format!("=$A{row}");
        };
        let (sheet, above) = self.place(before);
        let previous = if self.changes_sheets {
            format!("{}!$B{above}", ["One", "Two"][sheet])
        } else {
            format!("$B{above}")
        };
        (self.link)(row, &previous)
    }

    fn enter(&self) -> Sheets {
        let mut store = CellStore::new();
        let ids = [store.add_sheet(4, LINKS), store.add_sheet(4, LINKS)];
        for (id, name) in ids.into_iter().zip(["One", "Two"]) {
            store.set_sheet_name(id, name, name);
        }
        assert!(store.set_named_formula("Above", -1, "=One!$B1048576"));
        for link in 0..LINKS {
            let (sheet, row) = self.place(link);
            store.set_number(ids[sheet], row - 1, AMOUNT, 1.0, 0);
            store.set_formula(ids[sheet], row - 1, BALANCE, &self.formula(link), 0);
        }
        Sheets { store, ids }
    }

    fn assert_balances(&self, sheets: &Sheets, added: impl Fn(usize) -> f64, when: &str) {
        let wrong = (0..LINKS).find(|&link| {
            let (sheet, row) = self.place(link);
            let expected = (link + 1).to_string().parse::<f64>().expect("a number") + added(link);
            number(&sheets.store, sheets.ids[sheet], row - 1, BALANCE) != expected
        });
        assert_eq!(wrong, None, "first wrong link of {} {when}", self.name);
    }

    fn set_amount(&self, sheets: &mut Sheets, link: usize, amount: f64) {
        let (sheet, row) = self.place(link);
        sheets
            .store
            .set_number(sheets.ids[sheet], row - 1, AMOUNT, amount, 0);
        sheets.store.commit_sources();
    }
}

#[test]
fn a_chain_calculates_at_any_length() {
    for chain in CHAINS {
        for iterates in [false, true] {
            let mut sheets = chain.enter();
            assert!(sheets.store.set_iterative_calculation(iterates, 100, 0.001));
            sheets.store.commit_sources();
            chain.assert_balances(&sheets, |_| 0.0, "on load");

            chain.set_amount(&mut sheets, 0, 3.0);
            chain.assert_balances(&sheets, |_| 2.0, "after its first amount changed");

            chain.set_amount(&mut sheets, LINKS - 1, 5.0);
            let last = |link| if link == LINKS - 1 { 6.0 } else { 2.0 };
            chain.assert_balances(&sheets, last, "after its last amount changed");
        }
    }
}

#[test]
fn a_spill_reads_the_end_of_a_chain() {
    for formula in [
        "=SEQUENCE(2)+B3000",
        "=SORT(B2999:B3000)+1",
        "=B2999:B3000+1",
    ] {
        for runs_up in [false, true] {
            let chain = Chain {
                runs_up,
                ..down("a chain", |row, previous| format!("={previous}+$A{row}"))
            };

            let mut sheets = chain.enter();
            let sheet = sheets.ids[0];
            sheets.store.set_formula(sheet, 0, 3, formula, 0);
            sheets.store.commit_sources();
            chain.assert_balances(&sheets, |_| 0.0, formula);

            let spilled = [0, 1].map(|row| number(&sheets.store, sheet, row, 3));
            let expected = match (runs_up, formula.starts_with("=SEQ")) {
                (false, true) => [3_001.0, 3_002.0],
                (false, false) => [3_000.0, 3_001.0],
                (true, false) if formula.starts_with("=B") => [3.0, 2.0],
                (true, _) => [2.0, 3.0],
            };
            assert_eq!(spilled, expected, "{formula}, runs up: {runs_up}");
        }
    }
}

#[test]
fn a_chain_read_at_runtime_runs_each_formula_a_few_times() {
    let chain = CHAINS
        .iter()
        .find(|chain| chain.name == "INDIRECT to the cell below")
        .expect("listed");
    let mut sheets = chain.enter();
    let runs = evaluations(|| {
        sheets.store.commit_sources();
    });
    // To find the cell it lacks, for its reader, and as a possible spill.
    assert!(runs <= 3 * LINKS, "{runs} runs of {LINKS} formulas");
}

#[test]
fn a_formula_that_waits_does_not_repeat_its_host_calls() {
    use crate::eval::custom::{CustomFunction, CustomImplementation};
    use std::cell::Cell;
    use std::rc::Rc;

    let calls = Rc::new(Cell::new(0));
    let counted = Rc::clone(&calls);
    let implementation: CustomImplementation = Rc::new(move |arguments, _| {
        counted.set(counted.get() + 1);
        arguments[0].values().next().expect("a value")
    });
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, 4);
    let function = CustomFunction {
        implementation,
        volatile: false,
    };
    assert!(store.insert_custom_function("ASK", function));
    store.set_number(sheet, 0, 3, 7.0, 0);
    // Each reads the next at runtime, before that one has a result.
    let formulas = [
        "=ASK(1)+INDIRECT(\"B1\")+ASK(2)",
        "=ASK(3)+INDIRECT(\"C1\")",
        "=ASK(4)+INDIRECT(\"D1\")",
    ];
    for (column, formula) in formulas.into_iter().enumerate() {
        store.set_formula(sheet, 0, column, formula, 0);
    }
    store.commit_sources();
    let shown = [0, 1, 2].map(|column| number(&store, sheet, 0, column));
    assert_eq!(shown, [17.0, 14.0, 11.0]);
    assert_eq!(calls.get(), 4);
}

/// The ways in which functions take the range `@`. `~` begins before the changed cells.
const RANGE_ARGUMENTS: [&str; 20] = [
    "@",
    "~",
    "@,1",
    "1,@",
    "@,@",
    "@,1,1",
    "1,@,@",
    "6,@,0",
    "6,@,@",
    "@,\">5\"",
    "@,\">5\",@",
    "@,@,\">5\"",
    "\",\",TRUE,@",
    "9,@",
    "9,4,@",
    "@,1,1,1",
    "1,1,@",
    "@,LAMBDA(x,SUM(x))",
    "0,@,LAMBDA(a,b,a+b)",
    "@,6,@,1",
];

/// Readers of the same ranges, so that each finds what the pass kept for another one.
const READERS_BESIDE: [(usize, &str); 4] = [
    (4, "=SUM(A5:A7)"),
    (5, "=LARGE(A5:A7,1)"),
    (6, "=MATCH(6,A5:A7,0)"),
    (7, "=SUM(A1:A7)"),
];

/// Every function over the range, in every way that it could take one. Not those that
/// give random numbers or the time, or ask for the formula of a cell.
fn formulas_over_a_range() -> Vec<String> {
    let left_out = [
        "RAND",
        "RANDARRAY",
        "RANDBETWEEN",
        "NOW",
        "TODAY",
        "ISFORMULA",
        "FORMULATEXT",
    ];
    let names = calc::function_names();
    names
        .iter()
        .filter(|name| !left_out.contains(&name.as_str()))
        .flat_map(|name| {
            RANGE_ARGUMENTS.map(|arguments| {
                let ranges = arguments.replace('@', "A5:A7").replace('~', "A1:A7");
                format!("=VSTACK({name}({ranges}),1)")
            })
        })
        .collect()
}

fn shown_by_readers(store: &CellStore, sheet: u32) -> Vec<String> {
    let spilled = (0..19).map(|row| shown(store, sheet, row, 1));
    let beside = READERS_BESIDE.map(|(column, _)| shown(store, sheet, 0, column));
    spilled.chain(beside).collect()
}

/// What `formula` in B1 and the readers beside it show, when the spill of A1 first has
/// the size `rows`, then `change` rows more, then `rows` again, all in one calculation.
fn read_while_cells_change(
    formula: &str,
    (rows, change): (usize, i32),
    in_pages: bool,
) -> Vec<String> {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 40);
    if in_pages {
        store.convert_sheet_to_local_paged(SheetHandle::from_raw(sheet));
    }

    let size = format!("=SEQUENCE({rows}+SUM(INDIRECT(\"C21:C22\"))+SUM(INDIRECT(\"D21:D22\")))");
    store.set_formula(sheet, 0, 0, &size, 0);
    store.set_formula(sheet, 19, 2, &format!("=SEQUENCE(2,1,0,{change})"), 0);
    store.set_formula(sheet, 19, 3, &format!("=SEQUENCE(2,1,0,{})", -change), 0);
    store.set_formula(sheet, 0, 1, formula, 0);
    for (column, beside) in READERS_BESIDE {
        store.set_formula(sheet, 0, column, beside, 0);
    }
    store.commit_sources();
    shown_by_readers(&store, sheet)
}

/// A spill empties and fills cells within one calculation, after B1 has read them. For
/// every function, B1 has to show the same as over typed numbers, however it reads the
/// range, also where the sheet is kept in pages.
#[test]
fn every_reader_of_a_range_notices_cells_that_change_late() {
    let formulas = formulas_over_a_range();
    let mut wrong = Vec::new();
    let mut compared = 0;
    for size in [(7, -4), (3, 4)] {
        let mut typed = CellStore::new();
        let numbers = typed.add_sheet(8, 40);
        for row in 0..size.0 {
            typed.set_number(numbers, row, 0, f64_from_usize(row + 1), 0);
        }
        for (column, beside) in READERS_BESIDE {
            typed.set_formula(numbers, 0, column, beside, 0);
        }

        for formula in &formulas {
            typed.set_formula(numbers, 0, 1, formula, 0);
            typed.commit_sources();
            let expected = shown_by_readers(&typed, numbers);
            if expected[0].starts_with('#') {
                continue;
            }

            compared += 2;
            wrong.extend([false, true].into_iter().filter_map(|in_pages| {
                let late = read_while_cells_change(formula, size, in_pages);
                (late != expected)
                    .then(|| format!("{formula}, {size:?}, pages {in_pages}: {late:?}"))
            }));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {compared}: {wrong:#?}",
        wrong.len()
    );
    assert!(compared > 4_000, "only {compared} formulas gave a result");
}

/// What `reader` shows in G1, after A1 read with `first` and then `spill` ran in D1.
fn shown_after_a_late_spill(first: &str, spill: &str, reader: &str) -> String {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 40);
    let size = format!("=SEQUENCE(1+IFERROR({first},0))");
    store.set_formula(sheet, 0, 0, &size, 0);
    store.set_formula(sheet, 0, 3, spill, 0);
    store.set_formula(sheet, 0, 6, reader, 0);
    store.commit_sources();
    shown(&store, sheet, 0, 6)
}

/// A1 reads D2:D4 while they are empty, then D1 fills them, then G1 reads them for the
/// first time, once as a spill and once not. What the pass kept for A1 must not reach it.
#[test]
fn a_second_reader_gets_nothing_kept_from_before_a_spill() {
    let readers = [
        ("SUM(D2:D4)", "9"),
        ("LARGE(D2:D4,1)", "4"),
        ("MATCH(3,D2:D4,0)", "2"),
        ("VLOOKUP(3,D2:D4,1,FALSE)", "3"),
        ("SUMPRODUCT(D2:D4,D2:D4)", "29"),
    ];
    for (first, _) in readers {
        for (second, expected) in readers {
            let as_spill = format!("=SEQUENCE(2,1,{second})");
            for spill in [
                "=SEQUENCE(4)",
                "=SEQUENCE(4+H3)",
                "=SEQUENCE(4+N(INDIRECT(\"H3\")))",
            ] {
                let results = [&format!("={second}"), &as_spill]
                    .map(|reader| shown_after_a_late_spill(first, spill, reader));
                assert_eq!(results, [expected; 2], "{first}, {second}, {spill}");
            }
        }
    }
}

/// Excel 16's results. Only `J1` is a loop, as OFFSET returns `J1` itself.
#[test]
fn offset_does_not_read_the_cell_it_starts_from() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(10, 3);
    for (row, value) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    for (row, value) in [(1, 5.0), (2, 6.0)] {
        store.set_number(sheet, row, 5, value, 0);
    }
    let formulas = [
        (2, "=OFFSET(D1,0,-3)"),
        (3, "=C1+1"),
        (4, "=ROWS(OFFSET(E1,0,0,3))"),
        (5, "=SUM(OFFSET(F1,1,0,2))"),
        (9, "=OFFSET(J1,0,0)+A1"),
    ];
    for (column, formula) in formulas {
        store.set_formula(sheet, 0, column, formula, 0);
    }
    store.commit_sources();
    let shown = |store: &CellStore| formulas.map(|(column, _)| number(store, sheet, 0, column));
    assert_eq!(shown(&store), [1.0, 2.0, 3.0, 11.0, 0.0]);

    store.set_number(sheet, 0, 0, 10.0, 0);
    store.set_number(sheet, 1, 5, 50.0, 0);
    store.commit_sources();
    assert_eq!(shown(&store), [10.0, 11.0, 3.0, 56.0, 0.0]);
}

/// Excel 16's results: a range or a name that holds the formula's own cell is
/// only an address too.
#[test]
fn offset_does_not_read_the_range_it_starts_from() {
    for (formula, expected) in [
        ("=SUM(OFFSET(A1:D5,0,1,1,1))", 10.0),
        ("=SUM(OFFSET(D3:D4,0,-2,1,1))", 30.0),
        ("=SUM(OFFSET(Around,0,1,1,1))", 10.0),
        ("=SUM(OFFSET(Own,0,-2,1,1))", 30.0),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 5);
        store.set_sheet_name(sheet, "data", "Data");
        for (row, value) in [10.0, 20.0, 30.0, 40.0, 50.0].into_iter().enumerate() {
            store.set_number(sheet, row, 1, value, 0);
        }
        assert!(store.set_named_formula("Around", -1, "=Data!$A$1:$D$5"));
        assert!(store.set_named_formula("Own", -1, "=Data!$D$3"));
        store.set_formula(sheet, 2, 3, formula, 0);
        store.commit_sources();
        assert_eq!(number(&store, sheet, 2, 3), expected, "{formula}");
        assert!(store.circular_references().is_empty(), "{formula}");
    }
}

#[test]
fn offset_from_a_spill_reads_its_new_values() {
    for spill_first in [true, false] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 3);
        store.set_number(sheet, 0, 3, 1.0, 0);
        let mut formulas = [
            (0, "=SEQUENCE(3,1,D1)"),
            (1, "=OFFSET(A1,2,0)"),
            (2, "=SUM(OFFSET(A1,0,0,3))"),
        ];
        if !spill_first {
            formulas.reverse();
        }
        for (column, formula) in formulas {
            store.set_formula(sheet, 0, column, formula, 0);
        }
        store.commit_sources();
        let shown = |store: &CellStore| [1, 2].map(|column| number(store, sheet, 0, column));
        assert_eq!(shown(&store), [3.0, 6.0], "spill first: {spill_first}");

        store.set_number(sheet, 0, 3, 11.0, 0);
        store.commit_sources();
        assert_eq!(shown(&store), [13.0, 36.0], "spill first: {spill_first}");
    }
}
