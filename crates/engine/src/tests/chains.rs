//! Chains of formulas, each reading the one before: a running balance has as
//! many links as rows.

use super::*;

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

/// E1 and F1 iterate while A1 waits for D1, and F1 reads A1 only after a few
/// rounds. The values are Excel's, 16.0 build 20625, with the formulas typed one
/// after the other: 100 rounds when F1 closes the loop and 100 more for C1.
#[test]
fn a_loop_that_grows_while_a_formula_waits_for_it_ends() {
    const EXCEL: [f64; 4] = [
        6.032_012_245_012_549e32,
        8.840_343_616_618_79e32,
        1.295_615_328_442_192_4e33,
        1.898_816_552_943_447_4e33,
    ];
    for first in ["=INDIRECT(\"C1\")+INDIRECT(\"D1\")", "=INDIRECT(\"D1\")"] {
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
        for (column, formula) in formulas.into_iter().chain([(2, "=INDIRECT(\"G1\")")]) {
            store.set_formula(sheet, 0, column, formula, 0);
            store.commit_sources();
        }

        let shown = formulas.map(|(column, _)| number(&store, sheet, 0, column));
        let is_same = |(ours, excel): (&f64, &f64)| (ours / excel - 1.0).abs() < 1e-12;
        assert!(shown.iter().zip(&EXCEL).all(is_same), "{first}: {shown:?}");
    }
}

type TypedCell = (usize, usize, &'static str);

fn enter(store: &mut CellStore, sheet: u32, typed: &[TypedCell]) {
    for &(row, column, formula) in typed {
        store.set_formula(sheet, row, column, formula, 0);
    }
    store.commit_sources();
}

/// C4 would fill D5, which B11 reads, if D4 didn't block it. The values are Excel's,
/// 16.0 build 20625, in both orders.
#[test]
fn a_loop_that_a_blocked_spill_would_close_shows_what_excel_shows() {
    let typed: [TypedCell; 5] = [
        (10, 1, "=SEQUENCE(IF(ISERROR(D5),1,3),1,N(B3))"),
        (9, 5, "=INDIRECT(\"F3:G5\")"),
        (3, 6, "=A10:B11*2"),
        (3, 2, "=INDIRECT(\"C4:D5\")"),
        (3, 3, "=IFERROR(SUM(F10#),-1)"),
    ];
    let backwards: Vec<TypedCell> = typed.iter().rev().copied().collect();
    for (order, count) in [(&typed[..], 5), (&typed, 1), (&backwards, 1)] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 14);
        assert!(store.set_iterative_calculation(true, 100, 0.001));
        for cells in order.chunks(count) {
            enter(&mut store, sheet, cells);
        }

        let values = [(10, 1), (11, 1), (12, 1), (3, 2), (3, 3), (9, 5), (3, 6)]
            .map(|(row, column)| shown(&store, sheet, row, column));
        assert_eq!(
            values,
            ["0", "1", "2", "#SPILL!", "0", "0", "0"],
            "{order:?}"
        );
    }
}

