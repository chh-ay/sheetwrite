//! Throwaway: long columns of numbers, formulas and spills that are cleared, taken back and made
//! again, each time compared with a new workbook.

use sheetwrite_document::{edits_from_json, EditOptions, EditStatus, UndoOptions};

use super::challenge_tables::{rebuilt, state, unlike, Rng, State};
use super::workbook_of;
use crate::store::CellStore;
use crate::workbook::Workbook;

const ROWS: usize = 1_400;
const COLUMNS: usize = 8;

fn letter(column: usize) -> char {
    char::from(b'A' + column as u8)
}

/// Data has long columns; Other reads them, also single cells and parts.
fn start(r: &mut Rng) -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(sheet, id, name);
    }
    for column in 0..COLUMNS - 2 {
        let (kind, gap) = (r.next(6), [1, 2, 3, 40, 700, 5_000][r.next(6)]);
        for row in 0..ROWS {
            if gap > 1 && row % gap == gap - 1 {
                continue;
            }
            match kind {
                0 | 1 => store.set_number(0, row, column, (row % 90 + column) as f64, 0),
                2 if column > 0 => _ = store.set_formula(0, row, column, &format!("={}{}+1", letter(column - 1), row + 1), 0),
                3 if row > 0 => _ = store.set_formula(0, row, column, &format!("={0}{1}+1", letter(column), row), 0),
                4 => _ = store.set_string(0, row, column, if row % 7 == 0 { "" } else { "text" }, 0),
                _ if row % 100 == 0 => _ = store.set_formula(0, row, column, &format!("=SEQUENCE({},1,{row})", 1 + r.next(120)), 0),
                _ => {}
            }
        }
    }
    for row in 0..30 {
        let (column, other) = (letter(r.next(COLUMNS - 2)), letter(r.next(COLUMNS - 2)));
        let (line, more) = (1 + r.next(ROWS), 1 + r.next(ROWS));
        let text = match r.next(11) {
            0 => format!("=SUM(Data!{column}:{column})"),
            1 => format!("=Data!{column}{line}*10"),
            2 => format!("=COUNTA(Data!{column}{}:{other}{})", line.min(more), line.max(more)),
            3 => format!("=COUNTBLANK(Data!{column}1:{column}{ROWS})"),
            4 => format!("=SUMIF(Data!{column}:{column},\">5\",Data!{other}:{other})"),
            5 => format!("=MATCH(7,Data!{column}:{column},0)"),
            6 => format!("=SUBTOTAL(109,Data!{column}2:{column}{ROWS})"),
            7 => format!("=IFERROR(SUM(Data!{column}{line}#),-1)"),
            8 => format!("=MAX(Data!{column}{line},Data!{other}{more},3)"),
            9 => format!("=SUM(OFFSET(Data!{column}1,{},0,50,1))", line.min(ROWS - 60)),
            _ => format!("=XLOOKUP(7,Data!{column}:{column},Data!{other}:{other},\"none\")"),
        };
        store.set_formula(1, row, 0, &text, 0);
    }
    store.commit_sources();
    workbook_of(store)
}

fn one_edit(r: &mut Rng) -> String {
    let first = r.next(COLUMNS - 2);
    let last = (first + r.next(3)).min(COLUMNS - 1);
    let (line, more) = (1 + r.next(ROWS), 1 + r.next(ROWS));
    match r.next(6) {
        0 | 1 => format!(r#"{{"action":"clearCells","target":"Data!{}:{}"}}"#, letter(first), letter(last)),
        2 | 3 => format!(r#"{{"action":"clearCells","target":"Data!{}{}:{}{}"}}"#, letter(first), line.min(more), letter(last), line.max(more)),
        4 => format!(r#"{{"action":"writeCells","target":"Data!{}{line}","values":[[{}]]}}"#, letter(first), r.next(99)),
        _ => format!(r#"{{"action":"copyCells","source":"Data!{0}1:{0}{line}","target":"Data!{1}1"}}"#, letter(first), letter(last)),
    }
}

/// `None` for a circle, whose values may depend on the way.
fn against_new(store: &mut CellStore) -> Option<String> {
    let mut fresh = rebuilt(store).unwrap();
    if store.circular_references() != fresh.circular_references() {
        return Some("another circle than in a new workbook".to_owned());
    }
    if !fresh.circular_references().is_empty() {
        return None;
    }
    let (is, should): (State, State) = (state(store), state(&fresh));
    (is != should).then(|| unlike(&is, &should))
}

#[test]
fn challenge_long_clears() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (from, count) = (number("CH_FROM", 1), number("CH_COUNT", 60));
    let (mut made, mut undone, mut redone, mut refused, mut faults) = (0, 0, 0, std::collections::BTreeMap::<String, u32>::new(), 0);
    for seed in from..from + count {
        let mut r = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut workbook = start(&mut r);
        let mut told = Vec::new();
        for step in 0..8 {
            let edit = one_edit(&mut r);
            let before = state(workbook.store());
            let result = workbook.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &EditOptions::default());
            if result.status != EditStatus::Changed {
                let code = result.problems.iter().next().map(|problem| format!("{:?} {}", problem.code, problem.message)).unwrap_or_default();
                *refused.entry(format!("{:?} {}", result.status, code.chars().take(90).collect::<String>())).or_default() += 1;
                continue;
            }
            made += 1;
            if let Some(text) = against_new(&mut workbook.store) {
                told.push(format!("step {step} {edit}: edit unlike new\n      {text}"));
            }
            let after = state(workbook.store());
            let back = workbook.undo(&UndoOptions::default());
            undone += 1;
            let is = state(workbook.store());
            if back.status != EditStatus::Changed || is != before {
                told.push(format!("step {step} {edit}: undo {:?} unlike before\n      {}", back.status, unlike(&is, &before)));
            }
            if let Some(text) = against_new(&mut workbook.store) {
                told.push(format!("step {step} {edit}: undo unlike new\n      {text}"));
            }
            let again = workbook.redo(&UndoOptions::default());
            redone += 1;
            let is = state(workbook.store());
            if again.status != EditStatus::Changed || is != after {
                told.push(format!("step {step} {edit}: redo {:?} unlike after\n      {}", again.status, unlike(&is, &after)));
            }
            if !told.is_empty() {
                break;
            }
        }
        if !told.is_empty() {
            faults += 1;
            println!("%% clears {seed}: {}", told.join("\n   "));
        }
    }
    println!("## clears: {count} sheets, {made} made, {undone} undone, {redone} redone, {faults} sheets with a fault, refused {refused:?}");
}
