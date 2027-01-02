//! Throwaway: random edits of tables with formulas, names and rules that read them, undo and redo, and somebody else in between.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use sheetwrite_base::{Axis, LineShift, Lines, Shift};
use sheetwrite_document::{edits_from_json, Change, EditOptions, EditStatus, MoveChange, SheetId, UndoOptions};

use super::{block, cells, workbook_of, Content};
use crate::store::CellStore;
use crate::workbook::Workbook;

const ROWS: usize = 24;
const COLUMNS: usize = 12;
const KINDS: [&str; 6] = ["table", "merge", "validationRule", "conditionalFormat", "note", "name"];

pub(super) struct Rng(u64);
impl Rng {
    pub(super) const fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub(super) fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n as u64) as usize
    }
    fn of<'t>(&mut self, list: &[&'t str]) -> &'t str {
        list[self.next(list.len())]
    }
}

fn letter(column: usize) -> char {
    char::from(b'A' + column as u8)
}

/// The parts of a JSON list, each with its brackets.
fn parts(json: &str) -> Vec<String> {
    let (mut depth, mut is_text, mut is_escaped, mut from) = (0, false, false, 0);
    let mut list = Vec::new();
    for (index, sign) in json.char_indices() {
        if is_text {
            match sign {
                _ if is_escaped => is_escaped = false,
                '\\' => is_escaped = true,
                '"' => is_text = false,
                _ => {}
            }
            continue;
        }
        match sign {
            '"' => is_text = true,
            '{' | '[' => {
                depth += 1;
                if depth == 2 {
                    from = index;
                }
            }
            '}' | ']' => {
                depth -= 1;
                if depth == 1 {
                    list.push(json[from..=index].to_owned());
                }
            }
            _ => {}
        }
    }
    list
}

fn field(json: &str, name: &str) -> Option<String> {
    let rest = &json[json.find(&format!("\"{name}\":\""))? + name.len() + 4..];
    let mut text = String::new();
    let mut signs = rest.chars();
    while let Some(sign) = signs.next() {
        match sign {
            '"' => return Some(text),
            '\\' => text.push(signs.next()?),
            _ => text.push(sign),
        }
    }
    None
}

#[derive(Clone, Debug)]
struct Seen {
    id: String,
    name: String,
    /// First row, first column, last row, last column.
    area: [usize; 4],
    has_header: bool,
    has_totals: bool,
    columns: Vec<String>,
}

fn corners(area: &str) -> [usize; 4] {
    let corner = |text: &str| {
        let split = text.find(|c: char| c.is_ascii_digit()).unwrap();
        let column = text[..split].bytes().fold(0, |sum, sign| sum * 26 + usize::from(sign - b'A') + 1) - 1;
        (text[split..].parse::<usize>().unwrap() - 1, column)
    };
    let (first, last) = area.split_once(':').unwrap_or((area, area));
    let (first, last) = (corner(first), corner(last));
    [first.0, first.1, last.0, last.1]
}

fn tables(store: &CellStore) -> Vec<Seen> {
    let json = store.sheet_objects(0, "table").unwrap_or_default();
    parts(&json)
        .iter()
        .map(|table| {
            let at = table.find("\"columns\":[").unwrap() + 10;
            let mut depth = 0;
            let end = table[at..]
                .char_indices()
                .find_map(|(index, sign)| {
                    match sign {
                        '[' => depth += 1,
                        ']' => depth -= 1,
                        _ => {}
                    }
                    (depth == 0).then_some(at + index)
                })
                .unwrap();
            let own = format!("{}{}", &table[..at], &table[end..]);
            Seen {
                id: field(&own, "id").unwrap(),
                name: field(&own, "name").unwrap(),
                area: corners(&field(&own, "area").unwrap()),
                has_header: !own.contains("\"hideHeader\":true"),
                has_totals: own.contains("\"totals\":true"),
                columns: parts(&table[at..=end]).iter().map(|column| field(column, "name").unwrap()).collect(),
            }
        })
        .collect()
}