/// Several spills of each sheet want the same cells, so while the loops iterate, what
/// they show also depends on who had the cells first.
const CONTESTED_LOOPS: [&[TypedCell]; 6] = [
    &[
        (1, 0, "=SORT(D4:E5)"),
        (0, 1, "=A3:A4+1"),
        (2, 3, "=SEQUENCE(COUNTA(A2:C5))"),
    ],
    &[
        (0, 1, "=EXPAND(E7,COUNTA(B1:D3),1,0)"),
        (0, 2, "=TAKE(A2:A4,IF(B2>2,1,3))"),
        (2, 1, "=TRANSPOSE(E5:E6)"),
    ],
    &[
        (3, 4, "=HSTACK(B3:B4,B1:B5)"),
        (0, 1, "=F5:F9+1"),
        (1, 0, "=SEQUENCE(IF(ISERROR(F3#),2,1),IF(ISERROR(E7#),2,1))"),
    ],
    &[
        (1, 0, "=TRANSPOSE(C4:C6)"),
        (
            2,
            0,
            "=INDIRECT(\"C\"&IF(ISERROR(E8#),2,1)&\":A\"&COUNTA(A2:C3))",
        ),
        (2, 3, "=SORT(A2:B3)"),
        (3, 2, "=INDIRECT(\"A\"&COUNT(E1:E3)+1)"),
        (3, 0, "=TRANSPOSE(C3:C5)"),
    ],
    // Each formula that waits for the others would try E8 again, and each try fails.
    &[
        (5, 3, "=SUM(A5#)"),
        (4, 4, "=IF(C2>1,D1:D3,F7)"),
        (5, 4, "=COUNTIF(E1:E4,\">1\")"),
        (5, 2, "=SORT(D5:F6)"),
        (7, 4, "=VSTACK(E8#,D1)"),
        (2, 0, "=SEQUENCE(COUNTA(C5:E7),COUNTA(C5:E8))"),
        (2, 5, "=TAKE(C5:C7,2)"),
        (0, 3, "=INDEX(A3:A6,MAX(1,MIN(4,SUM(F4:F7))))"),
        (6, 5, "=3"),
        (2, 4, "=C5+1"),
        (4, 0, "=SORT(D4:F7)"),
    ],
    &[
        (3, 4, "=D2#"),
        (4, 4, "=F4#"),
        (3, 1, "=INDIRECT(\"D\"&IFERROR(E2,2)&\":C\"&COUNT(E1:E5)+1)"),
        (3, 5, "=IF(E4>1,D1:D5,C2)"),
        (2, 3, "=TRANSPOSE(E1:E5)"),
        (1, 4, "=C3:C7+1"),
    ],
];

