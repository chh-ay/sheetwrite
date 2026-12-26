//! Review only: one to three edits of mine wait for the server while somebody else's edits are accepted, with lost
//! answers and reloads. The rule: every text that I typed is in the workbook afterwards, or it is named with its content.
//! Each text is there only once ("u7" was there at the start, "m3" is mine, "t2" is theirs), so nothing can hide.
//! `Client` is the adapter: today it carries the waiting edits with `PassedEdit`; with `arrive` only its three
//! functions `receive`, `shown` and `reload` change.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_document::{apply_edits, edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditStatus, ObjectChanges, PassedEdit, Permissions};

use super::changes_in_steps::WholeEdit;
use super::confirmed_changes::changes_of;
use super::open_workbook::{MadeEdit, OpenWorkbook};
use crate::shown_numbers::NumberFormatter;
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;

const ROWS: usize = 10;
const COLUMNS: usize = 7;
type Rect = (usize, usize, usize, usize);
type Place = (usize, usize, usize);

struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % limit
    }
}

fn name(row: usize, column: usize) -> String { format!("{}{}", char::from(b'A' + column as u8), row + 1) }
fn area(of: Rect) -> String { if (of.0, of.1) == (of.2, of.3) { name(of.0, of.1) } else { format!("{}:{}", name(of.0, of.1), name(of.2, of.3)) } }
fn a_rect(random: &mut Random, high: usize, wide: usize) -> Rect {
    let (row, column) = (random.below(ROWS), random.below(COLUMNS));
    (row, column, (row + random.below(high)).min(ROWS - 1), (column + random.below(wide)).min(COLUMNS - 1))
}

