//! Review only: what an edit itself has to leave behind, measured without the engine's own rules.
//! - Every number stands in the workbook once, so a cell is found again wherever it goes.
//! - Every formula reads one cell and holds a number of its own: `=B3+5000000`. After a move it has to read the same
//!   cell, wherever that is now, or say #REF!. A copy of it reads as far away as the original did.
//! - Notes and formats stay with their cell.
//! - Every locked cell that an edit leaves out is named in a problem, and no other.
//! - After my undo beside somebody's cuts, pushes and lines, a formula reads the same number as at the start, wherever
//!   that is now, or #REF! if they deleted it. What is missing is told.
//! - When several places of one step are blocked, each is named.

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_document::UndoOptions as UndoOpts; // the script puts UndoOptions here where it exists
use sheetwrite_document::{edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditResult, EditStatus, ObjectChanges, OnRefusedCell, Style};

use crate::store::CellStore;
use crate::Workbook;

const ROWS: usize = 10;
const COLUMNS: usize = 7;
const OWN: usize = 1_000_000;

type Place = (usize, usize, usize);
type Rect = (usize, usize, usize, usize);

struct Random(u64);
impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % limit
    }
}

fn name(row: usize, column: usize) -> String { format!("{}{}", char::from(b'A' + column as u8), row + 1) }
fn area(of: Rect) -> String { if (of.0, of.1) == (of.2, of.3) { name(of.0, of.1) } else { format!("{}:{}", name(of.0, of.1), name(of.2, of.3)) } }
fn inside(of: Rect, row: usize, column: usize) -> bool { of.0 <= row && row <= of.2 && of.1 <= column && column <= of.3 }
fn a_rect(random: &mut Random, high: usize, wide: usize) -> Rect {
    let (row, column) = (random.below(ROWS), random.below(COLUMNS));
    (row, column, (row + random.below(high)).min(ROWS - 1), (column + random.below(wide)).min(COLUMNS - 1))
}

/// Where a formula points: `None` for #REF!. The signs `$` are kept.
#[derive(Clone, Debug, PartialEq)]
struct Reads { place: Option<Place>, fixed: (bool, bool) }

/// `=Other!$B$3+5000000` in a cell of `sheet` is the formula 5, which reads (1, 2, 1).
fn read_formula(text: &str, sheet: usize) -> Option<(usize, Reads)> {
    let text = text.trim_matches('"').trim_start_matches('=');
    let (reference, own) = text.rsplit_once('+')?;
    let own: usize = own.parse().ok()?;
    if reference.contains("#REF!") { return Some((own / OWN, Reads { place: None, fixed: (false, false) })); }
    let (sheet, cell) = match reference.split_once('!') { Some((title, cell)) => (usize::from(title == "Other"), cell), None => (sheet, reference) };
    let (is_column_fixed, cell) = cell.strip_prefix('$').map_or((false, cell), |rest| (true, rest));
    let column = (cell.as_bytes()[0] - b'A') as usize;
    let (is_row_fixed, row) = cell[1..].strip_prefix('$').map_or((false, &cell[1..]), |rest| (true, rest));
    Some((own / OWN, Reads { place: Some((sheet, row.parse::<usize>().ok()? - 1, column)), fixed: (is_row_fixed, is_column_fixed) }))
}

#[derive(Clone, Debug, Default)]
struct Seen {
    numbers: BTreeMap<usize, Vec<Place>>,
    formulas: BTreeMap<usize, Vec<(Place, Reads)>>,
    unread: Vec<(Place, String)>,
    values: BTreeMap<Place, f64>,
    styles: BTreeMap<Place, String>,
    notes: BTreeMap<usize, Place>,
}