const LOOP_SHEETS: [&[TypedCell]; 19] = [
    &[
        (3, 1, "=INDIRECT(\"E\"&IF(ISERROR(B8#),2,1))"),
        (0, 1, "=HSTACK(A3:A6,A2:A6)"),
        (1, 2, "=OFFSET(C3,0,0,COUNT(B2:B6)+1,1)"),
        (6, 3, "=IFERROR(E5/A6,1)"),
        (3, 0, "=OFFSET(D7,0,0,IF(B1>2,1,3),1)"),
    ],
    &[
        (1, 1, "=SUM(OFFSET(A9,1,0,2,1))"),
        (1, 2, "=D3+H3"),
        (1, 3, "=SEQUENCE(3)+C2*0"),
        (2, 7, "=IF(B2>1,C2,B2)"),
        (8, 0, "=SEQUENCE(2,1,5,0)"),
    ],
    &[(3, 0, "=OFFSET(B1,0,0,COUNT(A4:B5)+1,1)")],
    &[
        (2, 3, "=SEQUENCE(3)+A3*0+F4"),
        (2, 0, "=D4+F4"),
        (2, 1, "=INDIRECT(\"C10\")"),
        (8, 2, "=SEQUENCE(2)+F4"),
        (3, 5, "=IF(B3=5,7,A3)"),
    ],
    &[
        (1, 0, "=H3"),
        (2, 5, "=IF(D9>1,A2,D9)"),
        (1, 7, "=SEQUENCE(2)+A2+F3"),
        (7, 3, "=SEQUENCE(2)+F3"),
    ],
    &[
        (4, 2, "=E7:F10*2"),
        (8, 4, "=INDIRECT(\"F11:F12\")"),
        (10, 5, "=C7:C7*2"),
        (1, 7, "=B8:B8*2"),
        (5, 4, "=INDIRECT(\"D5:E8\")"),
        (7, 1, "=SEQUENCE(MOD(SUM(F11:F14),3)+1,1)"),
    ],
    &[
        (2, 2, "=INDIRECT(\"B4:C6\")"),
        (5, 1, "=OFFSET(D1,0,0,IF(ISERROR(B6),1,3),1)"),
        (5, 2, "=SORT(D4:E5)"),
    ],
    &[
        (2, 5, "=SEQUENCE(COUNT(D7:E8)+1,1,N(D5))"),
        (3, 4, "=SORT(D2:E5)"),
        (4, 3, "=SEQUENCE(MOD(SUM(A10:B11),3)+1,1)"),
        (7, 0, "=INDIRECT(\"E2:F5\")"),
    ],
    &[
        (3, 0, "=INDIRECT(\"F11:G12\")"),
        (9, 6, "=SEQUENCE(3,1,N(H1))"),
        (10, 5, "=MAX(A4:A4)"),
    ],
    &[
        (8, 6, "=SEQUENCE(COUNT(C8:D9)+1)"),
        (4, 7, "=OFFSET(F2,0,0,MOD(SUM(F10:G13),3)+1,1)"),
        (6, 2, "=SEQUENCE(3,1,N(H5))"),
        (5, 7, "=H1+1"),
    ],
    &[
        (6, 4, "=SUMIFS(A1:A5,B1:B5,\">1\")"),
        (2, 0, "=UNIQUE(A6:B9)"),
        (8, 0, "=OFFSET(D5,0,0,COUNT(D5:E7),1)"),
    ],
    &[
        (3, 2, "=FILTER(C4:C6,{1;1;0;1;1;0})"),
        (2, 4, "=SEQUENCE(COUNT(B7:C9))"),
        (4, 2, "=SEQUENCE(1+COUNTIF(E3:E7,\">2\"))"),
        (7, 1, "=SUM(B3:C7)"),
        (4, 3, "=UNIQUE(G13:H14)"),
    ],
    &[
        (1, 3, "=FILTER(A3:A5,{1;1;0;1;1;0})"),
        (7, 0, "=INDIRECT(\"E\"&COUNT(A2:A5))"),
        (5, 4, "=IFERROR(A8/E2,0)"),
        (2, 0, "=SORT(C1:D5)"),
        (0, 5, "=OFFSET(D5,0,1,2,1)"),
    ],
    &[
        (6, 3, "=SORT(E3:F5)"),
        (1, 4, "=SEQUENCE(COUNT(E7:F9))"),
        (3, 3, "=E7:F9*2"),
        (7, 5, "=OFFSET(D3,COUNT(C4:C8),0)"),
    ],
    &[
        (0, 0, "=SEQUENCE(3)+B1*0+D1"),
        (0, 1, "=A2"),
        (0, 3, "=IF(A2>5,C1,B1)"),
    ],
    &[
        (1, 4, "=SORT(D3:E4)"),
        (2, 7, "=IF(F2>1,E2,F2)"),
        (1, 3, "=SEQUENCE(2)+E2*0+H3"),
        (9, 6, "=SEQUENCE(2)+H3"),
        (1, 5, "=INDIRECT(\"G11\")"),
    ],
    &[
        (3, 0, "=SEQUENCE(2)+B4*0"),
        (3, 1, "=A5+E5"),
        (4, 4, "=IF(H8>1,B4,H8)"),
        (5, 6, "=SEQUENCE(IF(ISERROR(E13),1,3),2)"),
        (6, 7, "=SEQUENCE(2,1,5,0)"),
    ],
    &[
        (3, 2, "=SEQUENCE(MOD(SUM(A1:B4),3)+1)"),
        (2, 1, "=INDIRECT(\"B11:C14\")"),
        (4, 3, "=C4+1"),
        (3, 1, "=SEQUENCE(3)+H4*0+D5"),
        (3, 7, "=B5"),
    ],
    // E1 needs D4's cells to reach E4, and D4 needs E4.
    &[
        (3, 3, "=INDIRECT(\"B4:C7\")"),
        (4, 6, "=D4+1"),
        (3, 7, "=A5+G5"),
        (0, 4, "=SEQUENCE(COUNT(D5:D7)+1,2)"),
        (6, 1, "=SEQUENCE(IF(H4=0,2,3),1,5,0)"),
    ],
];

