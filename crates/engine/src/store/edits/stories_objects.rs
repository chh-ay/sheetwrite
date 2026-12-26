//! Review only: my cuts, pushes, lines and sorts beside objects that somebody else puts there, then undo and redo.
//! The measure is a twin: the same story once more, in which an ordinary edit does what the undo would do.
//! - A cut or a push is held exactly when an object that came after it would change there at all, or lies on cells that
//!   the undo pastes over or removes: my old values would come into the middle of their table.
//! - Taking lines away is held exactly when one of its areas would be gone, or the object would be gone or torn there,
//!   or a table would lose all rows below its header. An ordinary edit leaves it a blank one, an undo can't.
//! - A sort is never held; the document may refuse it when a newer merge or table lies across the sorted cells.
//! - What holds is named. What was there before my edit is back where it was, with all its fields.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_document::UndoOptions as UndoOpts; // the script puts UndoOptions here where it exists
use sheetwrite_document::{edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditResult, EditStatus, ObjectChanges};

use crate::store::CellStore;
use crate::Workbook;

const ROWS: usize = 12;
const COLUMNS: usize = 8;
const END: usize = 1 << 20;
const KINDS: [&str; 6] = ["note", "link", "merge", "validationRule", "conditionalFormat", "table"];

type Rect = (usize, usize, usize, usize);

struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % limit
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// The ordinary edits that do the same as the undo and the redo.
    Moves { back: Way, again: Way },
    Inserted { lines: Rect, back: String },
    Deleted { lines: Rect, again: String },
    Sorted(Rect),
    /// Whole rows to another place: two objects can come together that were apart.
    LineMove { back: String, again: String },
}

/// An ordinary edit, the cells that it moves, and those that it pastes over or removes.
#[derive(Clone, Debug)]
struct Way { edit: String, moved: (usize, Rect), wiped: Option<(usize, Rect)> }

