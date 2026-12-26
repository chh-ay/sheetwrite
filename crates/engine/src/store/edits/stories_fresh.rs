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

/// My edits stay in place, and the others' come after them. Then the twin says what has to be there.
fn beside_a_twin(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let start = seed.wrapping_mul(0xA24B_AED4_963E_E407);
    let (mut book, mut twin) = (Workbook::new(a_book(&mut Random(start))), Workbook::new(a_book(&mut Random(start))));
    let (mut log, mut numbers, mut mine) = (Vec::new(), 0, Vec::new());
    let mut written = Vec::new();
    for _ in 0..1 + random.below(3) {
        let (edit, of) = an_edit_in_place(&mut random, &mut numbers);
        let was = contents(book.store(), true);
        if make(&mut book, &edit, &EditOptions::default()).status == EditStatus::Changed {
            log.push(format!("I: {edit}")); mine.push(of);
            let is = contents(book.store(), true);
            written.extend(was.keys().chain(is.keys()).filter(|&place| place.0 == 0 && was.get(place) != is.get(place)).map(|place| (place.1, place.2, place.1, place.2)));
        }
    }
    let kind = ["their formats", "their cuts", "their lines", "their values"][random.below(4)];
    let mut deleted_mine = false;
    for turn in 0..1 + random.below(2) {
        let of = a_rect(&mut random, 2, 2);
        let (row, column) = (of.0 + 1, char::from(b'A' + of.1 as u8));
        let edit = match kind {
            "their formats" => format!(r#"{{"action":"setCellStyle","target":"Data!{}","style":{{"font":{{"{}":true}}}}}}"#, area(of), ["bold", "italic"][random.below(2)]),
            "their cuts" => { let sheet = ["Data", "Other"][random.below(2)]; format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"{sheet}!{}"}}"#, area(of), name(random.below(ROWS - 1), random.below(COLUMNS - 1))) }
            "their lines" => {
                let action = ["deleteCells", "insertCells"][random.below(2)];
                let is_row = random.below(2) == 0;
                let gone = if is_row { (of.0, 0, of.0, COLUMNS) } else { (0, of.1, ROWS, of.1) };
                deleted_mine |= turn == 0 && action == "deleteCells" && written.iter().any(|&own| meet(own, gone));
                if is_row { format!(r#"{{"action":"{action}","target":"Data!{row}:{row}"}}"#) } else { format!(r#"{{"action":"{action}","target":"Data!{column}:{column}"}}"#) }
            }
            _ => { numbers += 1; format!(r#"{{"action":"writeCells","target":"Data!{}","values":{}}}"#, area(of), 9000 + numbers) }
        };
        let (own, others) = (make(&mut book, &edit, &as_app()).status, make(&mut twin, &edit, &as_app()).status);
        if own == EditStatus::Refused || others == EditStatus::Refused { found.add(format!("{kind}: refused, story left out")); return; }
        log.push(format!("other: {edit}"));
    }
    let mut places = Vec::new();
    let mut said = 0;
    for _ in 0..mine.len() {
        let before = contents(book.store(), true);
        let undone = book.undo(&UndoOpts::default());
        named(&undone, &mut places);
        said += undone.problems.len();
        log.push(format!("undo: {:?} {} {:?}", undone.status, codes(&undone), places));
        if undone.status == EditStatus::Changed && before == contents(book.store(), true) { found.bad(format!("{kind}: an undo says Changed and changes nothing"), seed, &log, String::new()); }
        if undone.status == EditStatus::Refused { found.add(format!("{kind}: an undo is refused")); return; }
    }
    found.add(format!("{kind}: compared with the twin"));
    let (is, wanted) = (contents(book.store(), false), contents(twin.store(), false));
    for place in is.keys().chain(wanted.keys()).collect::<BTreeSet<_>>() {
        if is.get(place) == wanted.get(place) { continue; }
        let is_named = places.iter().any(|&(sheet, of)| sheet == place.0 && meet(of, (place.1, place.2, place.1, place.2)));
        let what = if wanted.get(place).is_some_and(|text| text.contains('=')) { "a formula" } else { "a value" };
        let text = format!("{}!{} is {:?}, wanted {:?}", ["Data", "Other"][place.0], name(place.1, place.2), is.get(place), wanted.get(place));
        if !is_named { found.bad(format!("{kind}: {what} doesn't come back, and nobody says so"), seed, &log, text); break; }
        if kind == "their formats" { found.bad(format!("{kind}: {what} doesn't come back because of a format, but it's named"), seed, &log, text); break; }
    }
    if deleted_mine && said == 0 { found.bad(format!("{kind}: part of my edit was deleted, and the undo doesn't say so"), seed, &log, String::new()); }
}

/// My edits also move cells, and somebody else changes only formats. Then everything is as at the start.
fn beside_formats(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
    let mut book = Workbook::new(a_book(&mut Random(seed.wrapping_mul(0xA24B_AED4_963E_E407))));
    let start = contents(book.store(), false);
    // Deleting blank cells is an edit, but there is nothing to see of it or of its undo.
    let (mut log, mut numbers, mut made, mut is_visible) = (Vec::new(), 0, 0, Vec::new());
    for _ in 0..1 + random.below(3) {
        let edit = if random.below(4) > 0 { a_move(&mut random) } else { an_edit_in_place(&mut random, &mut numbers).0 };
        let was = contents(book.store(), true);
        if make(&mut book, &edit, &EditOptions::default()).status == EditStatus::Changed { log.push(format!("I: {edit}")); made += 1; let is = contents(book.store(), true); is_visible.push(was.keys().chain(is.keys()).find(|&place| was.get(place) != is.get(place)).map(|place| format!("my edit had changed {place:?} from {:?} to {:?}", was.get(place), is.get(place)))); }
        let edit = format!(r#"{{"action":"setCellStyle","target":"Data!{}","style":{{"font":{{"bold":true}}}}}}"#, area(a_rect(&mut random, 2, 2)));
        if make(&mut book, &edit, &as_app()).status == EditStatus::Changed { log.push(format!("other: {edit}")); }
    }
    let mut places = Vec::new();
    for _ in 0..made {
        let before = contents(book.store(), true);
        let undone = book.undo(&UndoOpts::default());
        named(&undone, &mut places);
        log.push(format!("undo: {:?} {}", undone.status, codes(&undone)));
        if let Some(Some(what)) = is_visible.pop() { if undone.status == EditStatus::Changed && before == contents(book.store(), true) { found.bad("only formats: an undo says Changed and changes nothing", seed, &log, what); } }
        if undone.status != EditStatus::Changed { found.add(format!("only formats: an undo is {:?} {}", undone.status, codes(&undone))); return; }
    }
    found.add("only formats: compared with the start");
    let is = contents(book.store(), false);
    let differs = is.keys().chain(start.keys()).find(|&place| is.get(place) != start.get(place));
    if let Some(place) = differs {
        let what = if start.get(place).is_some_and(|text| text.contains('=')) { "a formula" } else { "a value" };
        let how = if places.is_empty() { "and nobody says so" } else { "with a problem beside it" };
        found.bad(format!("only formats, my edit moves cells: {what} doesn't come back, {how}"), seed, &log, format!("{}!{} is {:?}, wanted {:?}", ["Data", "Other"][place.0], name(place.1, place.2), is.get(place), start.get(place)));
    }
}

/// Somebody writes several cells into lines that I inserted. The undo is refused and names all of them.
fn beside_several_cells(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0x8CB9_2BA7_2F3D_8DD7));
    let mut book = Workbook::new(a_book(&mut Random(seed)));
    let row = random.below(ROWS);
    let mut log = vec![format!("I: insert row {}", row + 1)];
    make(&mut book, &format!(r#"{{"action":"insertCells","target":"Data!{0}:{0}"}}"#, row + 1), &EditOptions::default());
    let mut theirs = BTreeSet::new();
    for _ in 0..1 + random.below(3) {
        let column = random.below(COLUMNS);
        let edit = format!(r#"{{"action":"writeCells","target":"Data!{}","values":7}}"#, name(row, column));
        make(&mut book, &edit, &as_app());
        log.push(format!("other: {edit}"));
        theirs.insert(column);
    }
    if random.below(3) == 0 {
        let column = random.below(COLUMNS);
        let note = format!(r#"[{{"type":"note","sheetId":"s1","put":{{"id":"n1","cell":"{}","text":"theirs"}}}}]"#, name(row, column));
        book.make_confirmed(vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(&note).unwrap()))]).unwrap();
        log.push(format!("other: {note}"));
        theirs.insert(column);
    }
    let undone = book.undo(&UndoOpts::default());
    let mut places = Vec::new();
    named(&undone, &mut places);
    log.push(format!("undo: {:?} {} {places:?}", undone.status, codes(&undone)));
    found.add(format!("several cells hold a row: undo {:?}", undone.status));
    if let Some(&column) = theirs.iter().find(|&&column| !places.iter().any(|&(sheet, of)| sheet == 0 && meet(of, (row, column, row, column)))) {
        found.bad("several cells hold a row, and not all are named", seed, &log, format!("{} is missing", name(row, column)));
    }
}

/// My block repeats some of the numbers that are there already, and somebody else overwrites some cells of it.
/// What nobody overwrote is as at the start. If nothing is left to change, the undo doesn't say Changed, and there is no redo.
fn beside_repeated_values(seed: u64, found: &mut Found) {
    let mut random = Random(seed.wrapping_mul(0xE703_7ED1_A0B4_28DB));
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMNS, ROWS);
    store.set_sheet_name(sheet, "s1", "Data");
    let start = |row: usize, column: usize| (row * 10 + column + 1) as f64;
    for row in 0..ROWS { for column in 0..COLUMNS { store.set_number(sheet, row, column, start(row, column), 0); } }
    store.commit_sources();
    let mut book = Workbook::new(store);
    let of = a_rect(&mut random, 3, 3);
    let mut changed = BTreeSet::new();
    let rows: Vec<_> = (of.0..=of.2).map(|row| {
        let cells: Vec<_> = (of.1..=of.3).map(|column| if random.below(2) == 0 { start(row, column).to_string() } else { changed.insert((row, column)); (start(row, column) + 5000.0).to_string() }).collect();
        format!("[{}]", cells.join(","))
    }).collect();
    let mine = format!(r#"{{"action":"writeCells","target":"Data!{}","values":[{}]}}"#, area(of), rows.join(","));
    let mut log = vec![format!("I: {mine}")];
    if make(&mut book, &mine, &EditOptions::default()).status != EditStatus::Changed { found.add("repeated values: my edit changes nothing"); return; }
    let mut theirs = BTreeSet::new();
    for _ in 0..1 + random.below(4) {
        let at = (of.0 + random.below(of.2 - of.0 + 1), of.1 + random.below(of.3 - of.1 + 1));
        let edit = format!(r#"{{"action":"writeCells","target":"Data!{}","values":9000}}"#, name(at.0, at.1));
        make(&mut book, &edit, &as_app());
        log.push(format!("other: {edit}"));
        theirs.insert(at);
    }
    let undone = book.undo(&UndoOpts::default());
    log.push(format!("undo: {:?} {}, can redo {}", undone.status, codes(&undone), book.can_redo()));
    let is_left = changed.iter().any(|at| !theirs.contains(at));
    found.add(format!("repeated values: something is left to change {is_left}, undo {:?}", undone.status));
    for row in 0..ROWS { for column in 0..COLUMNS {
        let wanted = if theirs.contains(&(row, column)) { 9000.0 } else { start(row, column) };
        let is = book.store().get_cell(0, row, column).num();
        if is != wanted { found.bad("repeated values: a cell is wrong after the undo", seed, &log, format!("{} is {is}, wanted {wanted}", name(row, column))); return; }
    } }
    if is_left != (undone.status == EditStatus::Changed) { found.bad("repeated values: the undo's status doesn't say whether something changed", seed, &log, String::new()); }
    if !is_left && book.can_redo() { found.bad("repeated values: nothing changed, but there is a redo", seed, &log, String::new()); }
}

fn fixed_cases() {
    let new = |cells: &[(u32, usize, usize, &str)]| {
        let mut store = CellStore::new();
        for (id, title) in [("s1", "Data"), ("s2", "Other")] { let sheet = store.add_sheet(4, 6); store.set_sheet_name(sheet, id, title); }
        for &(sheet, row, column, text) in cells { if text.starts_with('=') { let _ = store.set_formula(sheet, row, column, text, 0); } else { store.set_number(sheet, row, column, text.parse().unwrap(), 0); } }
        store.commit_sources();
        store.recompute_changed();
        Workbook::new(store)
    };
    let formula = |book: &Workbook, row, column| book.store().formula_source(0, row, column).map(|own| format!("{own:?}")).unwrap_or_default();
    let tell = |point: &str, good: bool, undone: &EditResult, more: String| println!("FRESH FIXED {} {point}: {more}, {:?} [{}]", if good { "ok " } else { "BAD" }, undone.status, codes(undone));

    for (what, insert, merge) in [("1 a merge half in my row", "2:2", "A1:A2"), ("1 a merge half in my column", "B:B", "A1:B1"), ("1 a merge over my row", "2:2", "A1:A3")] {
        let mut book = new(&[]);
        make(&mut book, &format!(r#"{{"action":"insertCells","target":"Data!{insert}"}}"#), &EditOptions::default());
        let change = format!(r#"[{{"type":"merge","sheetId":"s1","put":{{"id":"m1","area":"{merge}"}}}}]"#);
        book.make_confirmed(vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(&change).unwrap()))]).unwrap();
        let undone = book.undo(&UndoOpts::default());
        let merges = format!("{:?}", book.store().sheet_objects(0, "merge"));
        tell(what, merges.contains("m1"), &undone, merges);
    }

    let mut book = new(&[(0, 0, 0, "=B1"), (0, 0, 1, "7")]);
    make(&mut book, r#"{"action":"deleteCells","target":"Data!B:B"}"#, &EditOptions::default());
    make(&mut book, r#"{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true}}}"#, &as_app());
    let undone = book.undo(&UndoOpts::default());
    tell("2 a format on a formula that I broke", formula(&book, 0, 0).contains("B1") && book.store().styles_as_json(&[book.store().get_cell(0, 0, 0).style()]).contains("bold"), &undone, format!("A1 is {}", formula(&book, 0, 0)));

    for (what, target, wanted) in [("3 a cut on the sheet", "Data!C1", "C1"), ("3 a cut to another sheet", "Other!C1", "Other!C1")] {
        let mut book = new(&[(0, 0, 0, "=B1"), (0, 0, 1, "7")]);
        make(&mut book, r#"{"action":"writeCells","target":"Data!A1","values":9}"#, &EditOptions::default());
        make(&mut book, &format!(r#"{{"action":"moveCells","source":"Data!B1","startCell":"{target}"}}"#), &as_app());
        let undone = book.undo(&UndoOpts::default());
        tell(what, formula(&book, 0, 0).contains(wanted) && book.store().get_cell(0, 0, 0).num() == 7.0, &undone, format!("A1 is {} = {}", formula(&book, 0, 0), book.store().get_cell(0, 0, 0).num()));
    }

    let mut book = new(&[(0, 0, 0, "1"), (0, 1, 0, "2")]);
    make(&mut book, r#"{"action":"writeCells","target":"Data!A1:A2","values":[[3],[4]]}"#, &EditOptions::default());
    make(&mut book, r#"{"action":"deleteCells","target":"Data!2:2"}"#, &as_app());
    let undone = book.undo(&UndoOpts::default());
    tell("4 a row of my edit is deleted", book.store().get_cell(0, 0, 0).num() == 1.0 && !undone.problems.is_empty(), &undone, format!("A1 is {}", book.store().get_cell(0, 0, 0).num()));

    let mut book = new(&[]);
    make(&mut book, r#"{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true}}}"#, &as_app());
    make(&mut book, r#"{"action":"setCellStyle","target":"Data!A1:A2","style":{"font":{"bold":true}}}"#, &EditOptions::default());
    make(&mut book, r#"{"action":"setCellStyle","target":"Data!A2","style":{"font":{"italic":true}}}"#, &as_app());
    let before = contents(book.store(), true);
    let undone = book.undo(&UndoOpts::default());
    // Nothing changed, so there is nothing to make again either.
    let is_unchanged = before == contents(book.store(), true);
    tell("6 no format is left to change", is_unchanged && undone.status == EditStatus::Unchanged && !book.can_redo() && !undone.problems.is_empty(), &undone, format!("unchanged {is_unchanged}, can redo {}", book.can_redo()));
}

#[test]
fn fresh_stories() {
    let from_env = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (stories, first) = (from_env("STORIES", 4000), from_env("SEED", 1));
    fixed_cases();
    let mut found = Found::default();
    for seed in first..first + stories {
        beside_a_twin(seed, &mut found);
        beside_formats(seed, &mut found);
        beside_several_cells(seed, &mut found);
        beside_repeated_values(seed, &mut found);
    }
    for (what, times) in &found.count { println!("FRESH COUNT {times} {what}"); }
    for (what, (times, example)) in &found.wrong { println!("FRESH WRONG {times} x {what}\n   {example}"); }
    println!("FRESH {stories} seeds from {first}, four stories each, {} kinds wrong", found.wrong.len());
}
