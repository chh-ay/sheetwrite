//! Chains of formulas, each reading the one before: a running balance has as
//! many links as rows.

use super::*;

/// Far more links than one formula may nest, and than a test thread's stack
/// holds.
const LINKS: usize = 3_000;
const AMOUNT: usize = 0;
const BALANCE: usize = 1;

struct Chain {
    name: &'static str,
    /// The formula of `row`, which adds the amount beside it to `previous`.
    link: fn(row: usize, previous: &str) -> String,
    /// Whether the last row holds the first link.
    runs_up: bool,
    /// Whether links alternate between two sheets.
    changes_sheets: bool,
}

const fn down(name: &'static str, link: fn(usize, &str) -> String) -> Chain {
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
        format!("=OFFSET($B{row},-1,0)+$A{row}")
    }),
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
            let formula = if link == 0 {
                format!("=$A{row}")
            } else {
                let (before, above) = self.place(link - 1);
                let sheet_name = ["One", "Two"][before];
                let previous = if self.changes_sheets {
                    format!("{sheet_name}!$B{above}")
                } else {
                    format!("$B{above}")
                };
                (self.link)(row, &previous)
            };
            store.set_formula(ids[sheet], row - 1, BALANCE, &formula, 0);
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