/// The spill's loop asks for a formula beside it, whose own loop is never final.
#[test]
fn a_loop_through_a_spill_ends_beside_one_that_iterates() {
    let sheets: [&[TypedCell]; 2] = [
        &[
            (2, 2, "=MAX(B2:C4)"),
            (3, 1, "=IF(C3>1,H3,C3)"),
            (2, 7, "=F4"),
            (2, 5, "=SEQUENCE(2)+H3+B4"),
        ],
        &[
            (1, 4, "=N(INDIRECT(\"E2\"))+1"),
            (1, 3, "=SEQUENCE(2,1,N(G13))"),
            (12, 6, "=SORT(D2:E4)"),
        ],
    ];
    for formulas in sheets {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 14);
        assert!(store.set_iterative_calculation(true, 60, 0.0001));
        for cells in formulas.chunks(1) {
            enter(&mut store, sheet, cells);
        }

        for &(row, column, formula) in formulas {
            assert_ne!(shown(&store, sheet, row, column), "", "{formula}");
        }
    }
}

/// All that a sheet shows, and the cells of each loop.
#[derive(Debug, PartialEq)]
struct Shown {
    values: Vec<String>,
    loops: Vec<u32>,
}

/// What a sheet shows after `typed` was entered `count` cells at a time.
fn loops_shown(typed: &[TypedCell], count: usize, iterates: bool) -> Shown {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 14);
    assert!(store.set_iterative_calculation(iterates, 60, 0.0001));
    for cells in typed.chunks(count) {
        enter(&mut store, sheet, cells);
    }

    let cells = (0..14).flat_map(|row| (0..8).map(move |column| (row, column)));
    let values = cells.map(|(row, column)| shown(&store, sheet, row, column));
    Shown {
        values: values.collect(),
        loops: store.circular_references(),
    }
}

/// A group only says which formulas start again together, so one of all formulas
/// changes nothing. And a pass that gives up still ends.
#[test]
fn groups_of_formulas_never_show() {
    for formulas in LOOP_SHEETS.into_iter().chain(CONTESTED_LOOPS) {
        let expected = loops_shown(formulas, formulas.len(), false);
        eval::LOOP_TRIAL.set(eval::LoopTrial::OneGroup);
        let in_one = loops_shown(formulas, formulas.len(), false);
        eval::LOOP_TRIAL.set(eval::LoopTrial::GivesUp);
        for iterates in [false, true] {
            loops_shown(formulas, 1, iterates);
        }
        eval::LOOP_TRIAL.set(eval::LoopTrial::Off);
        assert_eq!(in_one, expected, "{formulas:?}");
    }
}

/// What starts again with a loop has to be enough, so more changes nothing. And without
/// a loop, nothing has to.
#[test]
fn starting_more_formulas_again_shows_the_same() {
    for formulas in LOOP_SHEETS.into_iter().chain(CONTESTED_LOOPS) {
        for count in [1, 2, formulas.len()] {
            let expected = loops_shown(formulas, count, false);
            for trial in [eval::LoopTrial::Wider, eval::LoopTrial::AlwaysFresh] {
                eval::LOOP_TRIAL.set(trial);
                let more = loops_shown(formulas, count, false);
                eval::LOOP_TRIAL.set(eval::LoopTrial::Off);
                assert_eq!(more, expected, "{count} at a time: {formulas:?}");
            }
        }
    }
}

/// Loops through spills whose size follows from the loop.
#[test]
fn loops_through_spills_end_and_show_the_same_however_they_are_typed() {
    let sheets = LOOP_SHEETS.into_iter().chain(CONTESTED_LOOPS);
    for (formulas, iterates) in sheets.flat_map(|sheet| [(sheet, false), (sheet, true)]) {
        let backwards: Vec<TypedCell> = formulas.iter().rev().copied().collect();
        let [at_once, one_by_one, last_first] =
            [(formulas, formulas.len()), (formulas, 1), (&backwards, 1)]
                .map(|(typed, count)| loops_shown(typed, count, iterates));
        // A document is opened at once, and may list its cells in any order.
        let mut in_rows = backwards.clone();
        in_rows.sort_by_key(|&(row, column, _)| (row, column));
        for listed in [&backwards, &in_rows] {
            let opened = loops_shown(listed, listed.len(), iterates);
            assert_eq!(at_once, opened, "{iterates}, listed {listed:?}");
        }
        if !iterates || !CONTESTED_LOOPS.contains(&formulas) {
            assert_eq!(at_once, one_by_one, "{iterates}, {formulas:?}");
        }
        // While they iterate, a few loops still depend on what was typed first.
        if !iterates {
            assert_eq!(at_once, last_first, "last first, {formulas:?}");
        }
    }
}

