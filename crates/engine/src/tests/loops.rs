//! Circular references, with and without spills, and those that iterate. What a sheet
//! shows never depends on the order in which its cells were typed.

use super::*;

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

/// Enters `typed` as edits of `count` cells each.
fn enter_in_edits(store: &mut CellStore, sheet: u32, typed: &[TypedCell], count: usize) {
    for cells in typed.chunks(count) {
        enter(store, sheet, cells);
    }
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

const LOOP_SHEETS: [&[TypedCell]; 20] = [
    // E4 takes D4 its cells, so C5 gets D5. F5 counts itself beside them.
    &[
        (3, 3, "=A1:B2*2"),
        (8, 5, "=SUM(E3:F6)"),
        (4, 5, "=COUNTA(E5:F8)"),
        (4, 2, "=SEQUENCE(1,2)"),
        (3, 4, "=2"),
    ],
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

/// While a loop through a spill is swept, a formula that it needs turns out to be in a
/// second loop, and that one leads back to the first.
#[test]
fn a_loop_that_takes_in_another_while_it_iterates_ends() {
    const SHEETS: [&[TypedCell]; 2] = [
        &[
            (3, 4, "=FILTER(C2:C6,F2:F5>0)"),
            (2, 4, "=SUM(B4:C7)"),
            (1, 5, "=SUM(D3:E5)"),
            (2, 2, "=INDIRECT(\"D\"&MOD(D1,4)+1&\":A\"&COUNTA(C3:E6))"),
            (6, 2, "=IF(B5>1,F1:F3,F2)"),
        ],
        &[
            (0, 1, "=FILTER(D4:D8,B3:B4>0)"),
            (3, 1, "=HSTACK(A2:A3,B4:B6)"),
            (1, 2, "=SUM(B4:C7)"),
            (2, 0, "=SORT(C1:E4)"),
            (4, 1, "=SEQUENCE(MOD(F2,4)+1)"),
            (3, 3, "=IFERROR(C5/E6,1)"),
            (4, 4, "=IFERROR(F7#,SEQUENCE(IF(ISERROR(D1#),2,1)))"),
            (6, 5, "=OFFSET(B1,0,0,IFERROR(D4,2),1)"),
        ],
    ];
    for (formulas, rounds) in SHEETS
        .into_iter()
        .flat_map(|sheet| [(sheet, 2), (sheet, 7)])
    {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(6, 14);
        assert!(store.set_iterative_calculation(true, rounds, 0.001));
        enter_in_edits(&mut store, sheet, formulas, 1);
        store.clear_cell(sheet, 5, 4, 0);
        store.commit_sources();
    }
}

/// Interest on the average balance, and a fee on the total interest: all periods are one
/// loop, and the total reads each of them.
#[test]
fn a_total_over_a_loop_runs_the_loop_once_for_each_round() {
    const PERIODS: usize = 240;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(9, PERIODS);
    assert!(store.set_iterative_calculation(true, 10, 0.0));
    store.set_number(sheet, 0, 7, 0.005, 0);
    store.set_number(sheet, 1, 7, 1_000_000.0, 0);
    store.set_formula(sheet, 0, 8, &format!("=SUM(B1:B{PERIODS})"), 0);
    for row in 1..=PERIODS {
        let opening = if row == 1 {
            "=$H$2".to_owned()
        } else {
            format!("=E{}", row - 1)
        };
        let formulas = [
            opening,
            format!("=AVERAGE(A{row},E{row})*$H$1"),
            "=10000-$I$1*0.0001".to_owned(),
            format!("=MIN(A{row},C{row}-B{row})"),
            format!("=A{row}+B{row}-D{row}"),
        ];
        for (column, formula) in formulas.iter().enumerate() {
            store.set_formula(sheet, row - 1, column, formula, 0);
        }
    }

    let runs = evaluations(|| {
        store.commit_sources();
    });
    // 10 for the rounds, and up to 10 until it's known who is in the loop.
    assert!(runs < 20 * 5 * PERIODS, "{runs} runs");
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
                enter_in_edits(&mut store, sheet, &typed, count);
                let row = [0, 1, 2, 3, 4, 5].map(|column| shown(&store, sheet, 0, column));
                assert_eq!(row, values, "{count} at a time: {typed:?}");
                assert_eq!(store.circular_references(), loops, "{typed:?}");
            }
        }
    }
}