fn a_store(seed: u64) -> CellStore {
    let mut random = Random(seed.wrapping_mul(0xA24B_AED4_963E_E407));
    let mut store = CellStore::new();
    for (id, title) in [("s1", "Data"), ("s2", "Other")] { let sheet = store.add_sheet(COLUMNS, ROWS); store.set_sheet_name(sheet, id, title); }
    let mut number = 0;
    for sheet in 0..2_u32 { for row in 0..ROWS { for column in 0..COLUMNS { number += 1; if random.below(4) > 0 { store.set_string(sheet, row, column, &format!("u{number}"), 0); } } } }
    store.commit_sources();
    // The bold style has the same number in every copy of the workbook.
    changes_by(&mut store, r#"{"action":"setCellStyle","target":"Other!A1","style":{"font":{"bold":true}}}"#).unwrap();
    store
}

/// The changes of an ordinary edit. The store has them afterwards.
fn changes_by(store: &mut CellStore, edit: &str) -> Option<Vec<Change>> {
    let (numbers, permissions) = (NumberFormatter::default(), Permissions::default());
    let read = |text: &str, format: Option<&str>, locale: &str| numbers.typed_input(text, format, locale);
    let list = edits_from_json(&format!("[{edit}]")).unwrap_or_else(|_| panic!("{edit}"));
    let mut made: Option<MadeEdit> = None;
    let result = apply_edits(list, OpenWorkbook::new(store, WholeEdit::New, &permissions, &read, &mut made), &EditOptions::default());
    if result.status != EditStatus::Changed { return None; }
    // Taken back and made again: what makes it again are its changes.
    // Whoever asked throws the store away when there is no answer.
    let forward = match store.make_undo(&made?.changes.undo) { Ok(back) => back.undo, Err(error) => { println!("WAITING NOTE an edit can't be taken back, {error:?}: {edit}"); return None; } };
    if let Err(error) = store.make_undo(&forward) { println!("WAITING NOTE an edit can't be made again, {error:?}: {edit}"); return None; }
    Some(changes_of(&forward))
}

struct Entry { id: Option<usize>, changes: Vec<Change> }
struct Waiting { id: usize, texts: Vec<String>, changes: Vec<Change>, is_shortened: bool }

/// This person's side: how much of the server's list it has seen, and its own edits after that.
struct Client { seed: u64, seen: usize, waiting: Vec<Waiting>, errors: Vec<String> }

impl Client {
    fn confirmed(&self, log: &[Entry]) -> CellStore {
        let mut store = a_store(self.seed);
        for entry in &log[..self.seen] { store.make_confirmed(&entry.changes).unwrap(); }
        store
    }

    /// The confirmed workbook with the waiting edits on it. `only_moves` leaves out what they write.
    fn shown(&mut self, log: &[Entry], only_moves: bool) -> CellStore {
        let mut store = self.confirmed(log);
        for one in &self.waiting {
            let changes: Vec<_> = one.changes.iter().filter(|own| !only_moves || matches!(own, Change::Move(_))).cloned().collect();
            if let Err(error) = store.make_own(&changes) { if !only_moves { self.errors.push(format!("{error:?}")); } }
        }
        store
    }

    /// The next entry of the server's list. Returns the texts that are named because they have no place any more.
    fn receive(&mut self, log: &[Entry]) -> Vec<String> {
        let entry = &log[self.seen];
        if entry.id.is_some() && entry.id == self.waiting.first().map(|own| own.id) {
            self.waiting.remove(0);
        } else {
            let store = self.confirmed(log);
            let formulas = ObjectFormulas { tabs: &store.tabs };
            let mut earlier = entry.changes.clone();
            for one in &mut self.waiting {
                match PassedEdit::new(&one.changes, earlier.clone(), &formulas) {
                    Ok(passed) => { one.changes = passed.left; earlier = passed.earlier; one.is_shortened |= passed.is_shortened; }
                    Err(_) => { self.errors.push("no room".to_owned()); }
                }
            }
        }
        self.seen += 1;
        Vec::new()
    }

    /// The page opens again: the saved workbook, and the list as it was stored. A change has no written form on develop.
    fn reload(&mut self) {}
}

/// Every text and where it is shown. What lies under a merge is in `covered`.
struct View { places: BTreeMap<String, Vec<Place>>, at: BTreeMap<Place, String>, covered: BTreeSet<Place>, reads: BTreeMap<String, String> }
fn view(store: &mut CellStore) -> View {
    store.recompute_changed();
    let mut all = View { places: BTreeMap::new(), at: BTreeMap::new(), covered: BTreeSet::new(), reads: BTreeMap::new() };
    for sheet in 0..2_usize {
        let of = &store.sheets[sheet].cells;
        for row in 0..of.row_count() { for column in 0..of.n_cols() {
            let place = (sheet, row, column);
            let shown = store.get_cell(sheet as u32, row, column).string().map(|text| text.to_string());
            let own = match store.formula_source(sheet as u32, row, column) {
                Some(source) => {
                    let source = format!("{source:?}");
                    let Some(at) = source.find('f') else { continue };
                    let id: String = source[at..].chars().take_while(|one| one.is_ascii_alphanumeric()).collect();
                    all.reads.insert(id.clone(), shown.and_then(|text| text.split_once(':').map(|(_, read)| read.to_owned())).unwrap_or_else(|| "an error".to_owned()));
                    id
                }
                None => match shown { Some(text) if !text.is_empty() => text, _ => continue },
            };
            all.places.entry(own.clone()).or_default().push(place);
            all.at.insert(place, own);
        } }
        if let Some(json) = store.sheet_objects(sheet as u32, "merge") {
            for one in json.split("\"area\":\"").skip(1) {
                let text = &one[..one.find('"').unwrap()];
                // Whole lines are written without a letter or a number: "2:3" or "B:C".
                let cell = |own: &str, missing: usize| {
                    let column = own.bytes().filter(u8::is_ascii_alphabetic).fold(0, |all, one| all * 26 + usize::from(one - b'A') + 1);
                    let row = own.trim_start_matches(|one: char| one.is_ascii_alphabetic()).parse::<usize>().map_or(missing, |row| row - 1);
                    (row.min(4 * ROWS), if column == 0 { missing } else { column - 1 }.min(4 * COLUMNS))
                };
                let (one, other) = text.split_once(':').unwrap_or((text, text));
                let (first, last) = (cell(one, 0), cell(other, usize::MAX));
                for row in first.0..=last.0 { for column in first.1..=last.1 { if (row, column) != first { all.covered.insert((sheet, row, column)); } } }
            }
        }
    }
    all
}

/// Its edit, the texts that it types, and what kind it is.
fn my_edit(random: &mut Random, count: &mut usize) -> (String, Vec<String>, &'static str) {
    let mut text = |letter: char| { *count += 1; format!("{letter}{count}") };
    match random.below(12) {
        0..=3 => { let own = text('m'); (format!(r#"{{"action":"writeCells","target":"Data!{}","values":"{own}"}}"#, name(random.below(ROWS), random.below(COLUMNS))), vec![own], "typing") }
        4 => {
            let own = text('f');
            let reads = name(random.below(ROWS), random.below(COLUMNS));
            (format!(r#"{{"action":"writeCells","target":"Data!{}","values":{{"formula":"=\"{own}:\"&{reads}"}}}}"#, name(random.below(ROWS), random.below(COLUMNS))), vec![own], "a formula")
        }
        5..=7 => {
            let of = a_rect(random, 3, 3);
            let mut texts = Vec::new();
            let rows: Vec<_> = (of.0..=of.2).map(|_| { let cells: Vec<_> = (of.1..=of.3).map(|_| { let own = text('m'); texts.push(own.clone()); format!("\"{own}\"") }).collect(); format!("[{}]", cells.join(",")) }).collect();
            (format!(r#"{{"action":"writeCells","target":"Data!{}","values":[{}]}}"#, area(of), rows.join(",")), texts, "a paste")
        }
        8 | 9 => (format!(r#"{{"action":"setCellStyle","target":"Data!{}","style":{{"font":{{"bold":true}}}}}}"#, area(a_rect(random, 3, 3))), Vec::new(), "a format"),
        _ => {
            let of = a_rect(random, 6, 4);
            let is_down = random.below(2) == 0;
            (format!(r#"{{"action":"sortRows","target":"Data!{}:{}","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":{is_down}}}]}}"#, name(of.0, of.1), name(of.2, of.3), char::from(b'A' + of.1 as u8)), Vec::new(), "a sort")
        }
    }
}

/// Somebody else's edit to the server's workbook, and its kind.
fn their_edit(random: &mut Random, count: &mut usize) -> (String, &'static str) {
    let of = a_rect(random, 3, 3);
    let lines = if random.below(2) == 0 { format!("{}:{}", of.0 + 1, of.2 + 1) } else { format!("{}:{}", char::from(b'A' + of.1 as u8), char::from(b'A' + of.3 as u8)) };
    *count += 1;
    match random.below(10) {
        0 => (format!(r#"{{"action":"writeCells","target":"Data!{}","values":"t{count}"}}"#, name(of.0, of.1)), "writing"),
        1 | 2 => (format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"{}!{}"}}"#, area(of), ["Data", "Data", "Other"][random.below(3)], name(random.below(ROWS), random.below(COLUMNS))), "cut"),
        3 => (format!(r#"{{"action":"insertCells","target":"Data!{}","shift":"{}"}}"#, area(of), ["down", "right"][random.below(2)]), "push"),
        4 => (format!(r#"{{"action":"deleteCells","target":"Data!{}","shift":"{}"}}"#, area(of), ["up", "left"][random.below(2)]), "deletion of cells"),
        5 => (format!(r#"{{"action":"deleteCells","target":"Data!{lines}"}}"#), "deletion of lines"),
        6 => (format!(r#"{{"action":"insertCells","target":"Data!{lines}"}}"#), "insert of lines"),
        7 => (format!(r#"{{"action":"sortRows","target":"Data!A1:G8","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#, char::from(b'A' + of.1 as u8)), "sort"),
        8 => (format!(r#"[{{"type":"merge","sheetId":"s1","put":{{"id":"o{count}","area":"{}"}}}}]"#, area(of)), "merge"),
        _ => {
            let columns: Vec<_> = (0..=of.3 - of.1).map(|at| format!(r#"{{"id":"c{at}","name":"c{at}"}}"#)).collect();
            (format!(r#"[{{"type":"table","sheetId":"s1","put":{{"id":"o{count}","name":"Table{count}","area":"{}","columns":[{}]}}}}]"#, area(of), columns.join(",")), "table")
        }
    }
}

fn made_on_server(store: &mut CellStore, edit: &str) -> Option<Vec<Change>> {
    if !edit.starts_with('[') { return changes_by(store, edit); }
    // A merge of one cell, for example, can't be read.
    let changes = vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(edit).ok()?))];
    store.make_confirmed(&changes).ok()?;
    Some(changes)
}

#[derive(Default)]
struct Found { count: BTreeMap<String, usize>, wrong: BTreeMap<String, (usize, String)> }
impl Found {
    fn add(&mut self, what: String) { *self.count.entry(what).or_default() += 1; }
    fn bad(&mut self, what: String, at: &str, log: &[String], text: String) {
        self.wrong.entry(what).or_insert_with(|| (0, format!("{at}\n      {}\n      => {text}", log.join("\n      ")))).0 += 1;
    }
}

/// What has to hold when `kind` of somebody else arrives while mine wait.
#[expect(clippy::too_many_arguments, reason = "a private test")]
fn compare(found: &mut Found, at: &str, lines: &[String], kind: &str, waiting: &BTreeMap<String, bool>, told: &[String], before: [&View; 2], after: [&View; 2]) {
    let ([was, was_under], [is, is_under]) = (before, after);
    for (text, is_shortened) in waiting {
        let Some(old) = was.places.get(text).map(|all| all[0]) else { continue };
        if was.covered.contains(&old) || told.contains(text) { continue; }
        let hint = if *is_shortened { ", only \"shortened\" is known" } else { ", and nothing says so" };
        let Some(new) = is.places.get(text).map(|all| all[0]) else { found.bad(format!("their {kind}: my waiting text is lost{hint}"), at, lines, format!("{text} was in {}", name(old.1, old.2))); continue };
        if is.covered.contains(&new) { found.bad(format!("their {kind}: my waiting text lies hidden under it, and nothing says so"), at, lines, format!("{text} is in {}", name(new.1, new.2))); }
        if let Some(under) = is_under.at.get(&new) {
            if new != old && was_under.at.get(&old) != Some(under) { found.bad(format!("their {kind}: my waiting text replaces another value"), at, lines, format!("{text} went from {} to {}, over {under}", name(old.1, old.2), name(new.1, new.2))); }
        }
        if let (Some(read), Some(reads)) = (was.reads.get(text), is.reads.get(text)) {
            if read != reads && !read.is_empty() && read != "an error" && kind != "sort" && is.places.contains_key(read) { found.bad(format!("their {kind}: my waiting formula reads another cell"), at, lines, format!("{text} read {read}, now {reads}; {read} is in {:?}", is.places[read])); }
        }
    }
}

fn a_story(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let (mut log, mut lines, mut mine, mut theirs, mut next) = (Vec::<Entry>::new(), Vec::new(), 0, 0, 0);
    let mut kinds: Vec<String> = Vec::new();
    let mut me = Client { seed, seen: 0, waiting: Vec::new(), errors: Vec::new() };
    let at = format!("seed {seed}");
    let wanted = 1 + random.below(3);
    for turn in 0..3 + random.below(8) {
        let event = if turn < wanted { 0 } else { random.below(9) };
        match event {
            0 | 1 => {
                if me.waiting.len() == 3 { continue; }
                let (edit, texts, kind) = my_edit(&mut random, &mut mine);
                let mut store = me.shown(&log, false);
                let Some(changes) = changes_by(&mut store, &edit) else { continue };
                next += 1;
                lines.push(format!("I: {edit}"));
                me.waiting.push(Waiting { id: next, texts, changes, is_shortened: false });
                found.add(format!("mine: {kind}"));
            }
            2..=5 => {
                let (edit, kind) = their_edit(&mut random, &mut theirs);
                let mut server = a_store(seed);
                for entry in &log { server.make_confirmed(&entry.changes).unwrap(); }
                let Some(changes) = made_on_server(&mut server, &edit) else { continue };
                lines.push(format!("other: {edit}"));
                kinds.resize(log.len(), String::new());
                kinds.push(kind.to_owned());
                log.push(Entry { id: None, changes });
            }
            6 => {
                // The server accepts only at its head. The answer comes with the list, now or much later.
                if me.seen < log.len() || me.waiting.is_empty() { continue; }
                let first = &me.waiting[0];
                lines.push("sent: my first waiting edit".to_owned());
                log.push(Entry { id: Some(first.id), changes: first.changes.clone() });
                if random.below(3) == 0 { lines.push("the answer is lost, and the page is opened again".to_owned()); me.reload(); continue; }
            }
            7 => { lines.push("the page is opened again".to_owned()); me.reload(); continue; }
            _ => {}
        }
        // Not everything arrives at once.
        if event > 1 && random.below(3) > 0 { receive_all(&mut me, &log, &kinds, found, &at, &mut lines); }
    }
    receive_all(&mut me, &log, &kinds, found, &at, &mut lines);

    // Everything is sent: what the server has at the end is what I saw.
    let seen = view(&mut me.shown(&log, false)).at;
    while !me.waiting.is_empty() {
        let first = &me.waiting[0];
        log.push(Entry { id: Some(first.id), changes: first.changes.clone() });
        me.receive(&log);
    }
    if seen != view(&mut me.confirmed(&log)).at { found.bad("at the end the server has something else than I saw".to_owned(), &at, &lines, String::new()); }
}

fn receive_all(me: &mut Client, log: &[Entry], kinds: &[String], found: &mut Found, at: &str, lines: &mut Vec<String>) {
    while me.seen < log.len() {
        let is_mine = log[me.seen].id.is_some();
        let kind = kinds.get(me.seen).cloned().unwrap_or_default();
        let count = me.waiting.len();
        let (mut store, mut under) = (me.shown(log, false), me.shown(log, true));
        let (was, was_under) = (view(&mut store), view(&mut under));
        me.errors.clear();
        let told = me.receive(log);
        let waiting: BTreeMap<_, _> = me.waiting.iter().flat_map(|one| one.texts.iter().map(|text| (text.clone(), one.is_shortened))).collect();
        let (mut store, mut under) = (me.shown(log, false), me.shown(log, true));
        let (is, is_under) = (view(&mut store), view(&mut under));
        lines.push(format!("arrives: {}", if is_mine { "the answer to my edit" } else { &kind }));
        for error in std::mem::take(&mut me.errors) { found.bad(format!("their {kind}: a waiting edit can't be made again, {error}"), at, lines, String::new()); }
        if is_mine {
            if was.at != is.at { found.bad("an accepted edit changes what I see".to_owned(), at, lines, String::new()); }
            continue;
        }
        found.add(format!("{kind} arrives beside {count} waiting"));
        compare(found, at, lines, &kind, &waiting, &told, [&was, &was_under], [&is, &is_under]);
        // Named once is enough.
        for one in &mut me.waiting { one.is_shortened = false; }
    }
}

#[test]
fn waiting_stories() {
    let from_env = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (stories, first) = (from_env("STORIES", 2000), from_env("SEED", 1));
    let mut found = Found::default();

    // The three known cases, each beside the edit that brings it.
    for (what, own, their, kind) in [
        ("W1 they delete the cell that I typed into", vec![r#"{"action":"writeCells","target":"Data!B2","values":"m1"}"#], r#"{"action":"deleteCells","target":"Data!B2","shift":"up"}"#, "deletion of cells"),
        ("W1 they delete the row that I typed into", vec![r#"{"action":"writeCells","target":"Data!B2","values":"m1"}"#], r#"{"action":"deleteCells","target":"Data!2:2"}"#, "deletion of lines"),
        ("W2 their cut brings two typed cells together", vec![r#"{"action":"writeCells","target":"Data!A1","values":"m1"}"#, r#"{"action":"writeCells","target":"Data!B1","values":"m2"}"#], r#"{"action":"moveCells","source":"Data!A1","startCell":"Data!B1"}"#, "cut"),
        ("W3 a sort and typing wait, then their cut", vec![r#"{"action":"sortRows","target":"Data!A1:C5","keys":[{"column":"A","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#, r#"{"action":"writeCells","target":"Data!A2","values":"m1"}"#], r#"{"action":"moveCells","source":"Data!A1:A3","startCell":"Data!E4"}"#, "cut"),
    ] {
        let mut me = Client { seed: 1, seen: 0, waiting: Vec::new(), errors: Vec::new() };
        let mut log = Vec::new();
        let mut lines = Vec::new();
        for (id, edit) in own.iter().enumerate() {
            let changes = changes_by(&mut me.shown(&log, false), edit).unwrap_or_else(|| panic!("{what}: {edit}"));
            let texts = edit.split("\"values\":\"").skip(1).map(|rest| rest[..rest.find('"').unwrap()].to_owned()).collect();
            me.waiting.push(Waiting { id: id + 1, texts, changes, is_shortened: false });
            lines.push(format!("I: {edit}"));
        }
        lines.push(format!("other: {their}"));
        log.push(Entry { id: None, changes: made_on_server(&mut a_store(1), their).unwrap_or_else(|| panic!("{what}: {their}")) });
        let mut own = Found::default();
        receive_all(&mut me, &log, &[kind.to_owned()], &mut own, what, &mut lines);
        let is = view(&mut me.shown(&log, false));
        let texts: Vec<_> = is.places.iter().filter(|(text, _)| text.starts_with('m')).map(|(text, at)| format!("{text} in {}", name(at[0].1, at[0].2))).collect();
        println!("WAITING FIXED {} {what}: {} {:?}", if own.wrong.is_empty() { "ok " } else { "BAD" }, texts.join(", "), own.wrong.keys().collect::<Vec<_>>());
    }

    for seed in first..first + stories {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a_story(seed, &mut found))).is_err() { found.bad("the story stops with a panic".to_owned(), &format!("seed {seed}"), &[], String::new()); }
    }
    for (what, times) in &found.count { println!("WAITING COUNT {times} {what}"); }
    for (what, (times, example)) in &found.wrong { println!("WAITING WRONG {times} x {what}\n   {example}"); }
    println!("WAITING {stories} stories from seed {first}, {} kinds wrong", found.wrong.len());
}