/// H1 closes a loop through a spill that would fill the cell below it. The loop keeps it
/// from doing so, and the formula that reads that cell still belongs to the loop.
#[test]
fn what_reads_a_cell_that_a_loop_keeps_empty_belongs_to_it() {
    let sheets: [[TypedCell; 4]; 2] = [
        [
            (0, 1, "=IF($H$1,B1#,B1:E3)"),
            (0, 2, "=F2+1"),
            (0, 3, "=SUM(D1:F2)"),
            (0, 5, "=SEQUENCE(2,1,SUM(B1#),0)"),
        ],
        [
            (0, 0, "=D2+1"),
            (0, 2, "=SUM(B1:E3)"),
            (0, 3, "=SEQUENCE(2,1,IF($H$1,SUM(D1#),C1+1),0)"),
            (0, 4, "=INDEX(A1:A3,1)"),
        ],
    ];
    for formulas in sheets {
        let opened = [formulas.as_slice(), &[(0, 7, "=0")]].concat();
        let edited = [formulas.as_slice(), &[(0, 7, "=1"), (0, 7, "=0")]].concat();
        assert_eq!(
            loops_shown(&edited, 5, false),
            loops_shown(&opened, 5, false),
            "{formulas:?}"
        );
    }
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
            typed.set_number(numbers, row, 0, (row + 1) as f64, 0);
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
                let results = [&format!("={second}"), &as_spill].map(|reader| {
                    let mut store = CellStore::new();
                    let sheet = store.add_sheet(8, 40);
                    let size = format!("=SEQUENCE(1+IFERROR({first},0))");
                    store.set_formula(sheet, 0, 0, &size, 0);
                    store.set_formula(sheet, 0, 3, spill, 0);
                    store.set_formula(sheet, 0, 6, reader, 0);
                    store.commit_sources();
                    shown(&store, sheet, 0, 6)
                });
                assert_eq!(results, [expected; 2], "{first}, {second}, {spill}");
            }
        }
    }
}

/// As recorded in Excel, in each order of typing and opened again. A spill that reads its
/// own value has no size, so a formula that reads the cell below it is in no loop.
#[test]
fn loops_through_spills_are_those_that_excel_reports() {
    type Case = (&'static [TypedCell], [&'static str; 6], &'static [u32]);
    let cases: [Case; 3] = [
        (
            &[
                (0, 3, "=1"),
                (0, 2, "=A2"),
                (0, 1, "=D3+1"),
                (0, 0, "=SEQUENCE(SUM(A1:E1))"),
            ],
            ["0", "1", "0", "1", "", ""],
            &[1, 0, 0, 0],
        ),
        (
            &[
                (0, 2, "=3"),
                (0, 3, "=SUM(A2:B2)+1"),
                (0, 1, "=SEQUENCE(SUM(B1:E1))"),
            ],
            ["", "0", "3", "1", "", ""],
            &[1, 0, 0, 1],
        ),
        (
            &[
                (0, 4, "=SEQUENCE(2,1,SUM(F2:F3),0)"),
                (0, 5, "=SEQUENCE(2,1,INDEX(E1:E3,2),0)"),
            ],
            ["", "", "", "", "0", "0"],
            &[2, 0, 0, 4, 0, 0, 5],
        ),
    ];
    for (formulas, values, loops) in cases {
        for typed in orders(formulas) {
            for count in [1, typed.len()] {
                let mut store = CellStore::new();
                let sheet = store.add_sheet(8, 14);
                for cells in typed.chunks(count) {
                    enter(&mut store, sheet, cells);
                }
                let row = [0, 1, 2, 3, 4, 5].map(|column| shown(&store, sheet, 0, column));
                assert_eq!(row, values, "{count} at a time: {typed:?}");
                assert_eq!(store.circular_references(), loops, "{typed:?}");
            }
        }
    }
}