#[test]
fn a_loop_through_cells_that_a_spill_held_before_is_not_kept() {
    let formulas = [
        (
            0,
            0,
            "=SEQUENCE(MAX(1,MIN(4,N(IF(L1,IFERROR(ROWS(C1#),0),3)))))",
        ),
        (0, 1, "=IFS(K1=1,3,TRUE,SUM(INDIRECT(\"B1:B\"&(L1+1))))"),
        (0, 2, "=SUM(F3:A2)"),
        (0, 3, "=IF(K1,SUM(B1:B2),A1)"),
        (0, 4, "=SUM(OFFSET(D1,0,0,J1+1,1))"),
        (0, 5, "=SEQUENCE(MAX(1,MIN(4,N(SUM(OFFSET(C1,J1,0))))))"),
        (1, 4, "=F2+1"),
        (1, 5, "=E2"),
    ];
    let sheet_with = |chosen: f64| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(12, 6);
        for (column, number) in [(9, 1.0), (10, 0.0), (11, chosen)] {
            store.set_number(sheet, 0, column, number, 0);
        }
        enter(&mut store, sheet, &formulas);
        (store, sheet)
    };

    // With L1, A1 reads C1, and C1 read the cells that A1 still fills.
    let (mut kept, sheet) = sheet_with(0.0);
    kept.set_number(sheet, 0, 11, 2.0, 0);
    kept.commit_sources();
    let (mut new, _) = sheet_with(2.0);
    assert_eq!(kept.circular_references(), new.circular_references());
    for column in 0..6 {
        let values = [&kept, &new].map(|store| shown(store, sheet, 0, column));
        assert_eq!(values[0], values[1], "column {column}");
    }
}