/// Every cell with its formula and value, and every object.
pub(super) type State = (BTreeMap<(usize, usize, usize), String>, Vec<String>);

pub(super) fn state(store: &CellStore) -> State {
    let mut all = BTreeMap::new();
    for sheet in 0..2 {
        for row in 0..store.row_count(sheet) {
            for column in 0..store.col_count(sheet) {
                let cell = store.get_cell(sheet, row, column);
                let source = store.formula_source(sheet, row, column);
                if cell.kind() != 0 || source.is_some() {
                    let number = if cell.num() == 0.0 { 0.0 } else { cell.num() };
                    // Known: an undo writes `[@[Units]]` as `[@Units]`.
                    let source = source.unwrap_or_default().replace("[@[", "[@").replace("]]", "]");
                    let text = format!("{}/{number}/{} {source}", cell.kind(), cell.string().unwrap_or_default());
                    all.insert((sheet as usize, row, column), text);
                }
            }
        }
    }
    let mut objects: Vec<String> = KINDS.iter().flat_map(|kind| parts(&store.sheet_objects(0, kind).unwrap_or_default())).collect();
    // On purpose: an undo leaves the highest number of removed columns as it is.
    for object in &mut objects {
        if let Some((start, rest)) = object.split_once(r#","lastRemovedNumber":"#) {
            *object = format!("{start}{}", rest.trim_start_matches(|digit: char| digit.is_ascii_digit()));
        }
    }
    objects.sort();
    (all, objects)
}

pub(super) fn unlike(is: &State, should: &State) -> String {
    let mut told = Vec::new();
    let places: std::collections::BTreeSet<_> = is.0.keys().chain(should.0.keys()).collect();
    for at in places {
        if is.0.get(at) != should.0.get(at) {
            let none = "blank".to_owned();
            told.push(format!("{}!{}{} is {} and not {}", ["Data", "Other"][at.0], letter(at.2), at.1 + 1, is.0.get(at).unwrap_or(&none), should.0.get(at).unwrap_or(&none)));
        }
    }
    told.truncate(5);
    for (one, other, word) in [(&is.1, &should.1, "has"), (&should.1, &is.1, "lacks")] {
        told.extend(one.iter().filter(|object| !other.contains(object)).take(2).map(|object| format!("{word} {object}")));
    }
    told.join("\n      ")
}

