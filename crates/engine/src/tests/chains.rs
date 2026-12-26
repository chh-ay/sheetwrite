//! Chains of formulas, each reading the one before: a running balance has as
//! many links as rows.

use super::*;
use crate::custom_function::CustomFunction;
use crate::custom_function::CustomImplementation;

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
    use crate::calculate::custom::CustomFunction;
    use crate::calculate::custom::CustomImplementation;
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

/// E1 and F1 iterate while A1 waits for D1, and F1 reads A1 only after a few
/// rounds.
#[test]
fn a_loop_that_grows_while_a_formula_waits_for_it_ends() {
    for (first, expected) in [
        (
            "=INDIRECT(\"C1\")+INDIRECT(\"D1\")",
            [100.0, 99.0, 99.0, 99.0],
        ),
        ("=INDIRECT(\"D1\")", [99.0, 99.0, 99.0, 99.0]),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(7, 1);
        assert!(store.set_iterative_calculation(true, 100, 0.001));
        store.set_number(sheet, 0, 6, 1.0, 0);
        let formulas = [
            (0, first),
            (3, "=INDIRECT(\"E1\")"),
            (4, "=INDIRECT(\"F1\")+1"),
            (5, "=IF(E1>5,INDIRECT(\"A1\"),0)+E1"),
        ];
        for (column, formula) in formulas {
            store.set_formula(sheet, 0, column, formula, 0);
        }
        store.set_formula(sheet, 0, 2, "=INDIRECT(\"G1\")", 0);
        store.commit_sources();
        let shown = formulas.map(|(column, _)| number(&store, sheet, 0, column));
        assert_eq!(shown, expected, "{first}");
    }
}

/// C4 and E6 iterate and read all other formulas. E9 reads C6 before C6 has
/// joined that loop, and the text in F7 reaches C6 only later.
#[test]
fn a_formula_follows_the_loop_it_reads_until_it_settles() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(6, 10);
    assert!(store.set_iterative_calculation(true, 100, 0.001));
    store.set_string(sheet, 6, 5, "a", 0);
    let formulas = [
        (3, 2, "=IF(ISNUMBER(E7),1,SUM(B5:E9)&\"\")"),
        (4, 1, "=OFFSET(A3,2,2)+INDIRECT(\"F7\")"),
        (5, 2, "=INDIRECT(\"B9\")+INDIRECT(\"B7\")"),
        (5, 4, "=SUM(INDIRECT(\"D5:F9\"))+C4"),
        (8, 1, "=INDIRECT(\"D1\")+SUM(INDIRECT(\"C6:F10\"))"),
        (8, 4, "=MOD(N(INDIRECT(\"C6\")),7)"),
    ];
    for (row, column, formula) in formulas {
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.commit_sources();
    for (row, column, formula) in formulas {
        assert_eq!(shown(&store, sheet, row, column), "#VALUE!", "{formula}");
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

/// C1 reads A1 back, but A1 reads C1 only when B1 is not 1.
#[test]
fn a_loop_through_a_branch_not_taken_is_no_loop() {
    for iterates in [false, true] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, 1);
        assert!(store.set_iterative_calculation(iterates, 100, 0.001));
        store.set_number(sheet, 0, 3, 1.0, 0);
        let formulas = [
            "=IF(INDIRECT(\"B1\")=1,5,INDIRECT(\"C1\"))",
            "=INDIRECT(\"D1\")",
            "=INDIRECT(\"A1\")+1",
        ];
        for (column, formula) in formulas.into_iter().enumerate() {
            store.set_formula(sheet, 0, column, formula, 0);
        }
        store.commit_sources();
        let shown = [0, 1, 2].map(|column| number(&store, sheet, 0, column));
        assert_eq!(shown, [5.0, 1.0, 6.0], "iterates {iterates}");
    }
}