#[test]
fn a_refused_spill_that_gets_its_cells_can_close_a_loop() {
    let formulas = [
        (0, 3, "=SEQUENCE(2,1,7+C5*0,0)"),
        (0, 4, "=D2"),
        (3, 2, "=SEQUENCE(2,1,IF(H1=1,E1,3),0)"),
    ];
    let mut kept = CellStore::new();
    let sheet = kept.add_sheet(8, 6);
    kept.set_number(sheet, 4, 2, 9.0, 0);
    enter(&mut kept, sheet, &formulas);
    assert_eq!(shown(&kept, sheet, 3, 2), "#SPILL!");

    // D1 and D2 show 7 before and after, so nothing tells E1 to run again.
    kept.clear_cell(sheet, 4, 2, 0);
    kept.set_number(sheet, 0, 7, 1.0, 0);
    kept.commit_sources();

    let mut new = CellStore::new();
    new.add_sheet(8, 6);
    new.set_number(sheet, 0, 7, 1.0, 0);
    enter(&mut new, sheet, &formulas);

    let values = |store: &CellStore| {
        [(0, 3), (1, 3), (0, 4), (3, 2), (4, 2)]
            .map(|(row, column)| shown(store, sheet, row, column))
    };
    assert_eq!(values(&kept), values(&new));
    assert_eq!(kept.circular_references(), new.circular_references());
    assert!(!kept.circular_references().is_empty());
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

/// The number in `text` to six places, or -1.
fn rounded(text: &str) -> f64 {
    let number = text.parse::<f64>();
    number.map_or(-1.0, |exact| (exact * 1e6).round() / 1e6)
}

/// Both formulas of the loop end at 2, also when only the calculation finds it.
#[test]
fn a_loop_through_a_spill_iterates_however_it_is_found() {
    for back in ["=A1/2+1", "=INDIRECT(\"A1\")/2+1", "=OFFSET(A2,-1,0)/2+1"] {
        let formulas = [(0, 0, "=SEQUENCE(2,1,B1/2+1,1)"), (0, 1, back)];
        for typed in orders(&formulas) {
            for count in [1, 2] {
                let (mut store, sheet) = iterating(4, 100);
                enter_in_edits(&mut store, sheet, &typed, count);
                let cells = [(0, 0), (1, 0), (0, 1)];
                let values = cells.map(|(row, column)| rounded(&shown(&store, sheet, row, column)));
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

/// Two spills whose sizes depend on each other close a ring with their first sizes. It
/// is a loop only if it is still closed once the sizes no longer change.
#[test]
fn a_ring_through_sizes_is_a_loop_only_if_it_stays_closed() {
    type Case = (
        [TypedCell; 2],
        &'static [(usize, usize, &'static str)],
        &'static [u32],
    );
    let cases: [Case; 3] = [
        // D3 is filled only until H1 fills H5 and H6.
        (
            [
                (0, 3, "=SEQUENCE(1+COUNTBLANK(H5:H6))"),
                (0, 7, "=SEQUENCE(6+COUNT(D3))"),
            ],
            &[(0, 3, "1"), (1, 3, ""), (5, 7, "6"), (6, 7, "")],
            &[],
        ),
        (
            [
                (0, 1, "=SEQUENCE(IF(E3=\"\",3,1))"),
                (0, 4, "=SEQUENCE(4+N(OFFSET(B1,2,0)))"),
            ],
            &[(0, 1, "1"), (1, 1, ""), (3, 4, "4"), (4, 4, "")],
            &[],
        ),
        // D2 is filled while H5 is empty, and H5 while D2 is filled.
        (
            [
                (0, 3, "=SEQUENCE(1+COUNTBLANK(H5))"),
                (0, 7, "=SEQUENCE(4+COUNT(D2))"),
            ],
            &[(0, 3, "0"), (1, 3, ""), (0, 7, "0"), (1, 7, "")],
            &[2, 0, 0, 3, 0, 0, 7],
        ),
    ];
    for (formulas, expected, listed) in cases {
        for (typed, step) in orders(&formulas)
            .into_iter()
            .flat_map(|typed| [(typed.clone(), 1), (typed, 2)])
        {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(8, 10);
            for cells in typed.chunks(step) {
                enter(&mut store, sheet, cells);
            }
            for &(row, column, value) in expected {
                let cell = shown(&store, sheet, row, column);
                assert_eq!(cell, value, "{row}, {column}, {step} at a time: {typed:?}");
            }
            assert_eq!(store.circular_references(), listed, "{typed:?}");
        }
    }
}

/// What D1 and H1 and the cells below them show, and the cells of each loop.
fn rings_shown(store: &mut CellStore, sheet: u32) -> Shown {
    let cells = (0..60).flat_map(|row| [(row, 3), (row, 7)]);
    let values = cells.map(|(row, column)| shown(store, sheet, row, column));
    Shown {
        values: values.collect(),
        loops: store.circular_references(),
    }
}

/// A ring can have more than one state of rest, and can need more rounds than it gets.
/// An edited sheet shows what the same sheet shows when it's entered at once.
#[test]
fn an_edited_ring_rests_where_a_new_one_does() {
    // With 1 in A1, both have 3 rows and would keep them.
    let with_two_rests = [
        (0, 3, "=SEQUENCE(IF(A1=1,3,IF(H3<>\"\",3,1)))"),
        (0, 7, "=SEQUENCE(IF(D3=\"\",1,3))"),
    ];
    // D1 loses a row in each round, as many as A1 says.
    let with_a_late_rest = [
        (0, 3, "=SEQUENCE(1+MAX(0,MIN(A1,48-COUNT(H2:H60))))"),
        (0, 7, "=SEQUENCE(50-COUNT(D2:D40))"),
    ];
    let entered = |formulas: &[TypedCell], step: usize, first: u32| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(8, 60);
        store.set_number(sheet, 0, 0, f64::from(first), 0);
        for cells in formulas.chunks(step) {
            enter(&mut store, sheet, cells);
        }
        (store, sheet)
    };

    let mut are_loops = Vec::new();
    for formulas in [with_two_rests, with_a_late_rest] {
        for last in 0..15 {
            let (mut new, sheet) = entered(&formulas, 2, last);
            let expected = rings_shown(&mut new, sheet);
            are_loops.push(!expected.loops.is_empty());
            for (typed, first) in orders(&formulas)
                .into_iter()
                .flat_map(|typed| [0, 1, 5, 14].map(|first| (typed.clone(), first)))
            {
                let (mut store, edited) = entered(&typed, 1, first);
                store.set_number(edited, 0, 0, f64::from(last), 0);
                store.commit_sources();
                let after_number = rings_shown(&mut store, edited);
                assert_eq!(
                    after_number, expected,
                    "A1 from {first} to {last}: {typed:?}"
                );

                let (row, column, _) = typed[0];
                store.set_number(edited, row, column, 2.0, 0);
                store.commit_sources();
                enter(&mut store, edited, &typed[..1]);
                let typed_again = rings_shown(&mut store, edited);
                assert_eq!(typed_again, expected, "{last}, typed again: {typed:?}");
            }
        }
    }
    let late = &are_loops[15..];
    assert!(!late[1] && late[14], "the limit lies between: {late:?}");
    assert_eq!(are_loops[..15], [false; 15]);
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

/// OFFSET and INDIRECT can lead a spill to cells that it fills itself. It reads them as
/// empty, fills them, and is a loop. The first four are Excel's results.
#[test]
fn a_spill_led_to_its_own_cells_fills_them_and_is_a_loop() {
    type Case = (
        &'static [TypedCell],
        (usize, usize),
        &'static [&'static str],
    );
    let cases: [Case; 6] = [
        (
            &[(7, 5, "=7"), (3, 5, "=OFFSET(F6,0,0,3,1)")],
            (3, 5),
            &["0", "0", "7"],
        ),
        (
            &[(7, 6, "=7"), (3, 6, "=OFFSET(G4,1,0,4)")],
            (3, 6),
            &["0", "0", "0", "7"],
        ),
        (
            &[(8, 2, "=1"), (6, 2, "=C9+0"), (4, 2, "=OFFSET(C6,0,0,2,1)")],
            (4, 2),
            &["0", "1"],
        ),
        (
            &[(7, 5, "=7"), (3, 5, "=INDIRECT(\"F6:F8\")")],
            (3, 5),
            &["0", "0", "7"],
        ),
        (
            &[
                (
                    4,
                    2,
                    "=OFFSET(C6,0,MOD(ABS(N(A7)),4),MOD(ABS(N(D9)),3)+1,1)",
                ),
                (6, 2, "=INDIRECT(\"C9\")+1"),
                (8, 3, "=IF(N(A6)>2,SUM(A6:A5),1)"),
            ],
            (4, 2),
            &["0", "1"],
        ),
        (
            &[
                (3, 5, "=OFFSET(F6,0,0,MOD(ABS(N(D8)),3)+1,1)"),
                (6, 3, "=SEQUENCE(IF(ISERROR(E7),1,2))"),
                (7, 5, "=SEQUENCE(MOD(ABS(N(A1)),3)+1)+N(E1)"),
            ],
            (3, 5),
            &["0", "0", "1"],
        ),
    ];
    for (typed, (row, column), filled) in cases {
        for typed in orders(typed) {
            for (count, iterates) in [(1, false), (3, false), (1, true), (3, true)] {
                let mut store = CellStore::new();
                let sheet = store.add_sheet(8, 14);
                store.set_iterative_calculation(iterates, 100, 0.001);
                enter_in_edits(&mut store, sheet, &typed, count);

                let values: Vec<String> = (0..filled.len())
                    .map(|below| shown(&store, sheet, row + below, column))
                    .collect();
                assert_eq!(values, filled, "{typed:?}, iterates {iterates}");
                let itself = [1, sheet, row as u32, column as u32];
                // As in Excel, one that iterates is no circular reference.
                let listed = usize::from(!iterates) * itself.len();
                assert_eq!(
                    store.circular_references(),
                    itself[..listed],
                    "{typed:?}, iterates {iterates}"
                );
            }
        }
    }
}

/// Such a loop comes and goes with the cells that the spill fills.
#[test]
fn a_spill_is_a_loop_only_while_it_fills_a_cell_that_it_reads() {
    const SPILL: TypedCell = (3, 5, "=OFFSET(F6,0,0,D1,1)");
    let column_f = |store: &CellStore, sheet| {
        let values = (3..8).map(|row| shown(store, sheet, row, 5));
        values.collect::<Vec<_>>()
    };
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 14);
    let itself = [1, sheet, 3, 5];
    let steps: [(TypedCell, [&str; 5], bool); 8] = [
        ((7, 5, "=7"), ["", "", "", "", "7"], false),
        ((0, 3, "=3"), ["", "", "", "", "7"], false),
        (SPILL, ["0", "0", "7", "", "7"], true),
        ((7, 5, "=9"), ["0", "0", "9", "", "9"], true),
        // Two cells end above F6.
        ((0, 3, "=2"), ["0", "0", "", "", "9"], false),
        ((0, 3, "=3"), ["0", "0", "9", "", "9"], true),
        ((4, 5, "=1"), ["#SPILL!", "1", "", "", "9"], false),
        ((3, 5, "=5"), ["5", "1", "", "", "9"], false),
    ];
    let mut contents = std::collections::BTreeMap::new();
    for ((row, column, text), expected, is_loop) in steps {
        enter(&mut store, sheet, &[(row, column, text)]);
        contents.insert((row, column), text);
        let mut new = CellStore::new();
        assert_eq!(new.add_sheet(8, 14), sheet);
        let cells = contents.iter();
        let typed: Vec<TypedCell> = cells
            .map(|(&(row, column), &text)| (row, column, text))
            .collect();
        enter(&mut new, sheet, &typed);

        for kept_or_new in [&mut store, &mut new] {
            assert_eq!(column_f(kept_or_new, sheet), expected, "{typed:?}");
            let listed = usize::from(is_loop) * itself.len();
            assert_eq!(
                kept_or_new.circular_references(),
                itself[..listed],
                "{typed:?}"
            );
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
            let named = range.replace("{row}", &(row + 1).to_string());
            let formula = if choice {
                format!("=IF(SUM({named})>0,1,0)")
            } else {
                format!("=SUM({named})")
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