/// The same contents in a new workbook: values, then objects, then formulas.
pub(super) fn rebuilt(kept: &CellStore) -> Result<CellStore, String> {
    let mut fresh = CellStore::new();
    for (sheet, id, name) in [(0, "s1", "Data"), (1, "s2", "Other")] {
        let added = fresh.add_sheet(kept.col_count(sheet), kept.row_count(sheet));
        fresh.set_sheet_name(added, id, name);
    }
    for with_formulas in [false, true] {
        fresh.begin_mutation();
        for sheet in 0..2 {
            for row in 0..kept.row_count(sheet) {
                for column in 0..kept.col_count(sheet) {
                    let cell = kept.get_cell(sheet, row, column);
                    if let Some(source) = kept.formula_source(sheet, row, column) {
                        if with_formulas {
                            fresh.set_formula(sheet, row, column, &source, 0);
                        }
                    } else if !with_formulas && kept.spill_anchor_row(sheet, row, column) == u32::MAX {
                        match (cell.kind(), cell.string()) {
                            (0, _) => {}
                            (1, _) => fresh.set_number(sheet, row, column, cell.num(), 0),
                            (3, _) => fresh.set_bool(sheet, row, column, cell.num() != 0.0, 0),
                            (_, text) => fresh.set_string(sheet, row, column, &text.unwrap_or_default(), 0),
                        }
                    }
                }
            }
        }
        fresh.commit_sources();
        if !with_formulas {
            for kind in KINDS {
                for object in parts(&kept.sheet_objects(0, kind).unwrap_or_default()) {
                    let answer = fresh.change_objects(&format!(r#"[{{"type":"{kind}","sheetId":"s1","put":{object}}}]"#));
                    if answer.contains("\"code\"") {
                        return Err(format!("a new workbook refuses {object}: {answer}"));
                    }
                }
            }
        }
    }
    Ok(fresh)
}

thread_local! {
    /// How often a story reached a table without rows.
    static EMPTIED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// What has to hold for every sheet.
pub(super) fn fault(store: &mut CellStore) -> Option<(&'static str, String)> {
    let all = tables(store);
    for table in &all {
        let [top, left, bottom, right] = table.area;
        if table.columns.len() != right + 1 - left {
            return Some(("a table has more or fewer columns than its area", format!("{table:?}")));
        }
        if bottom + 1 - top <= usize::from(table.has_header) + usize::from(table.has_totals) {
            // Only a header keeps a table without rows, and then it has nothing but header and totals.
            if !table.has_header || bottom + 1 - top != usize::from(table.has_header) + usize::from(table.has_totals) {
                return Some(("a table without a row for data", format!("{table:?}")));
            }
            EMPTIED.with(|count| count.set(count.get() + 1));
        }
        if table.has_header {
            for (place, name) in table.columns.iter().enumerate() {
                let cell = store.get_cell(0, top, left + place);
                // Known: an inserted column has a blank header cell.
                if cell.kind() == 0 && store.formula_source(0, top, left + place).is_none() && std::env::var_os("CH_ALL").is_none() {
                    continue;
                }
                if cell.string().as_deref() != Some(name) || store.formula_source(0, top, left + place).is_some() {
                    return Some(("a header cell doesn't show its column", format!("{}{} shows {:?} {}, {table:?}", letter(left + place), top + 1, cell.string(), cell.num())));
                }
            }
        }
        for other in &all {
            let [a, b, c, d] = other.area;
            if other.id != table.id && a <= bottom && c >= top && b <= right && d >= left {
                return Some(("two tables on the same cells", format!("{table:?} {other:?}")));
            }
        }
        for merge in parts(&store.sheet_objects(0, "merge").unwrap_or_default()) {
            let [a, b, c, d] = corners(&field(&merge, "area").unwrap());
            if a <= bottom && c >= top && b <= right && d >= left {
                return Some(("a merge in a table", format!("{table:?} {merge}")));
            }
        }
    }
    let mut fresh = match rebuilt(store) {
        Ok(fresh) => fresh,
        Err(text) => return Some(("a new workbook refuses an object", text)),
    };
    if store.circular_references() != fresh.circular_references() {
        return Some(("another circle than in a new workbook", String::new()));
    }
    if !fresh.circular_references().is_empty() {
        return None;
    }
    let (is, should) = (state(store), state(&fresh));
    (is != should).then(|| ("unlike a new workbook", unlike(&is, &should)))
}

#[derive(Clone, Debug)]
pub(super) enum Step {
    Edit(String),
    Undo,
    Redo,
    /// Somebody else writes a cell, or inserts or removes a line.
    TheirCell(usize, usize, usize),
    TheirLine(bool, bool, usize),
}

fn start() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(sheet, id, name);
    }
    workbook_of(store)
}

struct Run {
    workbook: Workbook,
    /// Numbers that somebody else wrote and that nobody has changed since.
    theirs: Vec<usize>,
    /// What each step back has to show, while nobody else came in between.
    /// `None` for a step from before.
    before: Vec<Option<State>>,
    after: Vec<Option<State>>,
    made: u32,
    refused: BTreeMap<String, u32>,
}

fn number_is_there(store: &CellStore, number: usize) -> bool {
    (0..store.row_count(0)).any(|row| (0..store.col_count(0)).any(|column| {
        let cell = store.get_cell(0, row, column);
        // As a header it's the text of the number.
        let is_text = cell.string().is_some_and(|text| text.to_string() == number.to_string());
        is_text || (cell.kind() == 1 && cell.num() == number as f64 && store.formula_source(0, row, column).is_none())
    }))
}

impl Run {
    /// What others wrote has to stay, or the result has to say so.
    fn lost(&mut self, result: &sheetwrite_document::EditResult) -> Option<String> {
        let store = self.workbook.store();
        let gone: Vec<usize> = self.theirs.iter().copied().filter(|own| !number_is_there(store, *own)).collect();
        self.theirs.retain(|own| !gone.contains(own));
        let says_nothing = result.problems.iter().next().is_none();
        (!gone.is_empty() && says_nothing).then(|| format!("{gone:?} gone, {result:?}"))
    }

    fn step(&mut self, step: &Step) -> Option<(&'static str, String)> {
        let now = state(self.workbook.store());
        match step {
            Step::Edit(edit) => {
                let edits = match edits_from_json(edit) {
                    Ok(edits) => edits,
                    Err(problem) => return Some(("my edit can't be read", format!("{edit} {problem:?}"))),
                };
                let result = self.workbook.edit(edits, &EditOptions::default());
                if result.status == EditStatus::Refused {
                    let action = edit.split('"').nth(3).unwrap_or_default().to_owned();
                    let code = result.problems.iter().next().map(|problem| format!("{:?}: {}", problem.code, problem.message)).unwrap_or_default();
                    *self.refused.entry(format!("{action} {}", code.chars().take(70).collect::<String>())).or_default() += 1;
                    self.theirs.retain(|own| number_is_there(self.workbook.store(), *own));
                    let is = state(self.workbook.store());
                    return (is != now).then(|| ("a refused edit changed something", unlike(&is, &now)));
                }
                self.theirs.retain(|own| number_is_there(self.workbook.store(), *own));
                if result.status == EditStatus::Changed {
                    self.made += 1;
                    self.before.push(Some(now));
                    self.after.clear();
                }
            }
            Step::Undo => {
                let result = self.workbook.undo(&UndoOptions::default());
                let known = self.before.pop();
                if let Some(text) = self.lost(&result) {
                    return Some(("an undo loses somebody else's number without a word", text));
                }
                if result.status == EditStatus::Changed && !matches!(known, Some(Some(_))) {
                    // Somebody else came in between, so only the sheet itself is judged.
                    self.after.push(None);
                }
                if let Some(Some(should)) = known {
                    if result.status != EditStatus::Changed {
                        return Some(("an undo wasn't made", format!("{result:?}")));
                    }
                    let is = state(self.workbook.store());
                    if is != should {
                        return Some(("an undo doesn't restore", unlike(&is, &should)));
                    }
                    self.after.push(Some(now));
                }
            }
            Step::Redo => {
                let result = self.workbook.redo(&UndoOptions::default());
                let known = self.after.pop();
                if let Some(text) = self.lost(&result) {
                    return Some(("a redo loses somebody else's number without a word", text));
                }
                if result.status == EditStatus::Refused && known == Some(None) {
                    // It says that the later ones are gone, too.
                    self.after.clear();
                }
                if result.status == EditStatus::Changed && !matches!(known, Some(Some(_))) {
                    self.before.push(None);
                }
                if let Some(Some(should)) = known {
                    if result.status != EditStatus::Changed {
                        return Some(("a redo wasn't made", format!("{result:?}")));
                    }
                    let is = state(self.workbook.store());
                    if is != should {
                        return Some(("a redo doesn't restore", unlike(&is, &should)));
                    }
                    self.before.push(Some(now));
                }
            }
            Step::TheirCell(row, column, value) => {
                // A header is written together with its table; that isn't one cell.
                let is_in_table = tables(self.workbook.store()).iter().any(|table| {
                    let is_around = table.area[0] <= *row && *row <= table.area[2] && table.area[1] <= *column && *column <= table.area[3];
                    is_around && ((table.has_header && *row == table.area[0]) || (table.has_totals && *row == table.area[2]))
                });
                if is_in_table {
                    return None;
                }
                let change = cells((*row, *column), block(1, 1, &[Content::Number(*value as f64)], None));
                if self.workbook.make_confirmed(vec![change]).is_ok() {
                    self.theirs.push(*value);
                    self.theirs.retain(|own| number_is_there(self.workbook.store(), *own));
                    self.before.iter_mut().chain(&mut self.after).for_each(|known| *known = None);
                }
            }
            Step::TheirLine(is_row, is_insert, at) => {
                let lines = Lines::new(if *is_row { Axis::Row } else { Axis::Column }, *at as u32, 1).unwrap();
                let shift = if *is_insert { LineShift::Insert(lines) } else { LineShift::Remove(lines) };
                let change = Change::Move(MoveChange::Shift { sheet: SheetId::new("s1").unwrap(), shift: Shift::Lines(shift) });
                // One that takes a header away without its table is no edit that anybody can make.
                let takes_header = !is_insert && tables(self.workbook.store()).iter().any(|table| {
                    let [top, left, bottom, right] = table.area;
                    // Here others may take every row from under a header.
                    if *is_row { *at == top && top == bottom } else { *at >= left && *at <= right && left == right }
                });
                if takes_header {
                    return None;
                }
                if self.workbook.make_confirmed(vec![change]).is_ok() {
                    self.theirs.retain(|own| number_is_there(self.workbook.store(), *own));
                    self.before.iter_mut().chain(&mut self.after).for_each(|known| *known = None);
                }
            }
        }
        fault(&mut self.workbook.store)
    }
}

fn area(r: &mut Rng, most_rows: usize, most_columns: usize) -> String {
    let (row, column) = (r.next(10), r.next(7));
    format!("{}{}:{}{}", letter(column), row + 1, letter(column + r.next(most_columns)), row + 1 + r.next(most_rows))
}

fn header(r: &mut Rng) -> &'static str {
    r.of(&["Item", "Units", "Price", "A b", "units", "Column1", "2024", "x"])
}