#[derive(Clone, Debug)]
struct Seen { sheet: usize, areas: Vec<Rect>, kind: &'static str, rest: String }
/// The same cells can be written as other areas.
impl PartialEq for Seen {
    fn eq(&self, other: &Self) -> bool {
        let cells = |own: &Self| own.areas.iter().flat_map(|of| (of.0..=of.2).flat_map(move |row| (of.1..=of.3).map(move |column| (row, column)))).collect::<BTreeSet<_>>();
        (self.sheet, self.kind, &self.rest) == (other.sheet, other.kind, &other.rest) && (self.areas == other.areas || cells(self) == cells(other))
    }
}

fn name(row: usize, column: usize) -> String { format!("{}{}", char::from(b'A' + column as u8), row + 1) }
fn area(of: Rect) -> String { if (of.0, of.1) == (of.2, of.3) { name(of.0, of.1) } else { format!("{}:{}", name(of.0, of.1), name(of.2, of.3)) } }
fn cell(text: &str) -> (usize, usize) { (text[1..].parse::<usize>().unwrap() - 1, (text.as_bytes()[0] - b'A') as usize) }
fn rect(text: &str) -> Rect { let (one, last) = text.split_once(':').unwrap_or((text, text)); let (a, b) = (cell(one), cell(last)); (a.0, a.1, b.0, b.1) }
fn meet(a: Rect, b: Rect) -> bool { a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3 }
fn covers(a: Rect, b: Rect) -> bool { a.0 <= b.0 && a.1 <= b.1 && a.2 >= b.2 && a.3 >= b.3 }

fn seen(store: &CellStore) -> BTreeMap<usize, Seen> {
    let mut all = BTreeMap::new();
    for sheet in 0..2_usize { for kind in KINDS {
        let Some(json) = store.sheet_objects(sheet as u32, kind) else { continue };
        for one in json.split("{\"id\":\"o").skip(1) {
            let id: usize = one[..one.find('"').unwrap()].parse().unwrap();
            let mut areas: Vec<Rect> = if let Some(at) = one.find("\"areas\":[") {
                let list = &one[at + 9..]; list[..list.find(']').unwrap()].split(',').map(|own| rect(own.trim_matches('"'))).collect()
            } else {
                let at = one.find("\"area\":\"").map(|at| at + 8).or_else(|| one.find("\"cell\":\"").map(|at| at + 8)).unwrap();
                let own = &one[at..]; vec![rect(&own[..own.find('"').unwrap()])]
            };
            areas.sort_unstable();
            let mut rest = one[one.find('"').unwrap()..].trim_end_matches([',', ']', '}']).to_owned();
            for (key, close) in [("\"areas\":[", ']'), ("\"area\":\"", '"'), ("\"cell\":\"", '"')] {
                if let Some(at) = rest.find(key) { let from = at + key.len(); let end = from + rest[from..].find(close).unwrap(); rest.replace_range(from..end, ""); break; }
            }
            all.insert(id, Seen { sheet, areas, kind, rest });
        }
    } }
    all
}

fn cells_shown(store: &CellStore) -> Vec<String> {
    let mut all = Vec::new();
    for sheet in 0..2_u32 { let of = &store.sheets[sheet as usize].cells; for row in 0..of.row_count() { for column in 0..of.n_cols() {
        if let Some(text) = store.get_cell(sheet, row, column).string() { all.push(format!("{sheet}{}={text}", name(row, column))); }
    } } }
    all
}

fn codes(result: &EditResult) -> String {
    result.problems.iter().map(|one| format!("{:?}", one.code)).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(",")
}

fn a_rect(random: &mut Random, high: usize, wide: usize) -> Rect {
    let (row, column) = (random.below(ROWS), random.below(COLUMNS));
    (row, column, (row + random.below(high)).min(ROWS - 1), (column + random.below(wide)).min(COLUMNS - 1))
}

fn my_edit(random: &mut Random) -> (String, Step) {
    let of = a_rect(random, 3, 3);
    match random.below(11) {
        0 | 1 | 2 => {
            let (from, to) = [(0, 0), (0, 1), (1, 0)][random.below(3)];
            let first = (random.below(ROWS - (of.2 - of.0)), random.below(COLUMNS - (of.3 - of.1)));
            let target = (first.0, first.1, first.0 + of.2 - of.0, first.1 + of.3 - of.1);
            let names = ["Data", "Other"];
            let cut = |from: usize, of: Rect, to: usize, at: Rect| format!(r#"{{"action":"moveCells","source":"{}!{}","startCell":"{}!{}"}}"#, names[from], area(of), names[to], name(at.0, at.1));
            let again = cut(from, of, to, target);
            let back = Way { edit: cut(to, target, from, of), moved: (to, target), wiped: Some((from, of)) };
            (again.clone(), Step::Moves { back, again: Way { edit: again, moved: (from, of), wiped: Some((to, target)) } })
        }
        3 | 4 => {
            let (is_insert, is_down) = (random.below(2) == 0, random.below(2) == 0);
            let push = |is_insert: bool| {
                let (action, shift) = match (is_insert, is_down) { (true, true) => ("insertCells", "down"), (true, false) => ("insertCells", "right"), (false, true) => ("deleteCells", "up"), (false, false) => ("deleteCells", "left") };
                format!(r#"{{"action":"{action}","target":"Data!{}:{}","shift":"{shift}"}}"#, name(of.0, of.1), name(of.2, of.3))
            };
            // An ordinary insert makes a rule above it longer, an undo doesn't touch it.
            let way = |is_insert: bool| Way { edit: push(is_insert), moved: (0, if is_down { (of.0, of.1, END, of.3) } else { (of.0, of.1, of.2, END) }), wiped: (!is_insert).then_some((0, of)) };
            (push(is_insert), Step::Moves { back: way(!is_insert), again: way(is_insert) })
        }
        9 | 10 => {
            let (first, last) = (of.0 + 1, of.2 + 1);
            let high = last - first + 1;
            let places: Vec<usize> = (1..=ROWS).filter(|&row| row < first || row > last + 1).collect();
            let to = places[random.below(places.len())];
            let edit = |first: usize, last: usize, to: usize| format!(r#"{{"action":"moveCells","source":"Data!{first}:{last}","startCell":"Data!A{to}","destinationMode":"insert"}}"#);
            let back = if to > last { edit(to - high, to - 1, first) } else { edit(to, to + high - 1, last + 1) };
            let again = edit(first, last, to);
            (again.clone(), Step::LineMove { back, again })
        }
        8 => {
            let of = a_rect(random, 6, 5);
            (format!(r#"{{"action":"sortRows","target":"Data!{}:{}","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#, name(of.0, of.1), name(of.2, of.3), char::from(b'A' + of.1 as u8)), Step::Sorted(of))
        }
        own => {
            let is_rows = own == 5 || (own == 7 && random.below(2) == 0);
            let lines = if is_rows { (of.0, 0, of.2, END) } else { (0, of.1, END, of.3) };
            let target = if is_rows { format!("{}:{}", of.0 + 1, of.2 + 1) } else { format!("{}:{}", char::from(b'A' + of.1 as u8), char::from(b'A' + of.3 as u8)) };
            let edit = |action: &str| format!(r#"{{"action":"{action}","target":"Data!{target}"}}"#);
            if own < 7 { (edit("insertCells"), Step::Inserted { lines, back: edit("deleteCells") }) } else { (edit("deleteCells"), Step::Deleted { lines, again: edit("deleteCells") }) }
        }
    }
}

/// All of these cells to a free place of the other sheet.
fn a_cut_to_other(random: &mut Random, of: Rect) -> (String, Step) {
    let first = (random.below(ROWS - (of.2 - of.0)), random.below(COLUMNS - (of.3 - of.1)));
    let target = (first.0, first.1, first.0 + of.2 - of.0, first.1 + of.3 - of.1);
    let again = format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"Other!{}"}}"#, area(of), name(target.0, target.1));
    let back = format!(r#"{{"action":"moveCells","source":"Other!{}","startCell":"Data!{}"}}"#, area(target), name(of.0, of.1));
    let step = Step::Moves { back: Way { edit: back, moved: (1, target), wiped: Some((0, of)) }, again: Way { edit: again.clone(), moved: (0, of), wiped: Some((1, target)) } };
    (again, step)
}

fn an_object(random: &mut Random, id: usize) -> (usize, String) {
    let kind = KINDS[random.below(6)];
    let sheet = usize::from(random.below(5) == 0);
    let of = a_rect(random, 4, 3);
    let more = a_rect(random, 2, 2);
    let areas = if random.below(3) == 0 && !meet(of, more) { format!("\"{}\",\"{}\"", area(of), area(more)) } else { format!("\"{}\"", area(of)) };
    let put = match kind {
        "note" => format!(r#"{{"id":"o{id}","cell":"{}","text":"theirs"}}"#, name(of.0, of.1)),
        "link" => format!(r#"{{"id":"o{id}","areas":[{areas}],"target":{{"web":"https://example.com"}}}}"#),
        "merge" => format!(r#"{{"id":"o{id}","area":"{}"}}"#, area(of)),
        "validationRule" => format!(r#"{{"id":"o{id}","areas":[{areas}],"alert":{{"style":"stop"}},"condition":{{"decimal":{{"compare":{{"less":"={id}"}}}}}}}}"#), // equal rules are joined
        "conditionalFormat" => format!(r#"{{"id":"o{id}","areas":[{areas}],"priority":{id},"condition":{{"formula":"={id}>0"}}}}"#),
        _ => {
            let columns: Vec<_> = (0..=of.3 - of.1).map(|at| format!(r#"{{"id":"c{at}","name":"c{at}"}}"#)).collect();
            format!(r#"{{"id":"o{id}","name":"Table{id}","area":"{}","columns":[{}]}}"#, area(of), columns.join(","))
        }
    };
    (sheet, format!(r#"[{{"type":"{kind}","sheetId":"s{}","put":{put}}}]"#, sheet + 1))
}

/// Deletes just the rows of this merge.
fn a_deletion_of(of: Rect) -> (String, Step) {
    let again = format!(r#"{{"action":"deleteCells","target":"Data!{}:{}"}}"#, of.0 + 1, of.2 + 1);
    (again.clone(), Step::Deleted { lines: (of.0, 0, of.2, END), again })
}

/// A newer table around the gap that my deleted rows left, over the columns of a merge that went with them.
fn a_table_around(id: usize, gap: usize, merge: Rect) -> (usize, String) {
    let first = merge.1.min(COLUMNS - 3);
    let of = (gap - 1, first, (gap + 1).min(ROWS - 1), first + 2);
    (0, format!(r#"[{{"type":"table","sheetId":"s1","put":{{"id":"o{id}","name":"Table{id}","area":"{}","columns":[{{"id":"c0","name":"c0"}},{{"id":"c1","name":"c1"}},{{"id":"c2","name":"c2"}}]}}}}]"#, area(of)))
}

/// A newer table over the place that my rows came from, or a newer merge on the moved rows: together only after the undo.
fn an_object_that_meets(random: &mut Random, id: usize, edit: &str) -> (usize, String) {
    let number = |after: &str| { let own = &edit[edit.find(after).unwrap() + after.len()..]; own[..own.find(|one: char| !one.is_ascii_digit()).unwrap()].parse::<usize>().unwrap() };
    let (first, to) = (number("Data!"), number("Data!A"));
    let high = number(&format!("Data!{first}:")) - first + 1;
    let (gap, moved) = if to > first { (first, to - high) } else { (first + high, to) };
    let column = random.below(COLUMNS - 3);
    let put = if random.below(2) == 0 {
        let of = (gap.saturating_sub(3), column, (gap + 1).min(ROWS - 1), column + 2);
        format!(r#"{{"type":"table","sheetId":"s1","put":{{"id":"o{id}","name":"Table{id}","area":"{}","columns":[{{"id":"c0","name":"c0"}},{{"id":"c1","name":"c1"}},{{"id":"c2","name":"c2"}}]}}}}"#, area(of))
    } else {
        let row = (moved - 1 + random.below(high)).min(ROWS - 1);
        format!(r#"{{"type":"merge","sheetId":"s1","put":{{"id":"o{id}","area":"{}"}}}}"#, area((row, column, row, column + 1)))
    };
    (0, format!("[{put}]"))
}

fn a_store(seed: u64) -> (CellStore, Random) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut store = CellStore::new();
    for (id, title) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(sheet, id, title);
        for row in 0..ROWS { for column in 0..COLUMNS { if random.below(5) > 0 { store.set_string(sheet, row, column, &format!("{id}{}{}", random.below(9), name(row, column)), 0); } } }
    }
    store.commit_sources();
    (store, random)
}

#[derive(Clone, Debug)]
enum Turn { Mine(String), Theirs(String), Undo, Redo }

fn make(book: &mut Workbook, edit: &str) -> EditResult { book.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &EditOptions::default()) }

/// The newer objects that the edit changes in a twin of the workbook: `None` where one is gone.
/// `Err` says why the document refuses it there.
fn in_twin(seed: u64, turns: &[Turn], edit: &str, newer: &BTreeMap<usize, Seen>) -> Result<BTreeMap<usize, Option<Seen>>, String> {
    let mut book = Workbook::new(a_store(seed).0);
    for turn in turns { match turn {
        Turn::Mine(edit) => { make(&mut book, edit); }
        Turn::Theirs(change) => { let _ = book.make_confirmed(vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(change).unwrap()))]); }
        Turn::Undo => { book.undo(&UndoOpts::default()); }
        Turn::Redo => { book.redo(&UndoOpts::default()); }
    } }
    let result = make(&mut book, edit);
    if result.status == EditStatus::Refused { return Err(codes(&result)); }
    let after = seen(book.store());
    Ok(newer.iter().filter(|(id, own)| after.get(id) != Some(own)).map(|(id, _)| (*id, after.get(id).cloned())).collect())
}

#[derive(Debug, PartialEq)]
enum Expected { Made, Held(Vec<usize>), MaySplit }

fn expected(seed: u64, turns: &[Turn], step: &Step, is_undo: bool, newer: &BTreeMap<usize, Seen>) -> (Expected, String) {
    if newer.is_empty() { return (Expected::Made, String::new()); }
    let (edit, way, lines) = match step {
        Step::Moves { back, again } => { let way = if is_undo { back } else { again }; (&way.edit, Some(way), (0, 0, 0, 0)) }
        Step::Inserted { lines, back } if is_undo => (back, None, *lines),
        Step::Deleted { lines, again } if !is_undo => (again, None, *lines),
        Step::LineMove { back, again } => (if is_undo { back } else { again }, None, (0, 0, END, END)),
        Step::Inserted { .. } | Step::Deleted { .. } => return (Expected::Made, String::new()),
        Step::Sorted(of) => {
            let lies_there = newer.values().any(|own| own.sheet == 0 && ["merge", "table"].contains(&own.kind) && own.areas.iter().any(|&one| meet(one, *of)));
            return (if lies_there { Expected::MaySplit } else { Expected::Made }, String::new());
        }
    };
    let twin = in_twin(seed, turns, edit, newer);
    let text = format!("in the twin, {edit}: {twin:?}");
    // An ordinary move may not take a row out of a table, an undo may: then only what is left afterwards counts.
    if matches!(step, Step::LineMove { .. }) && twin.is_err() { return (Expected::MaySplit, text); }
    let lies_on = |own: &Seen, (sheet, of): (usize, Rect)| own.sheet == sheet && own.areas.iter().any(|&one| meet(one, of));
    let changed = |id: &usize| twin.as_ref().map_or(true, |all| all.contains_key(id));
    let gone = |id: &usize| twin.as_ref().map_or(true, |all| matches!(all.get(id), Some(None)));
    let holds: Vec<usize> = newer.iter().filter(|(id, own)| match way {
        Some(way) => (changed(id) && lies_on(own, way.moved)) || way.wiped.is_some_and(|of| lies_on(own, of)),
        None if matches!(step, Step::LineMove { .. }) => own.sheet == 0 && gone(id),
        None => own.sheet == 0 && (own.areas.iter().any(|&one| covers(lines, one) || (own.kind == "table" && one.2 > one.0 && covers(lines, (one.0 + 1, one.1, one.2, one.3)))) || (gone(id) && own.areas.iter().any(|&one| meet(one, lines)))),
    }).map(|(id, _)| *id).collect();
    (if holds.is_empty() { Expected::Made } else { Expected::Held(holds) }, text)
}

/// Whether a problem names a cell of one of them.
fn names_one(result: &EditResult, ids: &[usize], now: &BTreeMap<usize, Seen>) -> bool {
    result.problems.iter().flat_map(|one| one.location.iter().chain(one.places.iter().flat_map(|own| own.as_slice()))).any(|reference| {
        let sheet = usize::from(reference.sheet_name() == Some("Other"));
        reference.areas().iter().any(|own| {
            let named = (own.first().row.index() as usize, own.first().col.index() as usize, own.last().row.index() as usize, own.last().col.index() as usize);
            ids.iter().any(|id| now[id].sheet == sheet && now[id].areas.iter().any(|&one| meet(one, named)))
        })
    })
}

#[test]
fn object_stories() {
    let from_env = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (stories, first) = (from_env("STORIES", 4000), from_env("SEED", 1));
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for seed in first..first + stories {
        let (store, mut random) = a_store(seed);
        let mut turns: Vec<Turn> = Vec::new();
        let mut book = Workbook::new(store);
        let mut log: Vec<String> = Vec::new();
        let mut time = 0;
        let mut put_at: BTreeMap<usize, usize> = BTreeMap::new();
        // By the time of my step: the objects that it removed.
        let mut gone_by_me: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        // My step, when it was made, and the objects and cells before and after it.
        let mut undo: Vec<(Step, usize, BTreeMap<usize, Seen>)> = Vec::new();
        let mut redo: Vec<(Step, usize, BTreeMap<usize, Seen>)> = Vec::new();
        let mut bad = |what: String, log: &[String], text: String| {
            let entry = wrong.entry(what).or_insert_with(|| (0, format!("seed {seed}\n      {}\n      => {text}", log.join("\n      "))));
            entry.0 += 1;
        };
        for _ in 0..4 + random.below(8) {
            time += 1;
            match random.below(7) {
                0 | 1 => {
                    let before = seen(book.store());
                    let merged = before.values().find(|own| own.kind == "merge" && own.sheet == 0 && own.areas[0].2 < ROWS && own.areas[0].3 < COLUMNS).map(|own| own.areas[0]);
                    let (edit, step) = match merged { Some(of) => match random.below(4) { 0 => a_cut_to_other(&mut random, of), 1 => a_deletion_of(of), _ => my_edit(&mut random) }, None => my_edit(&mut random) };
                    let result = book.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &EditOptions::default());
                    *count.entry(format!("my edit {:?}", result.status)).or_default() += 1;
                    if result.status == EditStatus::Changed { log.push(format!("I: {edit}")); turns.push(Turn::Mine(edit.clone())); let after = seen(book.store()); gone_by_me.insert(time, before.keys().filter(|id| !after.contains_key(id)).copied().collect()); undo.push((step, time, before)); redo.clear(); }
                }
                2 | 3 => {
                    let merge_gone = undo.last().and_then(|(_, made, before)| gone_by_me.get(made)?.iter().map(|id| &before[id]).find(|own| own.kind == "merge").map(|own| own.areas[0]));
                    let (sheet, change) = match undo.last() {
                        Some((Step::Deleted { lines, .. }, ..)) if lines.1 == 0 && lines.0 > 0 && lines.0 < ROWS - 1 && merge_gone.is_some() && random.below(2) == 0 => a_table_around(time, lines.0, merge_gone.unwrap()),
                        Some((Step::LineMove { again, .. }, ..)) if random.below(3) > 0 => an_object_that_meets(&mut random, time, again),
                        // Something elsewhere on the sheet that I cut to.
                        Some((Step::Moves { back, .. }, ..)) if back.moved.0 == 1 && random.below(2) == 0 => {
                            let of = a_rect(&mut random, 2, 3);
                            (1, format!(r#"[{{"type":"merge","sheetId":"s2","put":{{"id":"o{time}","area":"{}"}}}}]"#, area(of)))
                        }
                        _ => an_object(&mut random, time),
                    };
                    // A merge of one cell, for example.
                    let Ok(changes) = from_json::<ObjectChanges>(&change) else { continue };
                    if book.make_confirmed(vec![Change::Document(DocumentChanges::from(changes))]).is_ok() {
                        let _ = sheet;
                        log.push(format!("other: {change}")); turns.push(Turn::Theirs(change.clone()));
                        put_at.insert(time, time);
                        *count.entry("their object".to_owned()).or_default() += 1;
                    } else { *count.entry("their object is refused by the document".to_owned()).or_default() += 1; }
                }
                turn => {
                    let is_undo = turn < 6;
                    let word = if is_undo { "undo" } else { "redo" };
                    let Some((step, made, old)) = (if is_undo { undo.last() } else { redo.last() }).cloned() else { continue };
                    let now = seen(book.store());
                    let cells = cells_shown(book.store());
                    let newer: BTreeMap<usize, Seen> = now.iter().filter(|(id, _)| put_at[id] > made).map(|(id, own)| (*id, own.clone())).collect();
                    let (expected, why) = expected(seed, &turns, &step, is_undo, &newer);
                    turns.push(if is_undo { Turn::Undo } else { Turn::Redo });
                    let result = if is_undo { book.undo(&UndoOpts::default()) } else { book.redo(&UndoOpts::default()) };
                    let after = seen(book.store());
                    let kind = match step { Step::Moves { .. } => "a cut or push", Step::Inserted { .. } => "inserted lines", Step::Deleted { .. } => "deleted lines", Step::Sorted(_) => "a sort", Step::LineMove { .. } => "moved lines" };
                    log.push(format!("{word}: {:?} {}", result.status, codes(&result)));
                    *count.entry(format!("{word} of {kind}: {:?} {}", result.status, codes(&result))).or_default() += 1;
                    let is_made = result.status == EditStatus::Changed;
                    let reason = codes(&result);
                    match (&expected, is_made) {
                        (Expected::Held(ids), true) => bad(format!("{word} of {kind} is made although a newer {} would hold it", newer[&ids[0]].kind), &log, format!("{:?} -> {:?}\n      {why}", now[&ids[0]], after.get(&ids[0]))),
                        (Expected::Held(ids), false) => {
                            if reason != "ChangedByOther" { bad(format!("{word} of {kind} is refused with another reason, {reason}"), &log, why.clone()); }
                            if !names_one(&result, ids, &now) { bad(format!("{word} of {kind} is refused and doesn't name the newer {}", newer[&ids[0]].kind), &log, format!("{:?}\n      {why}", result.problems)); }
                        }
                        (Expected::Made, false) => bad(format!("{word} of {kind} is refused although no newer object would change, {reason}"), &log, format!("newer {newer:?}\n      {why}")),
                        (Expected::MaySplit, false) => if !["SplitsMerge", "SplitsTable"].contains(&reason.as_str()) && !(matches!(step, Step::LineMove { .. }) && reason == "ChangedByOther") { bad(format!("{word} of a sort is refused with another reason, {reason}"), &log, String::new()); }
                        (Expected::Made | Expected::MaySplit, true) => {}
                    }
                    if !is_made {
                        if now != after || cells != cells_shown(book.store()) { bad(format!("a refused {word} changes something"), &log, String::new()); }
                        break;
                    }
                    for (id, own) in &newer {
                        match after.get(id) {
                            None => bad(format!("{word} of {kind} removes a newer {}", own.kind), &log, format!("o{id} {own:?}")),
                            Some(is) if matches!(step, Step::Moves { .. }) && is != own => bad(format!("{word} of {kind} moves a newer {}", own.kind), &log, format!("o{id} {own:?} -> {is:?}")),
                            Some(is) if matches!(step, Step::Sorted(_)) && ["merge", "table"].contains(&own.kind) && (is.areas[0].2 - is.areas[0].0, is.areas[0].3 - is.areas[0].1) != (own.areas[0].2 - own.areas[0].0, own.areas[0].3 - own.areas[0].1) => bad(format!("{word} of a sort tears a newer {}", own.kind), &log, format!("o{id} {own:?} -> {is:?}")),
                            Some(_) => {}
                        }
                    }
                    // What my edit removed is back, or somebody is told.
                    if is_undo { for id in gone_by_me.get(&made).into_iter().flatten() {
                        if !after.contains_key(id) && result.problems.is_empty() { bad(format!("{word} of {kind}: a {} that my edit removed doesn't come back, and nobody says so", old[id].kind), &log, format!("o{id} {:?}", old[id])); }
                    } } else { gone_by_me.insert(time, now.keys().filter(|id| !after.contains_key(id)).copied().collect()); }
                    // Without a newer object, everything older is as it was before my edit.
                    // Their new table removes their own merge under it.
                    if is_undo { for (id, own) in old.iter().filter(|(id, _)| now.contains_key(id)) {
                        match after.get(id) {
                            Some(is) if is == own => {}
                            is => bad(format!("{word} of {kind} doesn't bring back an older {}{}", own.kind, if newer.is_empty() { "" } else { ", with newer objects" }), &log, format!("o{id} {own:?} -> {is:?}")),
                        }
                    } }
                    let mut done = if is_undo { undo.pop() } else { redo.pop() }.unwrap();
                    // The way back leads to what stands here now, with every object that is there already.
                    done.1 = time;
                    if is_undo { redo.push(done); } else { undo.push(done); }
                }
            }
        }
    }
    for (what, times) in &count { println!("OBJECT COUNT {times} {what}"); }
    for (what, (times, example)) in &wrong { println!("OBJECT WRONG {times} x {what}\n   {example}"); }
    println!("OBJECT {stories} stories from seed {first}, {} kinds wrong", wrong.len());
}
