//! Review only: what my older stories couldn't see. Formula texts are compared, others change only formats, cut cells
//! and delete lines, and each place that doesn't come back has to be named.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_document::UndoOptions as UndoOpts; // the script puts UndoOptions here where it exists
use sheetwrite_document::{edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditResult, EditStatus, ObjectChanges};

use crate::store::CellStore;
use crate::Workbook;

const ROWS: usize = 8;
const COLUMNS: usize = 6;

type Rect = (usize, usize, usize, usize);
type Cells = BTreeMap<(usize, usize, usize), String>;

struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % limit
    }
}

fn name(row: usize, column: usize) -> String { format!("{}{}", char::from(b'A' + column as u8), row + 1) }
fn area(of: Rect) -> String { format!("{}:{}", name(of.0, of.1), name(of.2, of.3)) }
fn meet(a: Rect, b: Rect) -> bool { a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3 }
fn a_rect(random: &mut Random, high: usize, wide: usize) -> Rect {
    let (row, column) = (random.below(ROWS), random.below(COLUMNS));
    (row, column, (row + random.below(high)).min(ROWS - 1), (column + random.below(wide)).min(COLUMNS - 1))
}

/// A formula counts by its text: its value follows the cells that it reads.
fn contents(store: &CellStore, with_styles: bool) -> Cells {
    let mut all = Cells::new();
    for sheet in 0..2_usize { let of = &store.sheets[sheet].cells; for row in 0..of.row_count() { for column in 0..of.n_cols() {
        let cell = store.get_cell(sheet as u32, row, column);
        let mut text = match store.formula_source(sheet as u32, row, column) { Some(formula) => format!("{formula:?}"), None => format!("{} {} {:?}", cell.kind(), cell.num(), cell.string()) };
        // How many blank rows a sheet stores isn't content.
        if text == "0 0 None" && (!with_styles || cell.style() == 0) { continue; }
        if with_styles { text.push_str(&store.styles_as_json(&[cell.style()])); }
        all.insert((sheet, row, column), text);
    } } }
    all
}

fn codes(result: &EditResult) -> String {
    result.problems.iter().map(|one| format!("{:?}", one.code)).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(",")
}

fn named(result: &EditResult, into: &mut Vec<(usize, Rect)>) {
    for problem in &result.problems {
        let listed = problem.places.iter().flat_map(|own| own.as_slice().iter());
        for reference in problem.location.iter().chain(listed) {
            let sheet = usize::from(reference.sheet_name() == Some("Other"));
            into.extend(reference.areas().iter().map(|own| (sheet, (own.first().row.index() as usize, own.first().col.index() as usize, own.last().row.index() as usize, own.last().col.index() as usize))));
        }
    }
}

fn a_book(random: &mut Random) -> CellStore {
    let mut store = CellStore::new();
    for (id, title) in [("s1", "Data"), ("s2", "Other")] { let sheet = store.add_sheet(COLUMNS, ROWS); store.set_sheet_name(sheet, id, title); }
    for sheet in 0..2_u32 { for row in 0..ROWS { for column in 0..COLUMNS {
        let reads = name(random.below(ROWS), random.below(COLUMNS));
        match random.below(5) {
            0 => { let formula = [format!("={reads}"), format!("=Data!{reads}"), format!("=Other!{reads}"), format!("=SUM({reads}:{reads})")][random.below(4)].clone(); let _ = store.set_formula(sheet, row, column, &formula, 0); }
            1 => {}
            _ => store.set_number(sheet, row, column, (sheet as usize * 1000 + row * 10 + column + 1) as f64, 0),
        }
    } } }
    store.commit_sources();
    store.recompute_changed();
    store
}