fn seen(book: &mut Workbook) -> Seen {
    book.store_for_old_calls().recompute_changed();
    let store = book.store();
    let mut all = Seen::default();
    for sheet in 0..2_usize {
        let of = &store.sheets[sheet].cells;
        for row in 0..of.row_count() { for column in 0..of.n_cols() {
            let cell = store.get_cell(sheet as u32, row, column);
            let place = (sheet, row, column);
            if let Some(formula) = store.formula_source(sheet as u32, row, column) {
                let text = formula.to_string();
                match read_formula(&text, sheet) { Some((own, reads)) => all.formulas.entry(own).or_default().push((place, reads)), None => all.unread.push((place, text)) }
            } else if cell.kind() == 1 { all.numbers.entry(cell.num() as usize).or_default().push(place); }
            all.values.insert(place, cell.num());
            all.styles.insert(place, store.styles_as_json(&[cell.style()]));
        } }
        for one in store.sheet_objects(sheet as u32, "note").unwrap_or_default().split("{\"id\":\"o").skip(1) {
            let id = one[..one.find('"').unwrap()].parse().unwrap();
            let at = one.find("\"cell\":\"").unwrap() + 8;
            let cell = &one[at..at + one[at..].find('"').unwrap()];
            all.notes.insert(id, (sheet, cell[1..].parse::<usize>().unwrap() - 1, (cell.as_bytes()[0] - b'A') as usize));
        }
    }
    all
}

fn whole(store: &CellStore) -> Vec<String> {
    let mut lines = Vec::new();
    for sheet in 0..2_u32 {
        let of = &store.sheets[sheet as usize].cells;
        for row in 0..of.row_count() { for column in 0..of.n_cols() {
            let cell = store.get_cell(sheet, row, column);
            let text = format!("{:?} {} {} {:?} {}", store.formula_source(sheet, row, column), cell.kind(), cell.num(), cell.string(), store.styles_as_json(&[cell.style()]));
            if text != format!("None 0 0 None {}", store.styles_as_json(&[0])) { lines.push(format!("{sheet}{} {text}", name(row, column))); }
        } }
        for kind in ["note", "protectedRange"] { lines.push(format!("{sheet} {kind} {:?}", store.sheet_objects(sheet, kind))); }
    }
    lines
}

fn a_book(random: &mut Random) -> Workbook { a_book_with(random, false) }

/// The colors that the cells of a colored book have, each only once at the start.
fn colors(seen: &Seen) -> BTreeMap<String, Place> {
    let color = |text: &str| { let at = text.find("\"color\":\"#")? + 10; text.get(at..at + 6).map(str::to_owned) };
    seen.styles.iter().filter_map(|(&place, text)| Some((color(text)?, place))).collect()
}

