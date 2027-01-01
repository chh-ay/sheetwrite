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
    match r.next(12) {
        8 => format!("SUM(INDIRECT(\"{}\"&({switch}+1)))", letter(r.next(6))),
        9 => format!("SUM(OFFSET({}1,0,0,{switch}+1,1))", letter(r.next(6))),
        10 => format!("SUM(OFFSET(A1,0,{switch}+{},2,1))", r.next(4)),
        11 => format!("SUM(INDIRECT(\"{0}1:{0}\"&({switch}+1)))", letter(r.next(6))),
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

/// A reference in a branch gives what the range gives that it stands for.
#[test]
fn challenge_references_in_branches() {
    let choosers = [
        "X", "IF($J$1,X,9)", "IF($K$1,9,X)", "CHOOSE($J$1,X,9)", "IFS($K$1,9,$J$1,X)", "SWITCH($J$1,1,X,9)",
        "IFERROR(X,9)", "IFNA(X,9)", "IF($J$1,IF($K$1,8,X),9)", "IF($J$1,CHOOSE(2,7,X),9)",
    ];
    let uses = [
        "E", "SUM(E)", "ROWS(E)", "COLUMNS(E)", "INDEX(E,2)", "INDEX(E,2,1)", "COUNTIF(E,\">1\")", "SUMIF(E,\">1\")", "MATCH(2,E,0)",
        "VLOOKUP(2,E,1,0)", "XLOOKUP(2,E,E)", "SUMPRODUCT(E,E)", "E+1", "ISREF(E)", "ROW(E)", "SUM(OFFSET(E,1,0))", "COUNTBLANK(E)",
        "AREAS(E)", "LET(q,E,SUM(q)+ROWS(q))", "SUBTOTAL(9,E)", "AGGREGATE(9,4,E)", "TEXTJOIN(\",\",1,E)", "SORT(E,1,-1)", "SUM(E:A2)",
        "SUM(@E)", "BYROW(E,LAMBDA(w,SUM(w)))", "MAP(E,LAMBDA(w,w*2))", "REDUCE(0,E,LAMBDA(a,b,a+b))", "LAMBDA(p,SUM(p))(E)",
        "LARGE(E,1)", "TAKE(E,2)", "HSTACK(E,E)", "FILTER(E,E>1)", "COUNT(E,E)", "AND(E)", "MAX(0,E)", "SUM(IF(E>1,E))", "CELL(\"row\",E)",
        "MMULT(TRANSPOSE(E),E)", "RANK(2,E)", "N(E)", "TYPE(E)", "SUM(E,1)", "IF(E>1,E,0)", "CONCAT(E)", "MEDIAN(E)", "ISBLANK(E)",
    ];
    let first = [(0, 0, 0, "=SEQUENCE(3)".to_owned()), (0, 0, 9, "1".to_owned()), (0, 0, 10, "0".to_owned())];
    let value_of = |text: &str| {
        let mut run = Run::new(false);
        crate::tests::challenge_order::enter(&mut run.store, &first);
        crate::tests::challenge_order::enter(&mut run.store, &[(0, 4, 4, text.to_owned())]);
        let cells: Vec<String> = shown(&run.store).iter().filter(|(at, _)| (4..9).contains(&at.2)).map(|(at, value)| format!("{}{}={value}", letter(at.2), at.1 + 1)).collect();
        format!("{} circles {}", cells.join(" "), loops(&mut run.store).len())
    };
    let (mut tried, mut unlike) = (0, 0);
    for reference in ["A1#", "OFFSET(A1,0,0,3,1)", "OFFSET(A1,0,0,3)", "INDIRECT(\"A1:A3\")", "INDIRECT(\"A1#\")"] {
        for chooser in choosers {
            for used in uses {
                // Only a lone E is the reference, not the letter in a function's name.
                let formula = |range: &str| {
                    let bytes = used.as_bytes();
                    let is_word = |at: Option<&u8>| at.is_some_and(|b| b.is_ascii_alphanumeric());
                    let mut text = String::from("=");
                    for (at, letter) in used.char_indices() {
                        let before = at.checked_sub(1).and_then(|at| bytes.get(at));
                        if letter == 'E' && !is_word(before) && !is_word(bytes.get(at + 1)) {
                            text.push_str(&chooser.replace('X', range));
                        } else {
                            text.push(letter);
                        }
                    }
                    text
                };
                tried += 1;
                let (own, written) = (value_of(&formula(reference)), value_of(&formula("A1:A3")));
                if own != written {
                    unlike += 1;
                    println!("~~ {}\n     gives {own}\n     range {written}", formula(reference));
                }
            }
        }
    }
    println!("## references in branches: {tried} tried, {unlike} unlike the range");
}

/// Columns are folded in blocks of 1,024 cells.
#[test]
fn challenge_folds_at_block_edges() {
    let mut r = Rng(0x1234_5678_9ABC_DEF1, 7, true, true);
    let (mut tried, mut wrong) = (0, 0);
    for round in 0..150 {
        let length = [1023, 1024, 1025, 2047, 2048, 2049, 3000][round % 7];
        let mut list: Vec<Option<f64>> = (0..length).map(|_| (r.next(4) > 0).then(|| r.next(2001) as f64 - 1000.0)).collect();
        if round % 5 == 0 {
            for cell in &mut list[..1024.min(length)] {
                *cell = None;
            }
        }
        let special = (round % 3 > 0).then(|| [0, 1, 1022, 1023, 1024, 1025, 2047, 2048][r.next(8)]).filter(|&at| at < length);
        let special_text = ["\"x\"", "true", "{\"formula\":\"=5+0\"}", "{\"formula\":\"=1/0\"}"][r.next(4)];
        let values: Vec<String> = list.iter().enumerate().map(|(at, cell)| {
            if Some(at) == special { format!("[{special_text}]") } else { cell.map_or("[null]".to_owned(), |number| format!("[{number}]")) }
        }).collect();
        let mut run = Run::new(round % 2 == 0);
        let (said, made) = apply(&mut run.store, &format!(r#"[{{"action":"writeCells","target":"S!A1:A{length}","values":[{}]}}]"#, values.join(",")));
        if made.is_none() {
            assert!(list.iter().all(Option::is_none), "not written: {said:?}");
            continue;
        }
        let mut numbers: Vec<f64> = Vec::new();
        for (at, cell) in list.iter().enumerate() {
            if Some(at) == special { if special_text.contains("5+0") { numbers.push(5.0); } } else { numbers.extend(cell); }
        }
        let is_error = special.is_some() && special_text.contains("1/0");
        let expected = [
            ("SUM", numbers.iter().sum::<f64>()),
            ("COUNT", numbers.len() as f64),
            ("MIN", numbers.iter().copied().fold(f64::INFINITY, f64::min)),
            ("MAX", numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            ("AVERAGE", numbers.iter().sum::<f64>() / numbers.len() as f64),
        ];
        for (name, number) in expected {
            let written = [(0, 0, 4, format!("=IFERROR({name}(A1:A{length}),\"error\")")), (0, 1, 4, format!("=ABS({name}(A1:A{length})-({number}))<0.000001"))];
            crate::tests::challenge_order::enter(&mut run.store, &written);
            let all = shown(&run.store);
            let told = |row: u32| all.iter().find(|(at, _)| at.1 as u32 == row && at.2 == 4).map(|(_, value)| value.clone()).unwrap_or_default();
            tried += 1;
            let is_right = if is_error && name != "COUNT" { told(0).contains("error") } else { told(1).ends_with("/1/") };
            if !is_right {
                wrong += 1;
                if wrong < 8 {
                    println!("~~ {name} over {length}, special {special:?} {special_text}: {} {} wanted {number}", told(0), told(1));
                }
            }
        }
    }
    println!("## folds: {tried} tried, {wrong} wrong");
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
                    if r.next(3) == 0 {
                        // An ordinary circle, which spills can read and hang behind.
                        let (one, other, row) = (r.next(6), r.next(6), 1 + r.next(2));
                        if one != other {
                            first.push((0, row, one, format!("={}{}+1", letter(other), row + 1)));
                            first.push((0, row, other, format!("={}{}", letter(one), row + 1)));
                        }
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

/// Spills that show `#SPILL!` although nothing is in the cells that they want.
fn refused_although_free(store: &CellStore) -> Vec<String> {
    let all = shown(store);
    let mut found = Vec::new();
    for data in store.sheets.iter().take(1) {
        for key in data.formulas.keys() {
            let (row, column) = (key.0 as usize, key.1 as usize);
            let is_refused = all.iter().any(|(at, value)| at.0 == 0 && at.1 == row && at.2 == column && value.contains("#SPILL!"));
            // One cell alone only mirrors the error of another one.
            let Some(wanted) = data.spill.attempt(key).filter(|range| is_refused && range.cells() > 1) else { continue };
            let mut cells = (wanted.anchor.0..=wanted.row_end).flat_map(|row| (wanted.anchor.1..=wanted.col_end).map(move |column| (row as usize, column as usize)));
            let is_taken = cells.any(|(r, c)| {
                (r, c) != (row, column)
                    && (store.get_cell(0, r, c).kind() != 0 || store.formula_source(0, r, c).is_some() || crate::types::cell_key(r, c).is_some_and(|cell| data.spill.owner(cell).is_some()))
            });
            if !is_taken {
                found.push(format!("{}{} wants {}{}:{}{}", letter(column), row + 1, letter(wanted.anchor.1 as usize), wanted.anchor.0 + 1, letter(wanted.col_end as usize), wanted.row_end + 1));
            }
        }
    }
    found
}

/// Small sheets in which spills want the same cells, beside and within circles.
#[test]
fn challenge_contested_cells() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, count, most) = (read("CH_FROM", 1), read("CH_COUNT", 20_000), read("CH_MOST", 3));
    IS_STRICT.with(|strict| strict.set(true));
    let old = take_hook();
    set_hook(Box::new(|info| println!("!! {}", info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default())));
    let at = |r: &mut Rng| (r.next(6), r.next(6));
    let range = |r: &mut Rng| {
        let (row, column) = (r.next(5), r.next(5));
        format!("{}{}:{}{}", letter(column), row + 1, letter((column + r.next(3)).min(5)), (row + r.next(3)).min(5) + 1)
    };
    let formula = |r: &mut Rng| {
        let (row, column) = at(r);
        let cell = format!("{}{}", letter(column), row + 1);
        match r.next(13) {
            0 | 1 => format!("={}*2", range(r)),
            2 => format!("=SUM({})", range(r)),
            3 | 4 => format!("=COUNTA({})", range(r)),
            5 => format!("=SEQUENCE(1,{})", 2 + r.next(2)),
            6 => format!("=SEQUENCE({})", 2 + r.next(2)),
            7 => format!("=SEQUENCE(MAX(1,MIN(3,N({cell}))))"),
            8 => format!("=SEQUENCE(1,MAX(1,MIN(3,COUNTA({}))))", range(r)),
            9 => format!("={cell}+1"),
            10 => format!("=SUM({cell}#)"),
            11 => format!("=TRANSPOSE({})", range(r)),
            _ => r.next(4).to_string(),
        }
    };
    let (mut kinds, mut made, mut in_loops): (BTreeMap<&str, (u64, u64)>, u32, u32) = Default::default();
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, 7, true, true);
        for _ in 0..5 {
            r.next(2);
        }
        let mut run = Run::new(seed % 4 == 0);
        let mut story = Vec::new();
        for step in 0..8 {
            let cells = if step == 0 { 4 + r.next(4) } else { 1 + r.next(2) };
            let mut list: Vec<(u32, usize, usize, String)> = Vec::new();
            for _ in 0..cells {
                let (row, column) = at(&mut r);
                let text = if step > 0 && r.next(3) == 0 { String::new() } else { formula(&mut r) };
                if !list.iter().any(|one| (one.1, one.2) == (row, column)) {
                    list.push((0, row, column, text));
                }
            }
            story.push(Step::Edit(typed(&list)));
            let found = catch_unwind(AssertUnwindSafe(|| run.step(story.last().unwrap()))).unwrap_or(Some(("STOPPED", String::new())));
            let (kept_free, new_free) = (refused_although_free(&run.store), refused_although_free(&rebuilt(&run.store)));
            for (side, free) in [("kept", &kept_free), ("new", &new_free)] {
                if free.is_empty() {
                    continue;
                }
                let has_circle = !loops(&mut run.store).is_empty();
                let entry = kinds.entry(match (side, has_circle) {
                    ("kept", true) => "FREE, kept sheet, beside a circle",
                    ("kept", false) => "FREE, kept sheet, no circle",
                    (_, true) => "FREE, new sheet, beside a circle",
                    _ => "FREE, new sheet, no circle",
                }).or_insert((0, seed));
                entry.0 += 1;
                if entry.0 <= most {
                    println!("== FREE in the {side} sheet, seed {seed} step {step}: {free:?}");
                    print_picture(&story, seed % 4 == 0);
                }
            }
            let Some((kind, text)) = found else { continue };
            // The spill that has contested cells keeps them. A new sheet can't know which one had them.
            let refused = |store: &CellStore| shown(store).values().filter(|value| value.contains("#SPILL!")).count();
            let (kept, new) = (refused(&run.store), refused(&rebuilt(&run.store)));
            let kind = match (kept > 0, new > 0) {
                (true, true) => "contested on both sides",
                (false, false) => kind,
                (true, false) => "refused only in the kept sheet",
                (false, true) => "refused only in the new sheet",
            };
            let entry = kinds.entry(kind).or_insert((0, seed));
            entry.0 += 1;
            if kind == "contested on both sides" {
                break;
            }
            if entry.0 <= most {
                println!("== {kind}, seed {seed} step {step}: {text}");
                print_picture(&story, seed % 4 == 0);
                let small = shrink(story.clone(), seed % 4 == 0, kind);
                let end = first_fault(&small, seed % 4 == 0).map_or(text, |found| found.2);
                println!("== {kind}, seed {seed} step {step}\n   {end}");
                for step in &small {
                    println!("     {step:?}");
                }
                print_picture(&small, seed % 4 == 0);
            }
            break;
        }
        (made, in_loops) = (made + run.made, in_loops + run.loops);
    }
    set_hook(old);
    IS_STRICT.with(|strict| strict.set(false));
    println!("## {count} contested sheets: {made} edits made, {in_loops} steps with a circle");
    for (kind, (times, seed)) in kinds {
        println!("## {times} x {kind}, first in seed {seed}");
    }
}

/// Running totals whose rows all hang behind one spill.
#[test]
fn challenge_running_totals() {
    for rows in [2_000, 4_000, 8_000, 16_000] {
        let mut store = CellStore::new();
        let added = store.add_sheet(8, rows);
        store.set_sheet_name(added, "s", "S");
        let other = store.add_sheet(2, 2);
        store.set_sheet_name(other, "t", "T");
        store.begin_mutation();
        store.set_number(0, 0, 0, 1.0, 0);
        store.set_formula(0, 0, 3, "=SEQUENCE(2,1,A1)", 0);
        for row in 0..rows {
            store.set_formula(0, row, 1, &format!("=$D$2+{row}"), 0);
            store.set_formula(0, row, 2, &format!("=SUM(B$1:B{})", row + 1), 0);
        }
        let start = std::time::Instant::now();
        store.commit_sources();
        let opened = start.elapsed();
        let mut times = Vec::new();
        for number in 2..5 {
            let start = std::time::Instant::now();
            store.begin_mutation();
            store.set_number(0, 0, 0, f64::from(number), 0);
            store.commit_sources();
            times.push(start.elapsed());
        }
        times.sort();
        println!("## running totals, {rows} rows: open {opened:.1?}, an edit that reaches all {:.1?}, last total {}", times[1], store.get_cell(0, rows - 1, 2).num());
    }
}
/// The sheet after `story`: each formula with what the kept and a new sheet show, and both lists of
/// circles.
fn print_picture(story: &[Step], is_paged: bool) {
    let mut run = Run::new(is_paged);
    for step in story {
        let _ = run.step(step);
    }
    let mut fresh = rebuilt(&run.store);
    let (kept, new) = (shown(&run.store), shown(&fresh));
    for sheet in 0..2 {
        for row in 0..run.store.row_count(sheet) {
            for column in 0..run.store.col_count(sheet) {
                if let Some(source) = run.store.formula_source(sheet, row, column) {
                    println!("     at {}{} {source}", letter(column), row + 1);
                }
            }
        }
    }
    println!("     values alike: {}; {}", kept == new, unlike(&kept, &new));
    println!("     circles kept {:?}\n     circles new  {:?}", loops(&mut run.store), loops(&mut fresh));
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
    IS_STRICT.with(|strict| strict.set(std::env::var_os("CH_STRICT").is_some()));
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
            if std::env::var("CH_SHOW").is_ok_and(|list| list.contains(&format!("{seed} {step};"))) {
                println!("== shown, seed {seed} step {step}");
                print_picture(&story, is_paged);
            }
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
                print_picture(&small, is_paged);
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