fn an_edit_in_place(random: &mut Random, count: &mut usize) -> (String, Rect) {
    let of = a_rect(random, 3, 3);
    let edit = match random.below(4) {
        0 => format!(r#"{{"action":"clearCells","target":"Data!{}"}}"#, area(of)),
        1 => { let reads = name(random.below(ROWS), random.below(COLUMNS)); format!(r#"{{"action":"writeCells","target":"Data!{}","values":{{"formula":"={reads}"}}}}"#, area(of)) }
        _ => { *count += 1; format!(r#"{{"action":"writeCells","target":"Data!{}","values":{}}}"#, area(of), 5000 + *count) }
    };
    (edit, of)
}

fn a_move(random: &mut Random) -> String {
    let of = a_rect(random, 2, 2);
    let to = name(random.below(ROWS - 1), random.below(COLUMNS - 1));
    let (row, column) = (of.0 + 1, char::from(b'A' + of.1 as u8));
    match random.below(8) {
        0 => format!(r#"{{"action":"deleteCells","target":"Data!{row}:{row}"}}"#),
        1 => format!(r#"{{"action":"deleteCells","target":"Data!{column}:{column}"}}"#),
        2 => format!(r#"{{"action":"insertCells","target":"Data!{row}:{row}"}}"#),
        3 => format!(r#"{{"action":"insertCells","target":"Data!{column}:{column}"}}"#),
        4 => format!(r#"{{"action":"deleteCells","target":"Data!{}","shift":"up"}}"#, area(of)),
        5 => format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"Other!{to}"}}"#, area(of)),
        6 => format!(r#"{{"action":"sortRows","target":"Data!A1:F8","keys":[{{"column":"{column}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#),
        _ => format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"Data!{to}"}}"#, area(of)),
    }
}

fn as_app() -> EditOptions { EditOptions { permissions: from_json(r#"["app"]"#).unwrap(), ..EditOptions::default() } }
fn make(book: &mut Workbook, edit: &str, options: &EditOptions) -> EditResult { book.edit(edits_from_json(&format!("[{edit}]")).unwrap(), options) }

#[derive(Default)]
struct Found { count: BTreeMap<String, usize>, wrong: BTreeMap<String, (usize, String)> }
impl Found {
    fn add(&mut self, what: impl Into<String>) { *self.count.entry(what.into()).or_default() += 1; }
    fn bad(&mut self, what: impl Into<String>, seed: u64, log: &[String], text: String) {
        self.wrong.entry(what.into()).or_insert_with(|| (0, format!("seed {seed}\n      {}\n      => {text}", log.join("\n      ")))).0 += 1;
    }
}


use sheetwrite_base::Axis;
use sheetwrite_document::{KeptLines, SheetId};
use crate::KeptLinesOfSheets;

/// Everything of a store, without what differs by nature. Each prefix with its reason:
/// "edit ", "random numbers", "unsaved", "waiting": counters, what isn't saved, and what is calculated next.
fn whole_of(store: &CellStore) -> BTreeMap<String, String> {
    let lines = super::whole_store::whole_store(store);
    let kept = lines.into_iter().filter(|line| !["edit ", "random numbers", "unsaved"].iter().any(|start| line.starts_with(start)) && !line.contains(") unsaved ") && !line.contains(") waiting "));
    kept.enumerate().map(|(at, line)| {
        // "circular LIMITS CELLS LOOPS REVISION KEEPS": the revision only counts changes.
        let line = if line.starts_with("circular ") { let mut parts: Vec<_> = line.rsplitn(3, ' ').collect(); parts.remove(1); parts.reverse(); parts.join(" ") } else { line };
        // TABLE_REFS (1024) can stay on a formula that lost its table. It says #REF! for good, so nobody can see that.
        let line = if line.contains("InvalidRef") && !line.contains("Structured") && line.ends_with(" flags 1024") { line.replace(" flags 1024", " flags 0") } else { line };
        (format!("{} {at:05}", kind_of(&line)), line)
    }).collect()
}

/// The first word that says what the line is about.
fn kind_of(line: &str) -> String {
    let rest = if line.starts_with("SheetHandle") { line.splitn(2, ' ').nth(1).unwrap_or("") } else { line };
    if rest.starts_with(|first: char| first.is_ascii_digit()) { return "cell".into(); }
    rest.split(|sign: char| !sign.is_alphabetic()).next().unwrap_or("").to_owned()
}

fn whole_differences(is: &BTreeMap<String, String>, wanted: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for kind in is.keys().chain(wanted.keys()).map(|key| key.split(' ').next().unwrap().to_owned()).collect::<BTreeSet<_>>() {
        let lines = |of: &BTreeMap<String, String>| of.iter().filter(|(key, _)| key.split(' ').next() == Some(kind.as_str())).map(|(_, line)| line.clone()).collect::<BTreeSet<_>>();
        let (one, other) = (lines(is), lines(wanted));
        if one != other { found.insert(kind, format!("is {:?}, wanted {:?}", one.difference(&other).next(), other.difference(&one).next())); }
    }
    found
}

const TABLE_NAMED_SALES: &str = r#"[{"type":"table","sheetId":"s2","put":{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Qty"}]}}]"#;

/// Names, a table, a pivot-free second sheet: what the engine holds beside the cells.
fn an_old_call(random: &mut Random, book: &mut Workbook) -> String {
    let store = book.store_for_old_calls();
    let row = random.below(ROWS);
    match random.below(12) {
        6 | 7 => {
            // A name that takes in a row inserted at its edge.
            store.set_named_range("Total", -1, 0, 0, 0, 3, 1);
            "name Total takes in the new first row".into()
        }
        8 | 9 => { store.change_objects(TABLE_NAMED_SALES); "the table on Other is named Sales".into() }
        10 => { let sheet = store.new_sheet(3, 3).unwrap(); store.set_number(sheet, 0, 0, row as f64 + 1.0, 0); "a sheet without an id".into() }
        0 => { let order = [[0, 1], [1, 0]][random.below(2)]; store.set_sheet_order(&order); format!("order {order:?}") }
        1 => { store.set_row_visibility(0, &[row as u32, row as u32], None); format!("hide row {row}") }
        2 => { store.set_row_visibility(0, &[], None); "show all rows".into() }
        3 => { let last = random.below(ROWS); store.set_named_range("Total", -1, 0, row.min(last), 0, row.max(last), 1); format!("name Total rows {row} {last}") }
        4 => { store.change_objects(r#"[{"type":"table","sheetId":"s2","put":{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Qty"}]}}]"#); "a table on Other".into() }
        _ => { store.change_objects(r#"[{"type":"table","sheetId":"s2","remove":"t1"}]"#); "no table on Other".into() }
    }
}

const KINDS: [&str; 7] = ["note", "link", "merge", "validationRule", "conditionalFormat", "table", "protectedRange"];

/// How many cells a sheet stores is the engine's own affair: a blank one without a format is no difference.
fn shown_cells(store: &CellStore) -> Cells {
    let mut all = contents(store, true);
    all.retain(|_, text| text != "0 0 None[{}]");
    all
}

/// Cells with their formats, and the objects of both sheets.
fn all_of(store: &CellStore) -> BTreeMap<String, String> {
    let cells = shown_cells(store).into_iter().map(|(at, text)| (format!("{}!{}", ["Data", "Other"][at.0], name(at.1, at.2)), text));
    let objects = (0..2_u32).flat_map(|sheet| KINDS.map(|kind| (format!("{kind} on {sheet}"), format!("{:?}", store.sheet_objects(sheet, kind)))));
    cells.chain(objects).collect()
}

fn first_difference(is: &BTreeMap<String, String>, wanted: &BTreeMap<String, String>) -> Option<String> {
    let keys: BTreeSet<_> = is.keys().chain(wanted.keys()).collect();
    keys.into_iter().find(|key| is.get(*key) != wanted.get(*key)).map(|key| format!("{key} is {:?}, wanted {:?}", is.get(key), wanted.get(key)))
}

/// With a note, a name, a table and formulas that read them in some of them.
fn a_version(start: u64) -> Workbook {
    let mut random = Random(start);
    let mut book = Workbook::new(a_book(&mut random));
    for _ in 0..random.below(3) { an_old_call(&mut random, &mut book); }
    match random.below(4) {
        0 => { book.store_for_old_calls().set_named_range("Total", -1, 0, 0, 0, 2, 1); }
        // The name reads a table that isn't there, beside one with another name.
        1 => {
            let store = book.store_for_old_calls();
            store.change_objects(r#"[{"type":"table","sheetId":"s2","remove":"t1"}]"#);
            store.set_named_formula("Total", -1, "=SUM(Sales[Qty])");
            store.change_objects(&TABLE_NAMED_SALES.replace("Sales", "Budget"));
        }
        _ => {}
    }
    if random.below(2) == 0 {
        let formula = ["=SUM(Total)", "=SUBTOTAL(109,A1:A8)", "=SUM(Data:Other!A1)", "=SUM(Sales[Qty])"][random.below(4)];
        make(&mut book, &format!(r#"{{"action":"writeCells","target":"Data!F8","values":{{"formula":"{formula}"}}}}"#), &EditOptions::default());
    }
    if random.below(3) == 0 {
        let at = name(random.below(ROWS), random.below(COLUMNS));
        let note = format!(r#"[{{"type":"note","sheetId":"s1","put":{{"id":"n1","cell":"{at}","text":"kept"}}}}]"#);
        book.store_for_old_calls().change_objects(&note);
    }
    if random.below(3) == 0 {
        make(&mut book, r#"{"action":"setCellStyle","target":"Data!B2:D5","style":{"font":{"bold":true}}}"#, &EditOptions::default());
    }
    book
}

/// Which rows and columns of Data were there before, as the edits move them.
struct Lines { rows: Vec<Option<u32>>, columns: Vec<Option<u32>> }
impl Lines {
    fn new() -> Self { Self { rows: (0..60).map(Some).collect(), columns: (0..40).map(Some).collect() } }
    fn follow(&mut self, edit: &str) {
        let is_insert = edit.contains("insertCells");
        if !is_insert && !edit.contains("deleteCells") || edit.contains("shift") { return; }
        let target = edit.split("Data!").nth(1).unwrap().split(':').next().unwrap();
        let (list, at) = match target.parse::<usize>() {
            Ok(row) => (&mut self.rows, row - 1),
            Err(_) => (&mut self.columns, usize::from(target.as_bytes()[0] - b'A')),
        };
        if is_insert { list.insert(at, None); } else { list.remove(at); }
    }
    fn kept(&self) -> KeptLinesOfSheets {
        let runs = |list: &[Option<u32>]| {
            let mut runs: Vec<KeptLines> = Vec::new();
            for (at, own) in (0..).zip(list) {
                match (runs.last_mut(), own) {
                    (Some(last), Some(line)) if last.earlier_first.is_some_and(|first| first + last.count == *line) && last.first + last.count == at => last.count += 1,
                    (_, Some(line)) => runs.push(KeptLines { first: at, count: 1, earlier_first: Some(*line) }),
                    (_, None) => {}
                }
            }
            runs
        };
        let sheet = SheetId::new("s1").unwrap();
        [((sheet.clone(), Axis::Row), runs(&self.rows)), ((sheet, Axis::Column), runs(&self.columns))].into_iter().collect()
    }
}

fn any_edit(random: &mut Random, numbers: &mut usize) -> String {
    match random.below(5) {
        0 | 1 => a_move(random),
        2 => format!(r#"{{"action":"setCellStyle","target":"Data!{}","style":{{"font":{{"italic":true}}}}}}"#, area(a_rect(random, 3, 3))),
        _ => an_edit_in_place(random, numbers).0,
    }
}

/// `others`: some edits before the restore are somebody else's. They go back as well, and come again with the undo.
fn whole(seed: u64, others: bool, found: &mut Found) {
    let what = if others { "theirs before" } else { "alone" };
    let mut random = Random(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
    let start = seed.wrapping_mul(0xA24B_AED4_963E_E407);
    let (version, mut book) = (a_version(start), a_version(start));
    let (mut log, mut numbers, mut lines) = (Vec::new(), 0, Lines::new());
    for _ in 0..1 + random.below(5) {
        if random.below(8) == 0 { let call = an_old_call(&mut random, &mut book); log.push(format!("old call: {call}")); continue; }
        let edit = match random.below(8) {
            0 => r#"{"action":"insertCells","target":"Data!1:1"}"#.to_owned(),
            1 => format!(r#"{{"action":"writeCells","target":"Data!F{}","values":{{"formula":"{}"}}}}"#, 1 + random.below(ROWS), ["=SUM(Total)", "=SUM(Sales[Qty])", "=SUM(Data:Other!A1)"][random.below(3)]),
            _ => any_edit(&mut random, &mut numbers),
        };
        let theirs = others && random.below(2) == 0;
        let options = if theirs { as_app() } else { EditOptions::default() };
        if make(&mut book, &edit, &options).status == EditStatus::Changed {
            lines.follow(&edit);
            log.push(format!("{}: {edit}", if theirs { "other" } else { "I" }));
        }
    }
    match random.below(6) {
        0 => {
            let answer = book.store_for_old_calls().change_objects(TABLE_NAMED_SALES);
            let edit = r#"{"action":"writeCells","target":"Data!F1","values":{"formula":"=SUM(Sales[Qty])"}}"#;
            let status = make(&mut book, edit, &EditOptions::default()).status;
            found.add(format!("pair with a table: {} {status:?} {:?}", if answer.contains("\"code\"") { &answer[..answer.len().min(160)] } else { "added" }, book.store().formula_source(0, 0, 5)));
            log.push(format!("pair: the table Sales, then {edit}"));
        }
        1 => {
            let edit = r#"{"action":"insertCells","target":"Data!1:1"}"#;
            if make(&mut book, edit, &EditOptions::default()).status == EditStatus::Changed {
                lines.follow(edit);
                book.store_for_old_calls().set_named_range("Total", -1, 0, 0, 0, 3, 1);
                log.push(format!("pair: {edit}, then the name Total takes it in"));
            }
        }
        _ => {}
    }
    let hint = if random.below(3) == 0 { KeptLinesOfSheets::default() } else { lines.kept() };
    log.push(format!("restore, {}", if hint.is_empty() { "no hint" } else { "with the lines" }));

    let (before, wanted) = (all_of(book.store()), all_of(version.store()));
    let (whole_before, whole_wanted) = (whole_of(book.store()), whole_of(version.store()));
    let result = book.restore(&version, &hint, &UndoOpts::default());
    let after = all_of(book.store());
    if result.status == EditStatus::Refused {
        found.add(format!("{what}: refused {}", codes(&result)));
        if let Some(text) = first_difference(&after, &before) { found.bad(format!("{what}: refused, but something changed"), seed, &log, text); }
        if codes(&result) != "EditNotSupported" { found.bad(format!("{what}: refused {}", codes(&result)), seed, &log, format!("{:?}", result.problems)); }
        return;
    }
    found.add(format!("{what}: restored"));
    if let Some(text) = first_difference(&after, &wanted) { found.bad(format!("{what}: not the version"), seed, &log, text); return; }
    for (kind, text) in whole_differences(&whole_of(book.store()), &whole_wanted) { found.bad(format!("whole store after the restore, {kind}"), seed, &log, text); }
    if result.status == EditStatus::Unchanged {
        if before != wanted { found.bad(format!("{what}: says Unchanged"), seed, &log, String::new()); }
        return;
    }
    let undone = book.undo(&UndoOpts::default());
    if let Some(text) = first_difference(&all_of(book.store()), &before) { found.bad(format!("{what}: the undo gives another state"), seed, &log, format!("{text} {:?}", undone.problems)); return; }
    for (kind, text) in whole_differences(&whole_of(book.store()), &whole_before) { found.bad(format!("whole store after the undo, {kind}"), seed, &log, text); }
    let redone = book.redo(&UndoOpts::default());
    if let Some(text) = first_difference(&all_of(book.store()), &wanted) { found.bad(format!("{what}: the redo gives another state"), seed, &log, format!("{text} {:?}", redone.problems)); }
}

/// Mine, my restore, theirs in place, and then I undo the restore. The twin never restored.
fn theirs_after(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let start = seed.wrapping_mul(0xA24B_AED4_963E_E407);
    let (version, mut book, mut twin) = (a_version(start), a_version(start), a_version(start));
    let (mut log, mut numbers) = (Vec::new(), 0);
    // In place, so that an address means the same cell in both.
    for _ in 0..1 + random.below(3) {
        let edit = an_edit_in_place(&mut random, &mut numbers).0;
        let status = make(&mut book, &edit, &EditOptions::default()).status;
        assert_eq!(status, make(&mut twin, &edit, &EditOptions::default()).status);
        log.push(format!("I: {edit}"));
    }
    let restored = book.restore(&version, &KeptLinesOfSheets::default(), &UndoOpts::default());
    if restored.status != EditStatus::Changed { found.add(format!("theirs after: restore {:?}", restored.status)); return; }
    log.push("restore".into());
    let kind = ["values", "formats"][random.below(2)];
    for _ in 0..1 + random.below(2) {
        let target = area(a_rect(&mut random, 2, 2));
        numbers += 1;
        let edit = if kind == "values" { format!(r#"{{"action":"writeCells","target":"Data!{target}","values":{}}}"#, 9000 + numbers) }
            else { format!(r#"{{"action":"setCellStyle","target":"Data!{target}","style":{{"font":{{"bold":true}}}}}}"#) };
        if [&mut book, &mut twin].map(|one| make(one, &edit, &as_app()).status).contains(&EditStatus::Refused) { found.add("theirs after: refused, left out"); return; }
        log.push(format!("other: {edit}"));
    }
    let undone = book.undo(&UndoOpts::default());
    let mut places = Vec::new();
    named(&undone, &mut places);
    log.push(format!("undo: {:?} {} {places:?}", undone.status, codes(&undone)));
    found.add(format!("theirs after, {kind}: undo {:?}", undone.status));
    let (is, wanted) = (shown_cells(book.store()), shown_cells(twin.store()));
    for place in is.keys().chain(wanted.keys()).collect::<BTreeSet<_>>() {
        if is.get(place) == wanted.get(place) { continue; }
        let at = (place.1, place.2, place.1, place.2);
        if !places.iter().any(|&(sheet, of)| sheet == place.0 && meet(of, at)) {
            let text = format!("{}!{} is {:?}, wanted {:?}", ["Data", "Other"][place.0], name(place.1, place.2), is.get(place), wanted.get(place));
            found.bad(format!("theirs after, {kind}: a cell differs, and nobody says so"), seed, &log, text);
            break;
        }
    }
}

/// To a version, then to the one before it, and both undone and made again.
fn twice(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    let start = seed.wrapping_mul(0xA24B_AED4_963E_E407);
    let (oldest, mut older, mut book) = (a_version(start), a_version(start), a_version(start));
    let (mut log, mut numbers) = (Vec::new(), 0);
    for at in 0..2 + random.below(4) {
        let edit = any_edit(&mut random, &mut numbers);
        if at < 2 { make(&mut older, &edit, &EditOptions::default()); }
        make(&mut book, &edit, &EditOptions::default());
        log.push(format!("I: {edit}{}", if at < 2 { ", in both" } else { "" }));
    }
    let mut states = vec![all_of(book.store())];
    for (name, version) in [("older", &older), ("oldest", &oldest)] {
        let result = book.restore(version, &KeptLinesOfSheets::default(), &UndoOpts::default());
        log.push(format!("restore the {name}: {:?}", result.status));
        if result.status != EditStatus::Changed { found.add(format!("twice: {:?} at the {name}", result.status)); return; }
        let is = all_of(book.store());
        if let Some(text) = first_difference(&is, &all_of(version.store())) { found.bad(format!("twice: not the {name}"), seed, &log, text); return; }
        states.push(is);
    }
    found.add("twice: both restored");
    for (is_undo, at) in [(true, 1), (true, 0), (false, 1), (false, 2)] {
        let result = if is_undo { book.undo(&UndoOpts::default()) } else { book.redo(&UndoOpts::default()) };
        if let Some(text) = first_difference(&all_of(book.store()), &states[at]) {
            found.bad(format!("twice: {} to state {at}", if is_undo { "undo" } else { "redo" }), seed, &log, format!("{text} {:?}", result.problems));
            return;
        }
    }
}

/// Nobody may open a cell of a protected sheet that is locked for them, also not by going back.
fn locks(seed: u64, found: &mut Found) {
    use sheetwrite_document::SettingsChange;
    let mut random = Random(seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    let cell = name(random.below(ROWS), random.below(COLUMNS));
    let mut one = |is_locked: bool| {
        let mut book = Workbook::new(a_book(&mut Random(seed)));
        make(&mut book, &format!(r#"{{"action":"setCellStyle","target":"Data!{cell}","style":{{"protection":{{"locked":{is_locked}}}}}}}"#), &EditOptions::default());
        let protection = from_json(r#"{"allowsFormattingCells":true}"#).unwrap();
        let settings = vec![(SheetId::new("s1").unwrap(), SettingsChange::Protection(Some(Box::new(protection))))];
        book.make_confirmed(vec![Change::Document(DocumentChanges { settings, ..DocumentChanges::default() })]).unwrap();
        book
    };
    let (then_open, now_open) = (random.below(2) == 0, random.below(2) == 0);
    let (version, mut book) = (one(!then_open), one(!now_open));
    let result = book.restore(&version, &KeptLinesOfSheets::default(), &UndoOpts::default());
    let edit = format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":7}}"#);
    let is_open = make(&mut book, &edit, &EditOptions::default()).status != EditStatus::Refused;
    found.add(format!("locks: {:?}", result.status));
    if is_open && !now_open { found.bad("a restore opens a locked cell", seed, &[], cell); }
}

#[test]
fn stories() {
    let read = |key: &str, other: u64| std::env::var(key).ok().and_then(|text| text.parse().ok()).unwrap_or(other);
    let (count, first) = (read("STORIES", 1500), read("SEED", 1));
    let mut found = Found::default();
    for seed in first..first + count {
        whole(seed, false, &mut found);
        whole(seed, true, &mut found);
        theirs_after(seed, &mut found);
        locks(seed, &mut found);
        twice(seed, &mut found);
    }
    for (what, times) in &found.count { println!("STORY {times} {what}"); }
    for (what, (times, text)) in &found.wrong { println!("STORY WRONG {times} {what}\n   {text}"); }
}