/// Changing C1 has A1 read another cell than before, although no formula changes. The
/// array of A1 stays the same, so nothing tells B1 that a loop closes.
#[test]
fn a_value_that_switches_a_branch_can_close_a_loop() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(5, 4);
    store.set_number(sheet, 0, 2, 0.0, 0);
    let formulas = [
        (0, 0, "=SEQUENCE(2,1,IF(C1,B1,7),0)"),
        (0, 1, "=A2"),
        (0, 3, "=B1+1"),
    ];
    enter(&mut store, sheet, &formulas);
    for (chosen, expected, loops) in [
        (0.0, ["7", "7", "8"], vec![]),
        (1.0, ["0", "0", "1"], vec![2, sheet, 0, 0, sheet, 0, 1]),
        (0.0, ["7", "7", "8"], vec![]),
    ] {
        store.set_number(sheet, 0, 2, chosen, 0);
        store.commit_sources();
        let values = [0, 1, 3].map(|column| shown(&store, sheet, 0, column));
        assert_eq!(values, expected, "C1 {chosen}");
        assert_eq!(store.circular_references(), loops, "C1 {chosen}");
    }
}

/// Excel 16 shows 7 in all of them: a branch that isn't taken reads nothing.
#[test]
fn a_spill_reference_counts_only_in_the_branch_that_is_taken() {
    for formula in [
        "=IF(C1,SUM(A1#),7)",
        "=IF(C1,A1#,7)",
        "=IFERROR(7,A1#)",
        "=CHOOSE(2,A1#,7)",
        "=IFS(TRUE,7,C1,A1#)",
        "=SWITCH(1,1,7,A1#)",
        "=LET(x,7,IF(C1,SUM(A1#),x))",
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(5, 4);
        enter(&mut store, sheet, &[(0, 0, "=A1+1"), (0, 1, formula)]);
        assert_eq!(shown(&store, sheet, 0, 1), "7", "{formula}");
        store.set_number(sheet, 0, 2, 1.0, 0);
        store.commit_sources();
    }
}

fn iterating(rows: usize, rounds: u32) -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, rows);
    assert!(store.set_iterative_calculation(true, rounds, 0.0));
    (store, sheet)
}

/// A1 reads B1 only from the second round on, and B1 leads back to it. Excel 16 shows
/// 4 and 5, whichever was typed first.
#[test]
fn a_loop_that_iterates_takes_in_what_it_reaches_later() {
    let formulas = [
        (0, 0, "=IF(C1,IF(A1=0,1,B1),0)"),
        (0, 1, "=A1+1"),
        (0, 3, "=B1*10"),
    ];
    for typed in orders(&formulas) {
        for count in [1, 3] {
            let (mut store, sheet) = iterating(4, 4);
            for cells in typed.chunks(count) {
                enter(&mut store, sheet, cells);
            }
            store.set_number(sheet, 0, 2, 1.0, 0);
            store.commit_sources();
            let values = [0, 1, 3].map(|column| shown(&store, sheet, 0, column));
            assert_eq!(values, ["4", "5", "50"], "{typed:?}, {count}");
        }
    }
}

/// D1 has no result yet when the third round first reads it. The round goes on after it
/// and is not made twice, so the counter shows the number of rounds.
#[test]
fn a_formula_beside_a_loop_costs_it_no_round() {
    let (mut store, sheet) = iterating(4, 5);
    store.set_number(sheet, 0, 2, 0.0, 0);
    let formulas = [
        (0, 0, "=IF(C1,IF(A1<2,A1+1,A1+1+D1),0)"),
        (0, 3, "=IF(C1,E1,7)"),
        (0, 4, "=C1*0"),
    ];
    enter(&mut store, sheet, &formulas);
    store.set_number(sheet, 0, 2, 1.0, 0);
    store.commit_sources();
    let values = [0, 3, 4].map(|column| shown(&store, sheet, 0, column));
    assert_eq!(values, ["5", "0", "0"]);
}