fn a_book_with(random: &mut Random, is_colored: bool) -> Workbook {
    let mut store = CellStore::new();
    for (id, title) in [("s1", "Data"), ("s2", "Other")] { let sheet = store.add_sheet(COLUMNS, ROWS); store.set_sheet_name(sheet, id, title); }
    let mut own = 0;
    for sheet in 0..2_usize { for row in 0..ROWS { for column in 0..COLUMNS {
        let style = if random.below(3) == 0 { let style: Style = from_json(["{\"font\":{\"bold\":true}}", "{\"numberFormat\":{\"code\":\"0.00\"}}"][random.below(2)]).unwrap(); store.styles.add(style).number() } else { 0 };
        let style = if is_colored { let style: Style = from_json(&format!(r##"{{"font":{{"color":"#{:06x}"}}}}"##, 1 + sheet * 1000 + row * COLUMNS + column)).unwrap(); store.styles.add(style).number() } else { style };
        match random.below(5) {
            0 => {
                own += 1;
                let (to, r, c) = (random.below(2), random.below(ROWS), random.below(COLUMNS));
                let (dollar_c, dollar_r) = ([ "", "", "$"][random.below(3)], ["", "", "$"][random.below(3)]);
                let title = if to != sheet { ["Data!", "Other!"][to] } else { "" };
                let text = format!("={title}{dollar_c}{}{dollar_r}{}+{}", char::from(b'A' + c as u8), r + 1, own * OWN);
                let _ = store.set_formula(sheet as u32, row, column, &text, style);
            }
            1 => store.clear_cell(sheet as u32, row, column, style),
            _ => store.set_number(sheet as u32, row, column, (1 + sheet * 1000 + row * 10 + column) as f64, style),
        }
    } } }
    store.commit_sources();
    store.recompute_changed();
    Workbook::new(store)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind { Move, Sort(Rect), Copy, Fill }

fn an_edit(random: &mut Random) -> (Kind, String) {
    let of = a_rect(random, 3, 3);
    let to = name(random.below(ROWS), random.below(COLUMNS));
    let (row, column) = (random.below(ROWS) + 1, char::from(b'A' + random.below(COLUMNS) as u8));
    let sheet = ["Data", "Data", "Other"][random.below(3)];
    match random.below(14) {
        0 => (Kind::Move, format!(r#"{{"action":"insertCells","target":"Data!{row}:{row}"}}"#)),
        1 => (Kind::Move, format!(r#"{{"action":"insertCells","target":"Data!{column}:{column}"}}"#)),
        2 => (Kind::Move, format!(r#"{{"action":"deleteCells","target":"Data!{row}:{row}"}}"#)),
        3 => (Kind::Move, format!(r#"{{"action":"deleteCells","target":"Data!{column}:{column}"}}"#)),
        4 => (Kind::Move, format!(r#"{{"action":"insertCells","target":"Data!{}","shift":"{}"}}"#, area(of), ["down", "right"][random.below(2)])),
        5 => (Kind::Move, format!(r#"{{"action":"deleteCells","target":"Data!{}","shift":"{}"}}"#, area(of), ["up", "left"][random.below(2)])),
        6 | 7 => (Kind::Move, format!(r#"{{"action":"moveCells","source":"Data!{}","startCell":"{sheet}!{to}"}}"#, area(of))),
        8 => (Kind::Move, format!(r#"{{"action":"moveCells","source":"Data!{row}:{row}","startCell":"Data!{to}","destinationMode":"insert"}}"#)),
        9 => (Kind::Move, format!(r#"{{"action":"insertCells","target":"Data!{row}:{row},{0}:{0}"}}"#, random.below(ROWS) + 1)),
        10 => { let of = a_rect(random, 6, 5); (Kind::Sort(of), format!(r#"{{"action":"sortRows","target":"Data!{}","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#, area(of), char::from(b'A' + of.1 as u8))) }
        11 | 12 => { let target = a_rect(random, 4, 4); (Kind::Copy, format!(r#"{{"action":"copyCells","source":"Data!{}","target":"{sheet}!{}"}}"#, area(of), if random.below(2) == 0 { to } else { area(target) })) }
        _ => {
            let of = (of.0.min(ROWS - 4), of.1, of.2.min(ROWS - 4), of.3);
            let end = of.2 + 1 + random.below(3);
            (Kind::Fill, format!(r#"{{"action":"fillCells","source":"Data!{}","target":"Data!{}","fill":"auto"}}"#, area(of), area((of.2 + 1, of.1, end, of.3))))
        }
    }
}

fn codes(result: &EditResult) -> String {
    result.problems.iter().map(|one| format!("{:?}", one.code)).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(",")
}

/// What is wrong after the edit, by the rules at the top.
fn faults(kind: Kind, before: &Seen, after: &Seen) -> Vec<(String, String)> {
    let mut faults: Vec<(String, String)> = Vec::new();
    let mut add = |what: &str, text: String| if !faults.iter().any(|(own, _)| own == what) { faults.push((what.to_owned(), text)); };
    let is_copy = matches!(kind, Kind::Copy | Kind::Fill);
    if let Some((place, text)) = after.unread.first() { add("a formula has another shape", format!("{place:?} {text}")); }
    // The number that each formula read before, if it read one.
    let number_at: BTreeMap<Place, usize> = before.numbers.iter().flat_map(|(number, places)| places.iter().map(|&place| (place, *number))).collect();
    let formula_at: BTreeMap<Place, usize> = before.formulas.iter().flat_map(|(own, places)| places.iter().map(|&(place, _)| (place, *own))).collect();
    for (own, now) in &after.formulas {
        let (origin, reads) = &before.formulas[own][0];
        for (place, is) in now {
            if is_copy {
                if place == origin { if is != reads { add("a formula that wasn't copied over changed", format!("formula {own} in {place:?}: {reads:?} -> {is:?}")); } continue; }
                let Some(at) = reads.place else { continue };
                // On another sheet, a reference without a sheet name means that sheet.
                let sheet = if at.0 == origin.0 { place.0 } else { at.0 };
                let row = if reads.fixed.0 { at.1 as isize } else { at.1 as isize + place.1 as isize - origin.1 as isize };
                let column = if reads.fixed.1 { at.2 as isize } else { at.2 as isize + place.2 as isize - origin.2 as isize };
                let wanted = (row >= 0 && column >= 0).then_some((sheet, row as usize, column as usize));
                if is.place != wanted { add("a copied formula reads another cell", format!("formula {own} from {origin:?} to {place:?}: {reads:?} -> {is:?}, wanted {wanted:?}")); }
                continue;
            }
            if let Kind::Sort(sorted) = kind {
                let was_inside = origin.0 == 0 && inside(sorted, origin.1, origin.2);
                if !was_inside && is != reads { add("a sort changes a formula outside", format!("formula {own} in {place:?}: {reads:?} -> {is:?}")); }
                // A formula goes along with its row, and reads its own row there.
                let is_same_row = reads.place.is_some_and(|at| at.0 == 0 && at.1 == origin.1) && !reads.fixed.0;
                if was_inside && is_same_row && is.place != reads.place.map(|at| (at.0, place.1, at.2)) { add("a sorted formula doesn't read its own row", format!("formula {own} {origin:?} -> {place:?}: {reads:?} -> {is:?}")); }
                continue;
            }
            let Some(at) = reads.place else { continue };
            let wanted = match (number_at.get(&at), formula_at.get(&at)) {
                (Some(number), _) => after.numbers.get(number).map(|places| places[0]),
                (_, Some(other)) => after.formulas.get(other).map(|places| places[0].0),
                // A blank cell can't be found again.
                _ => continue,
            };
            if is.place != wanted { add("a formula reads another cell after a move", format!("formula {own} {origin:?} -> {place:?}: {reads:?} -> {is:?}, wanted {wanted:?}")); }
            if is.place.is_some() && is.fixed != reads.fixed { add("a formula loses a $", format!("formula {own}: {reads:?} -> {is:?}")); }
            if let Some(number) = number_at.get(&at).filter(|_| wanted.is_some()) {
                if after.values.get(place) != Some(&((own * OWN + number) as f64)) { add("a formula shows another result after a move", format!("formula {own} in {place:?}: {:?}, wanted {}", after.values.get(place), own * OWN + number)); }
            }
        }
    }
    // No number is there twice after a move, and its format goes along.
    if !is_copy {
        for (number, places) in &after.numbers {
            let from = before.numbers[number][0];
            if places.len() > 1 { add("a number is there twice", format!("{number}: {places:?}")); }
            if before.styles[&from] != after.styles[&places[0]] { add("a format doesn't go along with its cell", format!("{number} {from:?} -> {:?}: {} -> {}", places[0], before.styles[&from], after.styles[&places[0]])); }
        }
        for (id, at) in &before.notes {
            let Some(number) = number_at.get(at) else { continue };
            let wanted = after.numbers.get(number).map(|places| places[0]);
            let is = after.notes.get(id).copied();
            let is_sorted = matches!(kind, Kind::Sort(_));
            if is != wanted { add(if is_sorted { "a note doesn't go along in a sort" } else { "a note isn't on its cell after a move" }, format!("note {id} on {number}, {at:?}: {is:?}, wanted {wanted:?}")); }
        }
    }
    faults
}

#[test]
fn measure_edits() {
    let from_env = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (stories, first) = (from_env("STORIES", 4000), from_env("SEED", 1));
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for seed in first..first + stories {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut book = a_book(&mut random);
        for id in 0..3 {
            let note = format!(r#"[{{"type":"note","sheetId":"s1","put":{{"id":"o{id}","cell":"{}","text":"n"}}}}]"#, name(random.below(ROWS), random.below(COLUMNS)));
            let _ = book.make_confirmed(vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(&note).unwrap()))]);
        }
        let (kind, edit) = an_edit(&mut random);
        let word = match kind { Kind::Move => "move", Kind::Sort(_) => "sort", Kind::Copy => "copy", Kind::Fill => "fill" };
        let mut bad = |what: String, text: String| {
            let entry = wrong.entry(format!("{word}: {what}")).or_insert_with(|| (0, format!("seed {seed}: {edit}\n      {text}")));
            entry.0 += 1;
        };
        let (before, start) = (seen(&mut book), whole(book.store()));
        let result = book.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &EditOptions::default());
        *count.entry(format!("{word} {:?} {}", result.status, codes(&result))).or_default() += 1;
        let (after, end) = (seen(&mut book), whole(book.store()));
        if result.status != EditStatus::Changed { if start != end { bad("a refused edit changes something".to_owned(), String::new()); } continue; }
        for (what, text) in faults(kind, &before, &after) { bad(what, text); }

        let undone = book.undo(&UndoOpts::default());
        if undone.status != EditStatus::Changed { bad(format!("my own undo is {:?} {}", undone.status, codes(&undone)), String::new()); continue; }
        let back = whole(book.store());
        if let Some(at) = start.iter().zip(&back).position(|(one, other)| one != other) { bad("the undo doesn't lead back".to_owned(), format!("{} -> {}", start[at], back[at])); }
        else if start.len() != back.len() { bad("the undo leaves something behind".to_owned(), String::new()); }
        let _ = book.redo(&UndoOpts::default());
        let again = whole(book.store());
        if let Some(at) = end.iter().zip(&again).position(|(one, other)| one != other) { bad("the redo ends elsewhere".to_owned(), format!("{} -> {}", end[at], again[at])); }
    }
    for (what, times) in &count { println!("MEASURE COUNT {times} {what}"); }
    for (what, (times, example)) in &wrong { println!("MEASURE WRONG {times} x {what}\n   {example}"); }
    println!("MEASURE {stories} stories from seed {first}, {} kinds wrong", wrong.len());
}

/// A range is locked, and I write, clear, format, copy or fill over it, leaving out what is locked.
#[test]
fn measure_named_locks() {
    let stories = std::env::var("STORIES").ok().and_then(|text| text.parse().ok()).unwrap_or(4000_u64);
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for seed in 1..=stories {
        let mut random = Random(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
        let mut book = a_book(&mut random);
        let (closed, more) = (a_rect(&mut random, 4, 3), a_rect(&mut random, 2, 2));
        let one = |id: &str, areas: String| format!(r#"{{"type":"protectedRange","sheetId":"s1","put":{{"id":"{id}","areas":[{areas}],"label":"L"}}}}"#);
        // One message for both areas when they are one range.
        let do_meet = closed.0 <= more.2 && more.0 <= closed.2 && closed.1 <= more.3 && more.1 <= closed.3;
        let range = if seed % 2 == 0 && !do_meet { format!("[{}]", one("r1", format!("\"{}\",\"{}\"", area(closed), area(more)))) } else { format!("[{},{}]", one("r1", format!("\"{}\"", area(closed))), one("r2", format!("\"{}\"", area(more)))) };
        if book.make_confirmed(vec![Change::Document(DocumentChanges::from(from_json::<ObjectChanges>(&range).unwrap()))]).is_err() { continue; }
        let of = a_rect(&mut random, 5, 5);
        let of = (of.0.min(ROWS - 2), of.1, of.2.max(of.0.min(ROWS - 2) + 1), of.3);
        let (word, edit) = match random.below(5) {
            0 => ("write", format!(r#"{{"action":"writeCells","target":"Data!{}","values":777}}"#, area(of))),
            1 => ("clear", format!(r#"{{"action":"clearCells","target":"Data!{}"}}"#, area(of))),
            2 => ("format", format!(r#"{{"action":"setCellStyle","target":"Data!{}","style":{{"font":{{"italic":true}}}}}}"#, area(of))),
            3 => ("copy", format!(r#"{{"action":"copyCells","source":"Other!A1","target":"Data!{}"}}"#, area(of))),
            _ => ("fill", format!(r#"{{"action":"fillCells","source":"Data!{}","target":"Data!{}","fill":"auto"}}"#, area((of.0, of.1, of.0, of.3)), area((of.0 + 1, of.1, of.2.max(of.0 + 1).min(ROWS - 1), of.3)))),
        };
        let locked: BTreeSet<(usize, usize)> = (of.0..=of.2).flat_map(|row| (of.1..=of.3).map(move |column| (row, column)))
            .filter(|&(row, column)| (inside(closed, row, column) || inside(more, row, column)) && !(word == "fill" && row == of.0)).collect();
        for policy in [OnRefusedCell::Skip, OnRefusedCell::RejectBatch] {
            let is_skipping = matches!(policy, OnRefusedCell::Skip);
            let options = EditOptions { on_refused_cell: policy, ..EditOptions::default() };
            let before = whole(book.store());
            let result = book.edit(edits_from_json(&format!("[{edit}]")).unwrap(), &options);
            *count.entry(format!("{word}, skip {is_skipping}: {:?} {}", result.status, codes(&result))).or_default() += 1;
            let mut told = BTreeSet::new();
            for problem in result.problems.iter().filter(|one| codes(&result).contains("Lock") || !one.message.is_empty()) {
                for reference in problem.location.iter().chain(problem.places.iter().flat_map(|own| own.as_slice())) {
                    if reference.sheet_name() != Some("Data") { continue; }
                    for own in reference.areas() { for row in own.first().row.index()..=own.last().row.index() { for column in own.first().col.index()..=own.last().col.index() { told.insert((row as usize, column as usize)); } } }
                }
            }
            let mut bad = |what: &str, text: String| {
                let entry = wrong.entry(format!("{word}, skip {is_skipping}: {what}")).or_insert_with(|| (0, format!("seed {seed}: {edit}, locked {} and {}\n      {text}\n      {:?}", area(closed), area(more), result.problems.iter().map(|one| &one.message).collect::<Vec<_>>())));
                entry.0 += 1;
            };
            if let Some(&(row, column)) = locked.difference(&told).next() { bad("a locked cell isn't named", name(row, column)); }
            if result.status == EditStatus::Refused && whole(book.store()) != before { bad("a refused edit changes something", String::new()); }
            if !is_skipping && !locked.is_empty() && result.status == EditStatus::Changed { bad("made over a locked cell", String::new()); }
            let now = whole(book.store());
            let of_locked = |lines: &[String]| lines.iter().filter(|line| locked.iter().any(|&(row, column)| line.starts_with(&format!("0{} ", name(row, column))))).map(|line| if line.contains("Some(\"=") { line.split(") ").next().unwrap().to_owned() } else { line.clone() }).collect::<Vec<_>>();
            if of_locked(&before) != of_locked(&now) { bad("a locked cell changed", String::new()); }
            if result.status == EditStatus::Changed { let _ = book.undo(&UndoOpts::default()); if whole(book.store()) != before { bad("the undo doesn't lead back", String::new()); } }
        }
    }
    for (what, times) in &count { println!("MEASURE COUNT {times} {what}"); }
    for (what, (times, example)) in &wrong { println!("MEASURE WRONG {times} x {what}\n   {example}"); }
    println!("MEASURE {stories} lock stories, {} kinds wrong", wrong.len());
}

fn as_app() -> EditOptions { EditOptions { permissions: from_json(r#"["app"]"#).unwrap(), ..EditOptions::default() } }
fn made(book: &mut Workbook, edits: &str, options: &EditOptions) -> EditResult { book.edit(edits_from_json(&format!("[{edits}]")).unwrap(), options) }
fn seeds() -> std::ops::Range<u64> {
    let of = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    of("SEED", 1)..of("SEED", 1) + of("STORIES", 4000)
}
fn cells_named(result: &EditResult) -> Vec<(usize, Rect)> {
    result.problems.iter().flat_map(|one| one.location.iter().chain(one.places.iter().flat_map(|own| own.as_slice()))).flat_map(|reference| {
        let sheet = usize::from(reference.sheet_name() == Some("Other"));
        reference.areas().iter().map(move |own| (sheet, (own.first().row.index() as usize, own.first().col.index() as usize, own.last().row.index() as usize, own.last().col.index() as usize))).collect::<Vec<_>>()
    }).collect()
}

#[test]
fn undo_keeps_what_formulas_read() {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let stories = seeds();
    for seed in stories.clone() {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut book = a_book_with(&mut random, true);
        let start = seen(&mut book);
        let mut colors_gone = BTreeSet::new();
        // Lines that they delete can take a cell of a line that my step holds.
        let mut has_lines_gone = false;
        let number_at: BTreeMap<Place, usize> = start.numbers.iter().flat_map(|(number, places)| places.iter().map(|&place| (place, *number))).collect();
        let read_at_start: BTreeMap<usize, usize> = start.formulas.iter().filter_map(|(own, at)| Some((*own, *number_at.get(&at[0].1.place?)?))).collect();
        let (mut log, mut mine) = (Vec::new(), 0);
        // What disappears by an edit of theirs isn't mine to bring back.
        let (mut numbers_gone, mut formulas_gone) = (BTreeSet::new(), BTreeSet::new());
        for turn in 0..2 + random.below(3) {
            let edit = loop { let (kind, edit) = an_edit(&mut random); if kind == Kind::Move { break edit; } };
            if turn == 0 || random.below(3) == 0 {
                let at = area(a_rect(&mut random, 3, 3));
                let edit = match random.below(8) {
                    0 => format!(r#"{{"action":"writeCells","target":"Data!{at}","values":777}}"#),
                    1 => format!(r#"{{"action":"writeCells","target":"Data!{at}","values":{{"formula":"={}+{}"}}}}"#, name(random.below(ROWS), random.below(COLUMNS)), (100 + turn) * OWN),
                    _ => edit,
                };
                if made(&mut book, &edit, &EditOptions::default()).status == EditStatus::Changed { log.push(format!("I: {edit}")); mine += 1; }
            } else {
                let before = seen(&mut book);
                if made(&mut book, &edit, &as_app()).status != EditStatus::Changed { continue; }
                let after = seen(&mut book);
                numbers_gone.extend(before.numbers.keys().filter(|own| !after.numbers.contains_key(own)).copied());
                formulas_gone.extend(before.formulas.keys().filter(|own| !after.formulas.contains_key(own)).copied());
                let left = colors(&after);
                colors_gone.extend(colors(&before).into_keys().filter(|own| !left.contains_key(own)));
                has_lines_gone |= edit.contains("deleteCells") && !edit.contains("shift");
                log.push(format!("other: {edit}"));
            }
        }
        let (mut told, mut is_refused) = (false, false);
        // Where the last undo said that something stays out. An earlier one names places that later ones move.
        let mut named: Vec<(usize, Rect)> = Vec::new();
        for _ in 0..mine {
            let before = whole(book.store());
            let undone = book.undo(&UndoOpts::default());
            told |= !undone.problems.is_empty();
            named = cells_named(&undone);
            log.push(format!("undo: {:?} {}", undone.status, codes(&undone)));
            if undone.status == EditStatus::Refused { is_refused = true; if before != whole(book.store()) { wrong.entry("a refused undo changes something".to_owned()).or_insert_with(|| (0, format!("seed {seed} {log:?}"))).0 += 1; } break; }
        }
        *count.entry(if is_refused { "refused" } else if told { "made, with a message" } else { "made" }.to_owned()).or_default() += 1;
        if is_refused { continue; }
        let end = seen(&mut book);
        let mut bad = |what: &str, text: String| wrong.entry(what.to_owned()).or_insert_with(|| (0, format!("seed {seed}\n      {}\n      => {text}", log.join("\n      ")))).0 += 1;
        for (own, at) in &end.formulas {
            let Some(number) = read_at_start.get(own) else { continue };
            let (place, reads) = &at[0];
            match (end.numbers.get(number), reads.place) {
                (Some(now), Some(reading)) if now[0] != reading => { bad("a formula reads another cell", format!("formula {own} in {place:?} reads {reading:?}, but {number} is in {now:?}")); break; }
                // Named at its own cell is right: somebody has moved it since.
                (Some(_), None) if named.iter().any(|(sheet, of)| *sheet == place.0 && of.0 <= place.1 && place.1 <= of.2 && of.1 <= place.2 && place.2 <= of.3) => {}
                (Some(_), None) if mine > 1 && told => {}
                (Some(now), None) => { bad(if told { "a formula is #REF!, but its cell is there, with a message" } else { "a formula is #REF!, but its cell is there" }, format!("formula {own} in {place:?}, {number} is in {now:?}")); break; }
                (None, Some(reading)) if !told && numbers_gone.contains(number) => { bad("a formula whose cell they deleted reads another one", format!("formula {own} in {place:?} reads {reading:?} instead of {number}")); break; }
                _ => {}
            }
        }
        // A content that stays out is named, but the format of its cell comes back all the same.
        let left = colors(&end);
        if let Some((own, place)) = colors(&start).into_iter().find(|(own, _)| !has_lines_gone && !left.contains_key(own) && !colors_gone.contains(own)) { bad(if told { "a format doesn't come back, the message is about something else or its content" } else { "a format doesn't come back, and nobody says so" }, format!("color {own}, at the start in {place:?}")); }
        if let Some(own) = start.formulas.keys().find(|own| !end.formulas.contains_key(own) && !formulas_gone.contains(own)) { if !told { bad("a formula is missing, and nobody says so", format!("formula {own}")); } }
        if let Some(own) = start.numbers.keys().find(|own| !end.numbers.contains_key(own) && !numbers_gone.contains(own)) { if !told { bad("a number is missing, and nobody says so", format!("{own}")); } }
    }
    for (what, times) in &count { println!("MEASURE COUNT {times} undo beside moves: {what}"); }
    for (what, (times, example)) in &wrong { println!("MEASURE WRONG {times} x {what}\n   {example}"); }
    println!("MEASURE {} undo-and-formula stories, {} kinds wrong", stories.count(), wrong.len());
}

#[test]
fn every_blocked_place_is_named() {
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (mut blocked, stories) = (0, seeds());
    for seed in stories.clone() {
        let mut random = Random(seed.wrapping_mul(0xA24B_AED4_963E_E407));
        let mut book = a_book(&mut random);
        // Several separate lines in one list of edits, from the last to the first.
        let is_row = random.below(2) == 0;
        let limit = if is_row { ROWS } else { COLUMNS };
        let mut lines: Vec<usize> = (0..2 + random.below(2)).map(|_| random.below(limit)).collect();
        lines.sort_unstable(); lines.dedup();
        let edits: Vec<_> = lines.iter().rev().map(|&at| { let line = if is_row { (at + 1).to_string() } else { char::from(b'A' + at as u8).to_string() }; format!(r#"{{"action":"insertCells","target":"Data!{line}:{line}"}}"#) }).collect();
        if made(&mut book, &edits.join(","), &EditOptions::default()).status != EditStatus::Changed { continue; }
        let new_lines: Vec<usize> = lines.iter().enumerate().map(|(before, at)| at + before).collect();
        let mut written = Vec::new();
        for _ in 0..1 + random.below(4) {
            let line = new_lines[random.below(new_lines.len())];
            let (row, column) = if is_row { (line, random.below(COLUMNS)) } else { (random.below(ROWS), line) };
            if made(&mut book, &format!(r#"{{"action":"writeCells","target":"Data!{}","values":888}}"#, name(row, column)), &as_app()).status == EditStatus::Changed { written.push((row, column)); }
        }
        let undone = book.undo(&UndoOpts::default());
        let named = cells_named(&undone);
        let text = format!("seed {seed}: {} , theirs in {:?}\n      {:?} {:?}", edits.join(","), written.iter().map(|&(row, column)| name(row, column)).collect::<Vec<_>>(), undone.status, undone.problems.iter().map(|one| &one.message).collect::<Vec<_>>());
        if written.is_empty() { continue; }
        blocked += 1;
        if undone.status != EditStatus::Refused { wrong.entry("an undo removes their value".to_owned()).or_insert_with(|| (0, text)).0 += 1; }
        else if written.iter().any(|&(row, column)| !named.iter().any(|&(sheet, of)| sheet == 0 && inside(of, row, column))) { wrong.entry("a blocked place isn't named".to_owned()).or_insert_with(|| (0, text)).0 += 1; }
    }
    for (what, (times, example)) in &wrong { println!("MEASURE WRONG {times} x {what}\n   {example}"); }
    println!("MEASURE {} stories with blocked lines, {blocked} blocked, {} kinds wrong", stories.count(), wrong.len());
}