fn formula(r: &mut Rng, all: &[Seen]) -> String {
    let Some(table) = (!all.is_empty()).then(|| &all[r.next(all.len())]) else {
        return format!("SUM(A1:{}{})", letter(r.next(6)), 1 + r.next(9));
    };
    let (name, column) = (&table.name, &table.columns[r.next(table.columns.len())]);
    let other = &table.columns[r.next(table.columns.len())];
    match r.next(16) {
        0..=2 => format!("SUM({name}[{column}])"),
        3 => format!("COUNTA({name}[#Headers])"),
        4 => format!("ROWS({name})*10+COLUMNS({name}[#All])"),
        5 => format!("IFERROR(SUM({name}[#Totals]),-1)"),
        6 => format!("COUNTA({name}[[#All],[{column}]])"),
        7 => format!("SUM({name}[[{column}]:[{other}]])"),
        8 => format!("INDEX({name}[{column}],1)"),
        9 => format!("{name}[@[{column}]]"),
        10 => format!("SUBTOTAL(109,{name}[{column}])"),
        11 => "SUM(Big)".to_owned(),
        12 => format!("SUMIF({name}[{column}],\">2\",{name}[{other}])"),
        13 => format!("SEQUENCE(ROWS({name}))"),
        14 => format!("LET(t,{name}[{column}],SUM(t)+ROWS(t))"),
        _ => format!("COUNTIFS({name}[{column}],\"<>\",{name}[{other}],\"<9\")"),
    }
}

fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn one_edit(r: &mut Rng, all: &[Seen]) -> String {
    let some = (!all.is_empty()).then(|| all[r.next(all.len())].clone());
    let line = 1 + r.next(12);
    let more = line + r.next(3);
    if r.next(6) == 0 {
        if let Some(table) = &some {
            let [top, left, bottom, right] = table.area;
            let whole = format!("{}{}:{}{}", letter(left), top + 1, letter(right), bottom + 1);
            let other = &all[r.next(all.len())];
            let onto = format!("{}{}", letter(other.area[1]), other.area[0] + 1);
            let place = format!("{}{}", letter(r.next(8)), 1 + r.next(12));
            let data = format!("{}{}:{}{}", letter(left), top + 1 + usize::from(table.has_header), letter(right), bottom + 1 - usize::from(table.has_totals));
            return match r.next(6) {
                0 | 1 => format!(r#"{{"action":"moveCells","source":"Data!{whole}","startCell":"Data!{onto}"}}"#),
                2 => format!(r#"{{"action":"moveCells","source":"Data!{whole}","startCell":"Data!{place}"}}"#),
                3 => format!(r#"{{"action":"copyCells","source":"Data!{whole}","target":"Data!{}"}}"#, if r.next(2) == 0 { onto } else { place }),
                4 => format!(r#"{{"action":"sortRows","target":"Data!{data}","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":{}}}]}}"#, letter(left + r.next(right + 1 - left)), r.next(2) == 0),
                _ => format!(r#"{{"action":"fillCells","source":"Data!{0}{1}","target":"Data!{0}{1}:{0}{2}"}}"#, letter(left + r.next(right + 1 - left)), top + 2, bottom + 1 + r.next(2)),
            };
        }
    }
    match (r.next(24), some) {
        (0 | 1, _) | (2..=13, None) => {
            let name = if r.next(3) == 0 { format!(r#","name":"{}""#, r.of(&["Sales", "Orders", "Big", "sales"])) } else { String::new() };
            format!(r#"{{"action":"createTable","target":"Data!{}","hasHeaderRow":{}{name}}}"#, area(r, 5, 4), r.next(3) > 0)
        }
        (2..=5, Some(table)) => {
            let [top, left, bottom, right] = table.area;
            let around = |r: &mut Rng, at: usize| (at + r.next(4)).saturating_sub(if r.next(2) == 0 { 0 } else { 2 });
            let (first, last) = (around(r, left), around(r, right));
            let end = around(r, bottom).max(top);
            let target = format!("{}{}:{}{}", letter(first.min(last)), if r.next(8) == 0 { top + 2 } else { top + 1 }, letter(last.max(first).min(COLUMNS - 1)), end + 1);
            format!(r#"{{"action":"resizeTable","name":"{}","target":"Data!{target}"}}"#, table.name)
        }
        (6..=9, Some(table)) => {
            let rows = match r.next(4) {
                0 => format!(r#""header":{}"#, r.next(2) == 0),
                1 | 2 => format!(r#""totals":{}"#, r.next(2) == 0),
                _ => format!(r#""header":{},"totals":{}"#, r.next(2) == 0, r.next(2) == 0),
            };
            format!(r#"{{"action":"setTableRows","name":"{}",{rows}}}"#, table.name)
        }
        (10, Some(table)) => format!(r#"{{"action":"tableToCells","name":"{}"}}"#, table.name),
        (11, Some(table)) => format!(
            r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"{}","object":{{"name":"{}"}}}}"#,
            table.id,
            r.of(&["Sales", "Orders", "Stock", "Big"])
        ),
        (12 | 13, Some(table)) => {
            let [top, left, bottom, right] = table.area;
            let row = if r.next(2) == 0 { top } else { top + r.next(bottom + 1 - top) };
            let column = left + r.next(right + 1 - left);
            let value = match r.next(4) {
                0 => r.next(9).to_string(),
                1 => format!(r#"{{"formula":"={}"}}"#, quoted(&formula(r, all))),
                _ => format!("\"{}\"", header(r)),
            };
            format!(r#"{{"action":"writeCells","target":"Data!{}{}","values":[[{value}]]}}"#, letter(column), row + 1)
        }
        (14 | 15, _) => {
            let sheet = r.of(&["Data", "Data", "Other"]);
            format!(r#"{{"action":"writeCells","target":"{sheet}!{}{}","values":[[{{"formula":"={}"}}]]}}"#, letter(r.next(COLUMNS)), 1 + r.next(16), quoted(&formula(r, all)))
        }
        (16, _) => {
            let values: Vec<String> = (0..3).map(|_| format!("[{},\"{}\"]", r.next(9), header(r))).collect();
            format!(r#"{{"action":"writeCells","target":"Data!{0}{1}:{2}{3}","values":[{4}]}}"#, letter(r.next(8)), line, 'X', 0, values.join(","))
        }
        (17, _) => format!(r#"{{"action":"insertCells","target":"Data!{line}:{more}"}}"#),
        (18, _) => format!(r#"{{"action":"deleteCells","target":"Data!{line}:{more}"}}"#),
        (19, _) => {
            let column = letter(r.next(8));
            format!(r#"{{"action":"{}","target":"Data!{column}:{column}"}}"#, r.of(&["insertCells", "deleteCells"]))
        }
        (20, _) => format!(r#"{{"action":"clearCells","target":"Data!{}"}}"#, area(r, 4, 4)),
        (21, _) => {
            let way = r.next(2);
            format!(r#"{{"action":"{}","target":"Data!{}","shift":"{}"}}"#, ["insertCells", "deleteCells"][way], area(r, 3, 3), [r.of(&["down", "right"]), r.of(&["up", "left"])][way])
        }
        (22, _) => format!(r#"{{"action":"mergeCells","target":"Data!{}"}}"#, area(r, 2, 3)),
        _ => format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"Data!{}{}"}}"#, area(r, 4, 3), letter(r.next(8)), 1 + r.next(12)),
    }
}

/// Repairs the target of a write whose size the values say.
fn sized(edit: String) -> String {
    let Some(at) = edit.find(":X0") else { return edit };
    let from = edit[..at].rfind('!').unwrap() + 1;
    let [row, column, ..] = corners(&edit[from..at]);
    format!("{}:{}{}{}", &edit[..at], letter(column + 1), row + 3, &edit[at + 3..])
}

fn first_edits() -> Step {
    let name = r#"{"action":"setObject","sheetName":"Data","type":"name","object":{"name":"Big","target":{"cells":{"sheetId":"s1","area":"B2:B4"}}}}"#;
    let edits = [
        r#"{"action":"writeCells","target":"Data!A1:C4","values":[["Item","Units","Price"],["pen",2,5],["pad",3,4],["ink",7,1]]}"#,
        r#"{"action":"createTable","target":"Data!A1:C4","hasHeaderRow":true,"name":"Sales"}"#,
        r#"{"action":"writeCells","target":"Data!F6:F7","values":[["below"],[4]]}"#,
        r#"{"action":"writeCells","target":"Other!A1:A3","values":[[{"formula":"=SUM(Sales[Units])"}],[{"formula":"=COUNTA(Sales[#All])"}],[{"formula":"=ROWS(Sales)"}]]}"#,
        name,
    ];
    Step::Edit(format!("[{}]", edits.join(",")))
}

fn first_fault(story: &[Step]) -> Option<(&'static str, String)> {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut run = Run { workbook: start(), theirs: Vec::new(), before: Vec::new(), after: Vec::new(), made: 0, refused: BTreeMap::new() };
        story.iter().find_map(|step| run.step(step))
    }));
    result.unwrap_or_else(|_| Some(("STOPPED", String::new())))
}

fn shrink(mut story: Vec<Step>, kind: &str) -> Vec<Step> {
    let mut is_smaller = true;
    while is_smaller {
        is_smaller = false;
        let mut index = 0;
        while index < story.len() {
            let mut fewer = story.clone();
            fewer.remove(index);
            if first_fault(&fewer).is_some_and(|found| found.0 == kind) {
                story = fewer;
                is_smaller = true;
            } else {
                index += 1;
            }
        }
    }
    story
}

fn line(step: &Step) -> String {
    match step {
        Step::Edit(edit) => format!("E {edit}"),
        Step::Undo => "U".into(),
        Step::Redo => "R".into(),
        Step::TheirCell(row, column, value) => format!("C {row} {column} {value}"),
        Step::TheirLine(is_row, is_insert, at) => format!("L {} {} {at}", usize::from(*is_row), usize::from(*is_insert)),
    }
}

fn step_of(line: &str) -> Step {
    let numbers = || line[1..].split_whitespace().map(|part| part.parse::<usize>().unwrap()).collect::<Vec<_>>();
    match &line[..1] {
        "E" => Step::Edit(line[2..].to_owned()),
        "U" => Step::Undo,
        "R" => Step::Redo,
        "C" => Step::TheirCell(numbers()[0], numbers()[1], numbers()[2]),
        _ => Step::TheirLine(numbers()[0] == 1, numbers()[1] == 1, numbers()[2]),
    }
}

/// Runs the steps of the file CH_REPLAY, one in each line.
#[test]
fn challenge_replay() {
    let Ok(path) = std::env::var("CH_REPLAY") else { return };
    let story: Vec<Step> = std::fs::read_to_string(path).unwrap().lines().filter(|line| !line.is_empty()).map(step_of).collect();
    let mut run = Run { workbook: start(), theirs: Vec::new(), before: Vec::new(), after: Vec::new(), made: 0, refused: BTreeMap::new() };
    for (index, step) in story.iter().enumerate() {
        if let Some((kind, text)) = run.step(step) {
            println!("## replay {kind} at {index}: {text}");
            return;
        }
        if std::env::var_os("CH_TELL").is_some() {
            println!("-- {index} {}\n   refused {:?}\n   {:?}", line(step), run.refused, tables(run.workbook.store()));
            for (at, cell) in state(run.workbook.store()).0 {
                println!("      {}!{}{} {cell}", ["Data", "Other"][at.0], letter(at.2), at.1 + 1);
            }
        }
    }
    println!("## replay right, {} made", run.made);
}

#[test]
fn challenge_table_stories() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, count, steps, most) = (read("CH_FROM", 1), read("CH_COUNT", 300), read("CH_STEPS", 20), read("CH_MOST", 2));
    let old = take_hook();
    set_hook(Box::new(|info| println!("!! {} {}", info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default(), info.payload().downcast_ref::<String>().map(|s| s.chars().take(120).collect::<String>()).or(info.payload().downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_default())));
    let mut kinds: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    let mut refused: BTreeMap<String, u32> = BTreeMap::new();
    let (mut made, mut ran) = (0, 0);
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let with_others = seed % 3 == 0;
        let mut run = Run { workbook: start(), theirs: Vec::new(), before: Vec::new(), after: Vec::new(), made: 0, refused: BTreeMap::new() };
        let mut story = Vec::new();
        for step in 0..steps {
            let all = tables(run.workbook.store());
            let next = match r.next(12) {
                _ if step == 0 && seed % 5 != 0 => first_edits(),
                0 | 1 => Step::Undo,
                2 => Step::Redo,
                // Each number only once, so that it can be found again.
                3 if with_others => Step::TheirCell(r.next(14), r.next(8), 1000 + step as usize),
                4 if with_others => Step::TheirLine(r.next(2) == 0, r.next(2) == 0, r.next(12)),
                _ => {
                    let list: Vec<String> = (0..if r.next(4) == 0 { 2 } else { 1 }).map(|_| sized(one_edit(&mut r, &all))).collect();
                    Step::Edit(format!("[{}]", list.join(",")))
                }
            };
            story.push(next);
            ran += 1;
            if let Ok(folder) = std::env::var("CH_KEEP") {
                std::fs::write(format!("{folder}/last-story.txt"), story.iter().map(line).collect::<Vec<_>>().join("\n")).unwrap();
            }
            let found = catch_unwind(AssertUnwindSafe(|| run.step(story.last().unwrap()))).unwrap_or(Some(("STOPPED", String::new())));
            let Some((kind, text)) = found else { continue };
            let entry = kinds.entry(kind).or_insert((0, seed));
            entry.0 += 1;
            if entry.0 <= most {
                let small = shrink(story.clone(), kind);
                let end = first_fault(&small).map_or(text, |found| found.1);
                println!("== {kind}, seed {seed}\n   {end}");
                for step in &small {
                    println!("     {step:?}");
                }
            }
            break;
        }
        made += run.made;
        for (why, times) in run.refused {
            *refused.entry(why).or_default() += times;
        }
    }
    set_hook(old);
    println!("## emptied tables seen {} times", EMPTIED.with(std::cell::Cell::get));
    println!("## {count} stories, {ran} steps, {made} edits made, {} refused", refused.values().sum::<u32>());
    for (why, times) in refused {
        println!("## refused {times} x {why}");
    }
    for (kind, (times, seed)) in kinds {
        println!("## FAULT {times} x {kind}, first in seed {seed}");
    }
}