/// In the second round, each loop reads the one below it for the first time.
#[test]
fn a_chain_of_loops_that_iterate_needs_no_native_stack() {
    const ROWS: usize = 5_000;
    for (links_back, expected) in [(true, "1"), (false, "0")] {
        let (mut store, sheet) = iterating(ROWS + 2, 2);
        store.set_number(sheet, 0, 1, 0.0, 0);
        for row in 1..=ROWS {
            let above = if row == 1 || !links_back {
                "$B$1".to_owned()
            } else {
                format!("A{}", row - 1)
            };
            let formula = format!("=IF({above},IF(A{row}=0,1,A{}),0)", row + 1);
            store.set_formula(sheet, row - 1, 0, &formula, 0);
        }
        store.commit_sources();
        store.set_number(sheet, 0, 1, 1.0, 0);
        store.commit_sources();
        let values = [0, 1, ROWS - 2, ROWS - 1].map(|row| shown(&store, sheet, row, 0));
        assert_eq!(values, [expected, expected, expected, "0"], "{links_back}");
    }
}

/// Both formulas of the loop end at 2, also when only the calculation finds it.
#[test]
fn a_loop_through_a_spill_iterates_however_it_is_found() {
    for back in ["=A1/2+1", "=INDIRECT(\"A1\")/2+1", "=OFFSET(A2,-1,0)/2+1"] {
        let formulas = [(0, 0, "=SEQUENCE(2,1,B1/2+1,1)"), (0, 1, back)];
        for typed in orders(&formulas) {
            for count in [1, 2] {
                let (mut store, sheet) = iterating(4, 100);
                for cells in typed.chunks(count) {
                    enter(&mut store, sheet, cells);
                }
                let values = [(0, 0), (1, 0), (0, 1)].map(|(row, column)| {
                    let value = shown(&store, sheet, row, column);
                    value
                        .parse::<f64>()
                        .map_or(-1.0, |number| (number * 1e6).round() / 1e6)
                });
                assert_eq!(values, [2.0, 3.0, 2.0], "{typed:?}, {count}");
            }
        }
    }
}

/// D1 reads the loop only while E1 has no result. In the second sheet, E1 also
/// names a cell of the loop that it never reads.
#[test]
fn a_formula_beside_a_loop_is_not_taken_for_a_member() {
    for beside in ["=C1-2", "=IF(C1=7,5,A1)"] {
        let formulas = [
            (0, 0, "=SEQUENCE(3)+B1*0+D1"),
            (0, 1, "=A2"),
            (0, 3, "=IF(E1=5,C1,B1)"),
            (0, 4, beside),
        ];
        let backwards: Vec<TypedCell> = formulas.iter().rev().copied().collect();
        for (typed, count) in [(&formulas[..], 4), (&formulas, 1), (&backwards, 1)] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(5, 4);
            store.set_number(sheet, 0, 2, 7.0, 0);
            for cells in typed.chunks(count) {
                enter(&mut store, sheet, cells);
            }
            let values = [0, 1, 3, 4].map(|column| shown(&store, sheet, 0, column));
            assert_eq!(values, ["8", "0", "7", "5"], "{beside}, {count}, {typed:?}");
        }
    }
}

/// All orders of `items`.
fn orders<T: Copy>(items: &[T]) -> Vec<Vec<T>> {
    let Some((&last, others)) = items.split_last() else {
        return vec![Vec::new()];
    };
    let mut found = Vec::new();
    for order in orders(others) {
        for place in 0..=order.len() {
            let mut longer = order.clone();
            longer.insert(place, last);
            found.push(longer);
        }
    }
    found
}

