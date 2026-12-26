//! Throwaway: spills that grow and shrink, with rows and columns that come, go and move, and with undo and redo
//! in between. After each step every cell shows what a new store with the same contents shows.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use sheetwrite_document::Undo;

use super::apply;
use crate::store::CellStore;
use crate::tests::challenge_order::{aimed, empty, letter, loops, mix_lanes, shown, unlike, Rng, Shown};

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Edit(String),
    /// As today's grid enters cells: set, then one commit.
    Direct(Vec<(u32, usize, usize, String)>),
    /// Takes back this many edits.
    Undo(usize),
    /// Takes back this many edits and makes them again.
    UndoRedo(usize),
}

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn typed(list: &[(u32, usize, usize, String)]) -> String {
    let edits: Vec<String> = list
        .iter()
        .map(|(sheet, row, column, text)| {
            let target = format!("{}!{}{}", ["S", "T"][*sheet as usize], letter(*column), row + 1);
            let value = if text.is_empty() {
                return format!(r#"{{"action":"clearCells","target":"{target}"}}"#);
            } else if text.starts_with('=') {
                format!(r#"{{"formula":"{}"}}"#, quoted(text))
            } else if let Some(text) = text.strip_prefix('\'') {
                format!("\"{}\"", quoted(text))
            } else {
                text.clone()
            };
            format!(r#"{{"action":"writeCells","target":"{target}","values":[[{value}]]}}"#)
        })
        .collect();
    format!("[{}]", edits.join(","))
}

fn structural(r: &mut Rng) -> String {
    let (row, column) = (1 + r.next(9), letter(r.next(9)));
    let more = row + r.next(3);
    let to = 1 + r.next(13);
    let right = letter(r.next(9));
    let one = match r.next(13) {
        0 | 1 => format!(r#"{{"action":"insertCells","target":"S!{row}:{more}"}}"#),
        2 | 3 => format!(r#"{{"action":"deleteCells","target":"S!{row}:{more}"}}"#),
        4 => format!(r#"{{"action":"insertCells","target":"S!{column}:{column}"}}"#),
        5 => format!(r#"{{"action":"deleteCells","target":"S!{column}:{column}"}}"#),
        6 => format!(r#"{{"action":"deleteCells","target":"S!{column}{row}:{column}{more}","shift":"up"}}"#),
        7 => format!(r#"{{"action":"insertCells","target":"S!{column}{row}:{column}{more}","shift":"down"}}"#),
        8 => format!(r#"{{"action":"moveCells","source":"S!{row}:{more}","startCell":"S!A{to}","destinationMode":"insert"}}"#),
        9 => format!(r#"{{"action":"moveCells","source":"S!{column}{row}:{column}{more}","startCell":"S!{right}{to}"}}"#),
        10 => format!(r#"{{"action":"copyCells","source":"S!{column}1:{column}{more}","target":"S!{right}{to}"}}"#),
        11 => format!(r#"{{"action":"clearCells","target":"S!{column}1:{column}{more}"}}"#),
        _ => format!(r#"{{"action":"moveCells","source":"S!{column}:{column}","startCell":"S!{right}1","destinationMode":"insert"}}"#),
    };
    format!("[{one}]")
}

/// The same contents in a new store, entered in one go.
fn rebuilt(kept: &CellStore) -> CellStore {
    let mut fresh = CellStore::new();
    for (sheet, id, name) in [(0, "s", "S"), (1, "t", "T")] {
        let added = fresh.add_sheet(kept.col_count(sheet), kept.row_count(sheet));
        fresh.set_sheet_name(added, id, name);
    }
    fresh.begin_mutation();
    for sheet in 0..2 {
        for row in 0..kept.row_count(sheet) {
            for column in 0..kept.col_count(sheet) {
                if let Some(source) = kept.formula_source(sheet, row, column) {
                    fresh.set_formula(sheet, row, column, &source, 0);
                    continue;
                }
                let cell = kept.get_cell(sheet, row, column);
                let anchor = (kept.spill_anchor_row(sheet, row, column) as i64, kept.spill_anchor_col(sheet, row, column) as i64);
                let is_spilled = anchor.0 >= 0 && anchor.0 < 5_000_000 && anchor != (row as i64, column as i64);
                if cell.kind() == 0 || is_spilled {
                    continue;
                }
                match (cell.kind(), cell.string()) {
                    (1, _) => fresh.set_number(sheet, row, column, cell.num(), 0),
                    (3, _) => fresh.set_bool(sheet, row, column, cell.num() != 0.0, 0),
                    (_, text) => fresh.set_string(sheet, row, column, &text.unwrap_or_default(), 0),
                }
            }
        }
    }
    fresh.commit_sources();
    fresh
}

struct Run {
    store: CellStore,
    /// Each edit's undo, with what the store showed before it.
    done: Vec<(Undo, Shown, bool)>,
    made: u32,
    refused: u32,
    loops: u32,
}

impl Run {
    fn new(is_paged: bool) -> Self {
        let mut store = empty();
        if is_paged {
            for data in &mut store.sheets {
                data.cells.convert_to_local_paged().unwrap();
            }
        }
        Self { store, done: Vec::new(), made: 0, refused: 0, loops: 0 }
    }

    fn step(&mut self, step: &Step) -> Option<(&'static str, String)> {
        let before = (shown(&self.store), !loops(&mut self.store).is_empty());
        match step {
            Step::Edit(edit) => {
                let Some(made) = apply(&mut self.store, edit).1 else {
                    self.refused += 1;
                    let now = shown(&self.store);
                    return (now != before.0).then(|| ("a refused edit changed something", unlike(&before.0, &now)));
                };
                self.made += 1;
                self.done.push((made.changes.undo, before.0, before.1));
            }
            Step::Direct(list) => {
                crate::tests::challenge_order::enter(&mut self.store, list);
                self.made += 1;
                self.done.clear();
            }
            Step::Undo(count) | Step::UndoRedo(count) => {
                let mut again = Vec::new();
                for _ in 0..*count {
                    let Some((undo, earlier, had_loop)) = self.done.pop() else { break };
                    let after = shown(&self.store);
                    let after_loop = !loops(&mut self.store).is_empty();
                    let redo = match self.store.make_undo(&undo) {
                        Ok(made) => made.undo,
                        Err(error) => return Some(("an undo was refused", format!("{error:?}"))),
                    };
                    let now = shown(&self.store);
                    if now != earlier && !had_loop {
                        return Some(("an undo doesn't restore", unlike(&now, &earlier)));
                    }
                    again.push((redo, earlier, had_loop, after, after_loop));
                }
                if matches!(step, Step::UndoRedo(_)) {
                    while let Some((redo, earlier, had_loop, after, after_loop)) = again.pop() {
                        let undo = match self.store.make_undo(&redo) {
                            Ok(made) => made.undo,
                            Err(error) => return Some(("a redo was refused", format!("{error:?}"))),
                        };
                        let now = shown(&self.store);
                        if now != after && !after_loop {
                            return Some(("a redo doesn't restore", unlike(&now, &after)));
                        }
                        self.done.push((undo, earlier, had_loop));
                    }
                }
            }
        }

        if IS_STRICT.with(std::cell::Cell::get) {
            return self.strictly();
        }
        let mut fresh = rebuilt(&self.store);
        let has_loop = (!loops(&mut self.store).is_empty(), !loops(&mut fresh).is_empty());
        if has_loop.0 || has_loop.1 {
            self.loops += 1;
            return (has_loop.0 != has_loop.1).then(|| ("a loop only on one side", format!("kept {} new {}", has_loop.0, has_loop.1)));
        }
        let (is, should) = (shown(&self.store), shown(&fresh));
        (is != should).then(|| ("an old value", unlike(&is, &should)))
    }
}

thread_local! {
    /// Circles, too, must be the same, and an unused branch must not count.
    static IS_STRICT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The arguments of the call whose bracket opens at `open`, and where it ends.
fn arguments(text: &str, open: usize) -> Option<(Vec<&str>, usize)> {
    let (mut depth, mut from, mut is_text) = (0, open + 1, false);
    let mut list = Vec::new();
    for (index, sign) in text.char_indices().skip_while(|(index, _)| *index < open) {
        match sign {
            '"' => is_text = !is_text,
            _ if is_text => {}
            '(' | '{' => depth += 1,
            ')' | '}' => {
                depth -= 1;
                if depth == 0 {
                    list.push(&text[from..index]);
                    return Some((list, index + 1));
                }
            }
            ',' if depth == 1 => {
                list.push(&text[from..index]);
                from = index + 1;
            }
            _ => {}
        }
    }
    None
}

/// The number in the switch `$J$1` at the start of `text`; only switches are written so.
fn switch_value(store: &CellStore, text: &str) -> Option<usize> {
    let mut parts = text.strip_prefix('$')?.split('$');
    let column = parts.next()?.bytes().next()? - b'A';
    let row: String = parts.next()?.chars().take_while(char::is_ascii_digit).collect();
    let cell = store.get_cell(0, row.parse::<usize>().ok()?.checked_sub(1)?, usize::from(column));
    (cell.kind() <= 1).then(|| cell.num() as usize)
}

/// The formula with the chosen branch in place of each condition.
fn chosen(store: &CellStore, text: &str) -> Option<String> {
    let mut made = String::new();
    let mut at = 0;
    'text: while at < text.len() {
        let is_inside_name = text[..at].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric());
        for name in ["IF(", "IFS(", "CHOOSE(", "SWITCH("] {
            if is_inside_name || !text[at..].starts_with(name) {
                continue;
            }
            let (list, end) = arguments(text, at + name.len() - 1)?;
            if !list[0].starts_with('$') {
                continue;
            }
            let value = switch_value(store, list[0])?;
            let branch = match name {
                "IF(" => list.get(if value == 0 { 2 } else { 1 })?,
                "IFS(" => list.get(if value == 1 { 1 } else { 3 })?,
                "CHOOSE(" => list.get(1 + value)?,
                _ => list.get(match value { 0 => 2, 1 => 4, _ => 5 })?,
            };
            made.push('(');
            made.push_str(&chosen(store, branch)?);
            made.push(')');
            at = end;
            continue 'text;
        }
        let sign = text[at..].chars().next()?;
        made.push(sign);
        at += sign.len_utf8();
    }
    Some(made)
}

impl Run {
    fn strictly(&mut self) -> Option<(&'static str, String)> {
        let mut fresh = rebuilt(&self.store);
        let (circle, new_circle) = (loops(&mut self.store), loops(&mut fresh));
        self.loops += u32::from(!new_circle.is_empty());
        let (is, should) = (shown(&self.store), shown(&fresh));
        if circle != new_circle {
            return Some(("another circle than in a new sheet", format!("kept {circle:?} new {new_circle:?}; {}", unlike(&is, &should))));
        }
        if is != should {
            let kind = if circle.is_empty() { "an old value" } else { "an old value beside a circle" };
            return Some((kind, format!("circle {circle:?}; {}", unlike(&is, &should))));
        }

        // The same sheet with only the branches that are used.
        let mut used = rebuilt(&self.store);
        used.begin_mutation();
        let mut is_changed = false;
        for row in 0..self.store.row_count(0) {
            for column in 0..self.store.col_count(0) {
                let Some(source) = self.store.formula_source(0, row, column) else { continue };
                let text = chosen(&self.store, &source)?;
                if text != source {
                    used.set_formula(0, row, column, &text, 0);
                    is_changed = true;
                }
            }
        }
        used.commit_sources();
        let plain = rebuilt(&used);
        let mut used = plain;
        if !is_changed {
            return None;
        }
        let used_circle = loops(&mut used);
        let plain = shown(&used);
        if used_circle != new_circle {
            return Some(("an unused branch makes another circle", format!("with it {new_circle:?} without {used_circle:?}; {}", unlike(&should, &plain))));
        }
        (plain != should).then(|| ("an unused branch changes a value", format!("circle {used_circle:?}; {}", unlike(&should, &plain))))
    }
}

const SWITCHES: [&str; 3] = ["$J$1", "$K$1", "$L$1"];

/// What a branch reads: a number, a cell of any formula or spill, a spill, or a sum over them.
fn branch(r: &mut Rng, depth: usize) -> String {
    let place = |r: &mut Rng| format!("{}{}", letter(r.next(6)), 1 + r.next(3));
    let anchor = |r: &mut Rng| format!("{}1", letter(r.next(6)));
    let which = r.next(if depth > 1 { 10 } else { 12 });
    match if std::env::var_os("CH_NO_ANCHOR").is_some() && (which == 6 || which == 8) { 9 } else { which } {
        0..=2 => r.next(4).to_string(),
        3..=5 => place(r),
        6 => format!("SUM({}#)", anchor(r)),
        7 => format!("SUM({}:{})", place(r), place(r)),
        8 => format!("IFERROR(ROWS({}#),0)", anchor(r)),
        9 => format!("{}+1", place(r)),
        _ => format!("({})", switched(r, depth + 1)),
    }
}

fn switched(r: &mut Rng, depth: usize) -> String {
    let switch = SWITCHES[r.next(3)];
    let (one, two, three) = (branch(r, depth), branch(r, depth), branch(r, depth));
    match r.next(8) {
        0..=2 => format!("IF({switch},{one},{two})"),
        3 => format!("IFS({switch}=1,{one},TRUE,{two})"),
        4 => format!("CHOOSE({switch}+1,{one},{two},{three})"),
        5 => format!("SWITCH({switch},0,{one},1,{two},{three})"),
        6 => format!("INDEX({0}1:{0}3,{switch}+1)", letter(r.next(6))),
        _ => format!("SUM(OFFSET({}1,{switch},0))", letter(r.next(6))),
    }
}

/// Reads back what [`typed`] wrote.
fn untyped(edit: &str) -> Vec<(u32, usize, usize, String)> {
    let mut list = Vec::new();
    for part in edit.split(r#"{"action":""#).skip(1) {
        let target = part.split(r#""target":"S!"#).nth(1).unwrap().split('"').next().unwrap();
        let (column, row) = (usize::from(target.as_bytes()[0] - b'A'), target[1..].parse::<usize>().unwrap() - 1);
        let text = part.split(r#""values":[["#).nth(1).map_or(String::new(), |rest| {
            let value = &rest[..rest.rfind("]]").unwrap()];
            let formula = value.strip_prefix(r#"{"formula":""#).and_then(|text| text.strip_suffix(r#""}"#));
            formula.unwrap_or(value).replace("\\\"", "\"")
        });
        list.push((0, row, column, text));
    }
    list
}

fn switching(r: &mut Rng) -> String {
    let inner = switched(r, 0);
    match r.next(8) {
        0..=2 => format!("={inner}"),
        3 => format!("={inner}+1"),
        4 | 5 => format!("=SEQUENCE(2,1,{inner},0)"),
        6 => format!("=SEQUENCE(MAX(1,MIN(4,N({inner}))))"),
        _ => format!("=SUM({inner},{})", branch(r, 2)),
    }
}

/// Finding 1 in each way of editing, with all its cells.
#[test]
fn challenge_known_reader() {
    for (switch, name) in [(9, "$J$1"), (2, "C1")] {
        for way in ["apply", "set and commit"] {
            let mut store = empty();
            let first = [(0, 0, switch, "0".to_owned()), (0, 0, 0, format!("=SEQUENCE(2,1,IF({name},B1,7),0)")), (0, 0, 1, "=A2".to_owned())];
            for list in [&first[..], &[(0, 0, switch, "1".to_owned())]] {
                if way == "apply" {
                    apply(&mut store, &typed(list)).1.unwrap();
                } else {
                    store.begin_mutation();
                    for (sheet, row, column, text) in list {
                        if text.starts_with('=') {
                            store.set_formula(*sheet, *row, *column, text, 0);
                        } else {
                            store.set_number(*sheet, *row, *column, text.parse().unwrap(), 0);
                        }
                    }
                    if way == "set and commit" {
                        store.commit_sources();
                    } else {
                        store.recompute(0);
                    }
                }
            }
            let kept = (shown(&store), loops(&mut store));
            let mut fresh = rebuilt(&store);
            println!("## reader {name} by {way}: kept {kept:?}\n##    new {:?} {:?}", shown(&fresh), loops(&mut fresh));
        }
    }
}

#[test]
fn challenge_small_branches() {
    for formulas in [
        vec!["C1 =IF(J1,2,C1)"],
        vec!["C1 =SEQUENCE(2,1,IF(J1,2,C1),0)"],
        vec!["C1 =SEQUENCE(2,1,IF(J1,2,C2),0)"],
        vec!["C1 =SEQUENCE(IF(J1,2,C1))"],
        vec!["C1 =SUM(IF(J1,2,C1),0)"],
        vec!["C1 =IFS(J1=1,2,TRUE,C1)"],
        vec!["C1 =CHOOSE(J1,2,C1)"],
        vec!["C1 =SWITCH(J1,1,2,C1)"],
        vec!["C1 =IF(J1,2,SUM(C1:D3))"],
        vec!["C1 =IFERROR(2,C1)"],
        vec!["A1 =IF(J1,2,B1)", "B1 =A1+1"],
        vec!["A1 =SEQUENCE(2,1,IF(J1,2,B1),0)", "B1 =A2"],
        vec!["A1 =SEQUENCE(2,1,IF(J1,2,B1),0)", "B1 =SUM(A1:A3)"],
        vec!["A1 =A1+1", "B1 =IF(J1,7,A1)"],
        vec!["A1 =A1+1", "B1 =IF(J1,7,SUM(A1#))"],
        vec!["A1 =SEQUENCE(MAX(1,MIN(4,N(IF(J1,B1,D1+1)))))", "B1 =SEQUENCE(2,1,IF(K1,A2+1,2),0)"],
    ] {
        let place = |text: &str| {
            let (cell, formula) = text.split_once(' ').unwrap();
            (0, cell[1..].parse::<usize>().unwrap() - 1, usize::from(cell.as_bytes()[0] - b'A'), formula.to_owned())
        };
        let all: Vec<_> = formulas.iter().map(|text| place(text)).collect();
        let mut told = Vec::new();
        for (switched_later, is_new) in [(false, false), (true, false)] {
            let mut run = Run::new(false);
            let mut first = vec![(0, 0, 9, if switched_later { "0" } else { "1" }.to_owned()), (0, 0, 10, "1".to_owned()), (0, 0, 3, "1".to_owned())];
            first.extend(all.clone());
            crate::tests::challenge_order::enter(&mut run.store, &first);
            if switched_later {
                crate::tests::challenge_order::enter(&mut run.store, &[(0, 0, 9, "1".to_owned())]);
            }
            let mut store = if is_new { rebuilt(&run.store) } else { run.store };
            let cells: Vec<String> = shown(&store).iter().filter(|(at, _)| at.2 < 3).map(|(at, value)| format!("{}{}={}", letter(at.2), at.1 + 1, value.split('/').nth(1).unwrap())).collect();
            told.push(format!("{} circle {}", cells.join(" "), loops(&mut store).len()));
        }
        println!("## small {}: J1=1 at once: {} | J1 0, then 1: {}", formulas.join(", "), told[0], told[1]);
    }
}

#[test]
fn challenge_switched_branches() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, count, steps, most) = (read("CH_FROM", 1), read("CH_COUNT", 3000), read("CH_STEPS", 16), read("CH_MOST", 3));
    IS_STRICT.with(|strict| strict.set(true));
    let old = take_hook();
    set_hook(Box::new(|info| println!("!! {}", info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default())));

    // The two that were found by reading.
    let set = |row, column, text: &str| (0, row, column, text.to_owned());
    for (name, story) in [
        ("a spill's reader", vec![vec![set(0, 9, "0"), set(0, 0, "=SEQUENCE(2,1,IF($J$1,B1,7),0)"), set(0, 1, "=A2")], vec![set(0, 9, "1")]]),
        ("an anchor in an unused branch", vec![vec![set(0, 9, "0"), set(0, 0, "=A1+1"), set(0, 1, "=IF($J$1,SUM(A1#),7)")]]),
    ] {
        let story: Vec<Step> = story.iter().map(|edit| Step::Edit(typed(edit))).collect();
        println!("## known, {name}: {:?}", first_fault(&story, false));
    }

    let mut kinds: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let (mut made, mut in_loops) = (0, 0);
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, 7, true, true);
        for _ in 0..5 {
            r.next(2);
        }
        let is_paged = seed % 4 == 0;
        let mut run = Run::new(is_paged);
        let mut story = Vec::new();
        for step in 0..steps {
            let next = match r.next(20) {
                _ if step == 0 => {
                    let mut first: Vec<_> = (0..3).map(|which| (0, 0, 9 + which, r.next(3).to_string())).collect();
                    for column in 0..3 + r.next(4) {
                        let text = if r.next(5) == 0 { format!("={}", branch(&mut r, 2)) } else { switching(&mut r) };
                        first.push((0, 0, column, text));
                    }
                    Step::Edit(typed(&first))
                }
                0 => Step::Edit(format!(r#"[{{"action":"insertCells","target":"S!{0}:{0}"}}]"#, 2 + r.next(3))),
                1 => Step::Edit(format!(r#"[{{"action":"deleteCells","target":"S!{0}:{0}"}}]"#, 2 + r.next(3))),
                2 => Step::Undo(1 + r.next(3)),
                3 => Step::UndoRedo(1 + r.next(3)),
                4..=6 => Step::Edit(typed(&[(0, 0, r.next(6), switching(&mut r))])),
                7 => Step::Edit(typed(&[(0, 1 + r.next(2), r.next(6), r.of(&["", "3", "9"]).to_owned())])),
                _ => Step::Edit(typed(&[(0, 0, 9 + r.next(3), r.next(3).to_string())])),
            };
            // Every second sheet is typed as in today's grid.
            let next = match next {
                Step::Edit(edit) if seed % 2 == 0 && !edit.contains("insertCells") && !edit.contains("deleteCells") => Step::Direct(untyped(&edit)),
                other => other,
            };
            story.push(next);
            let found = catch_unwind(AssertUnwindSafe(|| run.step(story.last().unwrap()))).unwrap_or(Some(("STOPPED", String::new())));
            let Some((kind, text)) = found else { continue };
            let entry = kinds.entry(kind).or_insert((0, seed));
            entry.0 += 1;
            if entry.0 <= most {
                let small = shrink(story.clone(), is_paged, kind);
                let end = first_fault(&small, is_paged).map_or(text, |found| found.2);
                println!("== {kind}, seed {seed} step {step} paged {is_paged}\n   {end}");
                for step in &small {
                    println!("     {step:?}");
                }
            }
            break;
        }
        (made, in_loops) = (made + run.made, in_loops + run.loops);
    }
    set_hook(old);
    IS_STRICT.with(|strict| strict.set(false));
    println!("## {count} sheets with switches: {made} edits made, {in_loops} steps with a circle");
    for (kind, (times, seed)) in kinds {
        println!("## {times} x {kind}, first in seed {seed}");
    }
}

fn first_fault(story: &[Step], is_paged: bool) -> Option<(usize, &'static str, String)> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut run = Run::new(is_paged);
        story.iter().enumerate().find_map(|(index, step)| run.step(step).map(|(kind, text)| (index, kind, text)))
    }));
    result.unwrap_or_else(|_| Some((story.len(), "STOPPED", String::new())))
}

fn shrink(mut story: Vec<Step>, is_paged: bool, kind: &str) -> Vec<Step> {
    let mut is_smaller = true;
    while is_smaller {
        is_smaller = false;
        let mut index = 0;
        while index < story.len() {
            let mut fewer = story.clone();
            fewer.remove(index);
            if first_fault(&fewer, is_paged).is_some_and(|found| found.1 == kind) {
                story = fewer;
                is_smaller = true;
            } else {
                index += 1;
            }
        }
    }
    story
}

#[test]
fn challenge_spills_through_edits() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, count, steps, most) = (read("CH_FROM", 1), read("CH_COUNT", 400), read("CH_STEPS", 30), read("CH_MOST", 4));
    let old = take_hook();
    set_hook(Box::new(|info| println!("!! {}", info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default())));
    let mut kinds: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let (mut made, mut refused, mut in_loops, mut undone, mut shrunk) = (0, 0, 0, 0, 0);
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, 7, true, true);
        for _ in 0..5 {
            r.next(2);
        }
        mix_lanes(&mut r);
        let is_paged = seed % 3 == 0;
        let mut run = Run::new(is_paged);
        let mut story = Vec::new();
        for step in 0..steps {
            let next = match r.next(10) {
                _ if step == 0 => Step::Edit(typed(&aimed(&mut r, true))),
                0 | 1 => Step::Edit(structural(&mut r)),
                2 => Step::Undo(1 + r.next(3)),
                3 => Step::UndoRedo(1 + r.next(4)),
                _ => Step::Edit(typed(&aimed(&mut r, false))),
            };
            undone += u32::from(!matches!(next, Step::Edit(_)));
            let before = shown(&run.store).len();
            story.push(next);
            let found = catch_unwind(AssertUnwindSafe(|| run.step(story.last().unwrap()))).unwrap_or(Some(("STOPPED", String::new())));
            shrunk += u32::from(shown(&run.store).len() < before);
            let Some((kind, text)) = found else { continue };
            let entry = kinds.entry(kind).or_insert((0, seed));
            entry.0 += 1;
            if entry.0 <= most {
                let small = shrink(story.clone(), is_paged, kind);
                let end = first_fault(&small, is_paged).map_or(text, |found| found.2);
                println!("== {kind}, seed {seed} step {step} paged {is_paged}\n   {end}");
                for step in &small {
                    println!("     {step:?}");
                }
            }
            break;
        }
        (made, refused, in_loops) = (made + run.made, refused + run.refused, in_loops + run.loops);
    }
    set_hook(old);
    println!("## {count} sheets: {made} edits made, {refused} refused, {undone} steps back, {shrunk} times fewer cells after a step, {in_loops} steps with a loop");
    for (kind, (times, seed)) in kinds {
        println!("## {times} x {kind}, first in seed {seed}");
    }
}