/// The spill in E4 runs last and fills E5, which a formula in or beside the loop
/// reads. C1 is 7. Then what row 1 shows, and the cells of each loop.
#[test]
fn a_late_spill_reaches_a_loop_in_every_order_of_typing() {
    type Case = (&'static [TypedCell], [&'static str; 5], &'static [u32]);
    let cases: [Case; 4] = [
        (
            &[
                (0, 0, "=SEQUENCE(3)+B1*0+D1"),
                (0, 1, "=A2"),
                (0, 3, "=IF(E1=5,C1,B1)"),
                (0, 4, "=INDIRECT(\"E5\")"),
                (3, 4, "=SEQUENCE(2,1,5,0)"),
            ],
            ["8", "0", "7", "7", "5"],
            &[2, 0, 0, 0, 0, 0, 1],
        ),
        (
            &[
                (0, 0, "=SEQUENCE(3)+B1*0+D1"),
                (0, 1, "=A2"),
                (0, 3, "=IF(E1=5,C1,B1)"),
                (0, 4, "=E5"),
                (3, 4, "=SEQUENCE(2,1,5,0)"),
            ],
            ["8", "0", "7", "7", "5"],
            &[2, 0, 0, 0, 0, 0, 1],
        ),
        (
            &[
                (0, 0, "=SEQUENCE(3)+B1*0+D1"),
                (0, 1, "=A2"),
                (0, 3, "=IF(E5=5,C1,B1)"),
                (3, 4, "=SEQUENCE(2,1,5,0)"),
            ],
            ["8", "0", "7", "7", ""],
            &[2, 0, 0, 0, 0, 0, 1],
        ),
        (
            &[
                (0, 0, "=SEQUENCE(3)+B1"),
                (0, 1, "=A2+D1"),
                (0, 3, "=E5+1"),
                (3, 4, "=SEQUENCE(2)+B1"),
            ],
            ["1", "0", "7", "0", ""],
            &[4, 0, 0, 0, 0, 0, 1, 0, 0, 3, 0, 3, 4],
        ),
    ];
    for (formulas, expected, listed) in cases {
        let ways = orders(formulas).into_iter();
        for (typed, step) in ways.flat_map(|typed| [(typed.clone(), 1), (typed, formulas.len())]) {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(5, 8);
            store.set_number(sheet, 0, 2, 7.0, 0);
            for cells in typed.chunks(step) {
                enter(&mut store, sheet, cells);
            }
            let values = [0, 1, 2, 3, 4].map(|column| shown(&store, sheet, 0, column));
            assert_eq!(values, expected, "{step} at a time: {typed:?}");
            assert_eq!(store.circular_references(), listed, "{typed:?}");
        }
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

/// A spill may name one of its own cells where its run doesn't read it.
#[test]
fn a_spill_that_names_its_own_cell_in_an_unused_branch_fills_its_cells() {
    for (formula, expected) in [
        ("=SEQUENCE(IF(D1,2,A1))", ["1", "2"]),
        ("=SEQUENCE(2,1,IF(D1,2,A1),0)", ["2", "2"]),
        ("=SEQUENCE(2,1,IF(D1,2,A2),0)", ["2", "2"]),
        ("=SEQUENCE(2,1,SUM(IF(D1,4,A1:A2))+2,1)", ["6", "7"]),
    ] {
        for iterates in [false, true] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(4, 5);
            store.set_iterative_calculation(iterates, 100, 0.001);
            store.set_formula(sheet, 0, 0, formula, 0);
            let mut loops = Vec::new();
            for branch in [1.0, 0.0, 1.0] {
                store.set_number(sheet, 0, 3, branch, 0);
                store.commit_sources();
                loops.push(store.circular_references());
            }
            let values = [0, 1].map(|row| shown(&store, sheet, row, 0));
            assert_eq!(values, expected, "{formula}, {iterates}");
            let itself = [1, sheet, 0, 0];
            assert_eq!(loops, [&[][..], &itself, &[]], "{formula}, {iterates}");
        }
    }
}

/// The list of loops takes no longer for each formula when all read one range.
#[test]
fn formulas_over_ranges_that_hold_them_are_listed_as_one_loop() {
    const ROWS: usize = 4_000;
    for (range, choice) in [
        ("A$1:A$4000", false),
        ("A$1:A{row}", false),
        ("A$1:A$4000", true),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, ROWS);
        for row in 0..ROWS {
            let range = range.replace("{row}", &(row + 1).to_string());
            let formula = if choice {
                format!("=IF(SUM({range})>0,1,0)")
            } else {
                format!("=SUM({range})")
            };
            store.set_formula(sheet, row, 0, &formula, 0);
        }
        store.commit_sources();
        let listed = store.circular_references();
        let counts = if range.contains("{row}") {
            (1, ROWS * 4)
        } else {
            (ROWS, ROWS * 3 + 1)
        };
        assert_eq!((listed[0] as usize, listed.len()), counts, "{range}");
    }
}
