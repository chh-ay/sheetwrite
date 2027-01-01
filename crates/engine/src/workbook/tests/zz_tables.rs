//! Probe of a reader, not for the repository: random edits around tables.
use std::fmt::Write as _;
use std::panic::{catch_unwind, AssertUnwindSafe};

use sheetwrite_document::{apply_edits, check_edits, document_as_changes, to_json};

use super::*;
use crate::store::edits::changes_in_steps::WholeEdit;

fn changes_of(undo: &sheetwrite_document::Undo) -> Vec<Change> {
    undo.parts().iter().flat_map(|own| own.part.clone().into_changes()).collect()
}
use crate::tests::support::shown as value;

const COLUMNS: usize = 9;
const ROWS: usize = 22;

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, count: usize) -> usize {
        (self.next() >> 11) as usize % count
    }
    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }
    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}

fn start(objects: &[String]) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(COLUMNS, ROWS);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    write(&mut workbook, "Data!A3:C7", r#"[["Item","Units","Price"],["a",2,10],["b",3,20],["a",5,30],["c",7,40]]"#);
    write(&mut workbook, "Data!A13:B15", r#"[["Low","High"],[1,2],[3,4]]"#);
    write(&mut workbook, "Data!E2:E4", "[[11],[12],[13]]");
    put(&mut workbook, r#"{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Sales","area":"A3:C7","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}}"#);
    write(&mut workbook, "Data!H1:H4", r#"[[{"formula":"=SUM(Sales[Units])"}],[{"formula":"=COUNTA(Sales)"}],[{"formula":"=SUM(B4:B7)"}],[{"formula":"=SUM(Sales[[Units]:[Price]])"}]]"#);
    for object in objects {
        put(&mut workbook, object);
    }
    workbook
}

fn put(workbook: &mut Workbook, change: &str) {
    let answer = workbook.store.change_objects(&format!("[{change}]"));
    assert!(!answer.contains("\"code\""), "{change}: {answer}");
}

/// Each new column gets a number that no other one had, so a second try has another one.
fn without_column_numbers(objects: &str) -> String {
    let mut out = objects.to_owned();
    // The text is inside another JSON text, so its quotes have a backslash.
    for (start, instead) in [(r#",\"lastRemovedNumber\":"#, ""), (r#"\"column-"#, r#"\"column"#)] {
        let mut pieces = out.split(start);
        let mut clean = pieces.next().unwrap().to_owned();
        for piece in pieces {
            clean.push_str(instead);
            clean.push_str(piece.trim_start_matches(|own: char| own.is_ascii_digit()));
        }
        out = clean;
    }
    out
}

fn state(workbook: &Workbook) -> String {
    let store = workbook.store();
    let mut out = String::new();
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let formula = formula_text(store, 0, row, column);
            let shown = value(store, 0, row, column);
            let style = store.get_cell(0, row, column).style();
            if !formula.is_empty() || !shown.is_empty() || style != 0 {
                let _ = writeln!(out, "R{}C{} {formula} -> {shown} s{style}", row + 1, column + 1);
            }
        }
    }
    let objects = to_json(&document_as_changes(store.document()));
    let objects = without_column_numbers(&objects);
    let _ = write!(out, "{}", objects.replace("},{\"type\"", "},\n{\"type\""));
    out
}

/// The lines that only one of them has.
fn difference(one: &str, other: &str) -> String {
    let mut out = String::new();
    for line in one.lines().filter(|line| !other.lines().any(|own| own == *line)) {
        let _ = writeln!(out, "  - {line}");
    }
    for line in other.lines().filter(|line| !one.lines().any(|own| own == *line)) {
        let _ = writeln!(out, "  + {line}");
    }
    out
}

fn area(random: &mut Random, rows: (usize, usize), columns: (usize, usize)) -> String {
    let top = rows.0 + random.below(rows.1 - rows.0 + 1);
    let left = columns.0 + random.below(columns.1 - columns.0 + 1);
    let bottom = (top + random.below(6)).min(ROWS);
    let right = (left + random.below(3)).min(COLUMNS);
    let letter = |column: usize| char::from(b'A' + (column - 1) as u8);
    format!("Data!{}{top}:{}{bottom}", letter(left), letter(right))
}

fn table_edit(random: &mut Random) -> String {
    let name = random.pick(&["Sales", "Sales", "Sales", "Table1", "Low"]);
    match random.below(9) {
        0 | 1 => {
            let target = if random.one_in(2) { "Data!A13:B15".to_owned() } else { area(random, (1, 18), (1, 6)) };
            let header = random.one_in(2);
            let named = if random.one_in(2) { r#","name":"Low""# } else { "" };
            format!(r#"{{"action":"createTable","target":"{target}","hasHeaderRow":{header}{named}}}"#)
        }
        2 | 3 | 4 => {
            let target = random.pick(&["A3:C9", "A3:B7", "B3:C7", "A3:D7", "A3:C5", "A3:C6", "A3:C10", "A2:C7", "A4:D8", "B3:E9", "A13:B17", "A13:C15", "A3:A7"]);
            format!(r#"{{"action":"resizeTable","name":"{name}","target":"Data!{target}"}}"#)
        }
        5 | 6 | 7 => {
            let rows = random.pick(&[r#""totals":true"#, r#""totals":false"#, r#""header":false"#, r#""header":true"#, r#""header":false,"totals":true"#, r#""header":true,"totals":false"#, r#""header":true,"totals":true"#]);
            format!(r#"{{"action":"setTableRows","name":"{name}",{rows}}}"#)
        }
        _ => format!(r#"{{"action":"tableToCells","name":"{name}"}}"#),
    }
}

fn other_edit(random: &mut Random) -> String {
    match random.below(14) {
        0 | 1 => {
            let cell = random.pick(&["A3", "B3", "C3", "D3", "A2", "A13", "B13", "B8", "A8"]);
            let text = random.pick(&[r#""Units""#, r#""Count""#, "2024", "null", r#""item""#, r#"{"formula":"=1+1"}"#, r#""a b""#, "true"]);
            format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":{text}}}"#)
        }
        2 | 3 => {
            let cell = random.pick(&["D4", "D5", "F2", "F9", "C5", "B9", "G1", "A10"]);
            let formula = random.pick(&["=SUM(Sales[Units])", "=Sales[@Units]*2", "=COUNTA(Sales[#Headers])", "=SUM(Sales[#Totals])", "=SUM(Low)", "=B4+1", "=SUM(A3:C8)", "=SUBTOTAL(109,Sales[Price])", "=SUM(Table1[Column1])"]);
            format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":{{"formula":"{formula}"}}}}"#)
        }
        4 => format!(r#"{{"action":"writeCells","target":"{}","values":7}}"#, area(random, (1, 16), (1, 6))),
        5 => format!(r#"{{"action":"clearCells","target":"{}"}}"#, area(random, (1, 16), (1, 6))),
        6 => format!(r#"{{"action":"insertCells","target":"Data!{0}:{0}"}}"#, 1 + random.below(15)),
        7 => {
            let first = 1 + random.below(15);
            format!(r#"{{"action":"deleteCells","target":"Data!{first}:{}"}}"#, first + random.below(3))
        }
        8 => format!(r#"{{"action":"{}","target":"Data!{1}:{1}"}}"#, random.pick(&["insertCells", "deleteCells"]), random.pick(&["A", "B", "C", "D"])),
        9 => format!(r#"{{"action":"insertCells","target":"{}","shift":"{}"}}"#, area(random, (1, 15), (1, 6)), random.pick(&["down", "right"])),
        10 => format!(r#"{{"action":"deleteCells","target":"{}","shift":"{}"}}"#, area(random, (1, 15), (1, 6)), random.pick(&["up", "left"])),
        11 => format!(r#"{{"action":"moveCells","source":"{}","startCell":"Data!{}"}}"#, random.pick(&["Data!A3:C7", "Data!A3:C3", "Data!B4:B5", "Data!E2:E4", "Data!A13:B15", "Data!B3"]), random.pick(&["A3", "D3", "A9", "E10", "B3", "C1"])),
        12 => format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{}"}}}}"#, random.pick(&["Orders", "Sales", "sales", "Low"])),
        _ => format!(r#"{{"action":"mergeCells","target":"{}"}}"#, area(random, (1, 16), (1, 6))),
    }
}

/// Values in F to H, which no table action moves.
fn edit_elsewhere(random: &mut Random) -> String {
    let cell = random.pick(&["G5", "G6", "G15", "I2", "I8"]);
    let content = random.pick(&["41", r#""theirs""#, r#"{"formula":"=1+2"}"#]);
    format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":{content}}}"#)
}

/// Theirs, inside the table: no comparison with a workbook of their own then.
fn edit_inside(random: &mut Random) -> String {
    let cell = random.pick(&["B4", "B5", "A3", "B3", "C3", "A8", "B8", "D3", "A2", "A7"]);
    let content = random.pick(&["41", r#""theirs""#, "null", r#""Units""#]);
    format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":{content}}}"#)
}

/// As [`Workbook::edit`], and what the others hear of it.
fn edit(workbook: &mut Workbook, edits: &str, skips: bool) -> (EditResult, Option<Vec<Change>>) {
    let list = edits_from_json(&format!("[{edits}]")).unwrap();
    let options = EditOptions {
        on_refused_cell: if skips { OnRefusedCell::Skip } else { OnRefusedCell::RejectBatch },
        ..EditOptions::default()
    };
    let (said, none) = workbook.open(|ids| WholeEdit::New(ids), |own| check_edits(list.clone(), own, &options));
    assert!(none.is_none());
    let result = workbook.edit(list, &options);
    assert_eq!(said.status, result.status, "check of {edits}: {:?} and {:?}", said.problems, result.problems);
    for problem in &result.problems {
        assert_ne!(problem.code, ProblemCode::InternalFault, "{edits}: {problem:?}");
    }
    (result, None)
}

/// Makes the edit in a workbook that is thrown away, to see what is sent.
fn sent(mut copy: Workbook, edits: &str, skips: bool) -> (Workbook, Option<Vec<Change>>) {
    let list = edits_from_json(&format!("[{edits}]")).unwrap();
    let options = EditOptions {
        on_refused_cell: if skips { OnRefusedCell::Skip } else { OnRefusedCell::RejectBatch },
        ..EditOptions::default()
    };
    let (_, made) = copy.open(|ids| WholeEdit::New(ids), |own| apply_edits(list, own, &options));
    let changes = made.map(|made| {
        let redo = copy.store.make_undo(&made.changes.undo).unwrap().undo;
        let mut all = changes_of(&redo);
        all.extend(made.changes.added);
        all
    });
    (copy, changes)
}

fn headers_are_names(workbook: &Workbook, context: &str) {
    let store = workbook.store();
    let whole = sheetwrite_base::Area::new(
        crate::cell_area::cell_at(0, 0).unwrap(),
        crate::cell_area::cell_at(ROWS as u32 - 1, COLUMNS as u32 - 1).unwrap(),
    );
    let on_sheet = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    for object in store.document().objects().meeting(&on_sheet, ObjectType::Table, &[whole]) {
        let sheetwrite_document::DocumentObject::Table(table) = object else { continue };
        assert!(table.fits_its_area(), "{context}: {table:?}");
        if table.hides_header { continue }
        for (at, column) in table.area.cells().zip(table.columns.as_slice()) {
            let (row, place) = (at.row.index() as usize, at.col.index() as usize);
            let cell = store.get_cell(0, row, place);
            assert_eq!(cell.string().as_deref(), Some(column.name.as_str()), "{context}: header of {} in R{}C{}", table.name.as_str(), row + 1, place + 1);
            assert_eq!(formula_text(store, 0, row, place), "", "{context}: a formula in a header");
        }
    }
}

const OBJECTS: &[&str] = &[
    r#"{"type":"note","sheetId":"s1","put":{"id":"n1","cell":"B8","text":"below"}}"#,
    r#"{"type":"note","sheetId":"s1","put":{"id":"n2","cell":"A3","text":"header"}}"#,
    r#"{"type":"note","sheetId":"s1","put":{"id":"n3","cell":"B2","text":"above"}}"#,
    r#"{"type":"merge","sheetId":"s1","put":{"id":"m1","area":"A9:B9"}}"#,
    r#"{"type":"merge","sheetId":"s1","put":{"id":"m2","area":"A2:C2"}}"#,
    r#"{"type":"merge","sheetId":"s1","put":{"id":"m3","area":"C8:D8"}}"#,
    r#"{"type":"link","sheetId":"s1","put":{"id":"l1","areas":["A8"],"target":{"web":"https://example.com/"}}}"#,
    r#"{"type":"conditionalFormat","sheetId":"s1","put":{"id":"f1","areas":["B4:B9"],"priority":1,"condition":{"formula":"=SUM(Sales[Units])>B4"}}}"#,
    r#"{"type":"validationRule","sheetId":"s1","put":{"id":"v1","areas":["B4:C8"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=99"}}}}}"#,
    r#"{"type":"name","put":{"id":"d1","name":"Total","target":{"formula":"=SUM(Sales[Units])"}}}"#,
    r#"{"type":"name","put":{"id":"d2","name":"Block","target":{"cells":{"sheetId":"s1","area":"A3:C8"}}}}"#,
    r#"{"type":"protectedRange","sheetId":"s1","put":{"id":"r1","areas":["B8"]}}"#,
    r#"{"type":"protectedRange","sheetId":"s1","put":{"id":"r2","areas":["B3"]}}"#,
    r#"{"type":"protectedRange","sheetId":"s1","put":{"id":"r3","areas":["C5:C6"]}}"#,
    r#"{"type":"table","sheetId":"s1","put":{"id":"t2","name":"Below","area":"B10:D12","columns":[{"id":"a","name":"x"},{"id":"b","name":"y"},{"id":"c","name":"z"}],"hideHeader":true}}"#,
];

fn story(seed: u64, counts: &mut [usize; 6]) -> Vec<String> {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for _ in 0..5 { random.next(); }
    let mut objects: Vec<String> = Vec::new();
    for object in OBJECTS {
        if random.one_in(5) { objects.push((*object).to_owned()); }
    }
    // A merge can't be on the table below.
    let has_below = objects.iter().any(|own| own.contains("\"t2\""));
    objects.retain(|own| !(has_below && own.contains("\"m1\"")));

    let mut mine = start(&objects);
    let mut before_mine: Vec<(String, bool)> = Vec::new();
    let context = |steps: &[(String, bool)], now: &str| format!("seed {seed}\n objects {objects:#?}\n steps {steps:#?}\n now {now}");
    let undo = UndoOptions::default();
    let mut found = Vec::new();

    for _ in 0..1 + random.below(3) {
        let edits = match random.below(6) {
            0 => format!("{},{}", table_edit(&mut random), table_edit(&mut random)),
            1 => format!("{},{}", other_edit(&mut random), table_edit(&mut random)),
            2 | 3 => other_edit(&mut random),
            _ => table_edit(&mut random),
        };
        let skips = random.one_in(3);
        let now = context(&before_mine, &edits);
        let before = state(&mine);
        let (result, _) = edit(&mut mine, &edits, skips);
        counts[0] += 1;
        let after = state(&mine);
        if result.status != EditStatus::Changed {
            if before != after { found.push(format!("NOT CHANGED BUT {:?}\n{now}\n{}", result.status, difference(&before, &after))); }
            continue;
        }
        counts[1] += 1;
        headers_are_names(&mine, &now);

        // Somebody else hears of it.
        let rebuilt = |steps: &[(String, bool)]| {
            let mut own = start(&objects);
            for (step, skipped) in steps { edit(&mut own, step, *skipped); }
            own
        };
        let (_, changes) = sent(rebuilt(&before_mine), &edits, skips);
        let mut theirs = rebuilt(&before_mine);
        match changes {
            None => found.push(format!("NOTHING SENT\n{now}")),
            Some(changes) => match theirs.make_confirmed(changes) {
                Err(refusal) => found.push(format!("THE OTHERS REFUSE {refusal:?}\n{now}")),
                Ok(_) => {
                    let heard = state(&theirs);
                    if heard != after { found.push(format!("OTHERS SEE SOMETHING ELSE\n{now}\n{}", difference(&after, &heard))); }
                    theirs.store.recompute_all_sheets();
                    let fresh = state(&theirs);
                    if fresh != heard { found.push(format!("STALE RESULT\n{now}\n{}", difference(&heard, &fresh))); }
                }
            },
        }

        let undone = mine.undo(&undo);
        let back = state(&mine);
        if undone.status == EditStatus::Changed || undone.problems.iter().all(|own| !matches!(own.code, ProblemCode::Protected | ProblemCode::Locked)) {
            if back != before { found.push(format!("UNDO {:?} {:?}\n{now}\n{}", undone.status, codes(&undone), difference(&before, &back))); }
        }
        if undone.status == EditStatus::Changed && back == before {
            let redone = mine.redo(&undo);
            let again = state(&mine);
            if again != after { found.push(format!("REDO {:?} {:?}\n{now}\n{}", redone.status, codes(&redone), difference(&after, &again))); }
        }

        // The other person writes something before my undo.
        let is_elsewhere = random.one_in(2);
        let other = if is_elsewhere { edit_elsewhere(&mut random) } else { edit_inside(&mut random) };
        let both = { let mut own = rebuilt(&before_mine); edit(&mut own, &edits, skips); own };
        let (_, reply) = sent(both, &other, false);
        if let Some(reply) = reply {
            counts[2] += 1;
            let mut own = rebuilt(&before_mine);
            edit(&mut own, &edits, skips);
            own.make_confirmed(reply).unwrap_or_else(|refusal| panic!("{refusal:?} for {other}\n{now}"));
            let with_theirs = state(&own);
            headers_are_names(&own, &format!("BEFORE MY UNDO, after {other}\n{now}"));
            let undone = own.undo(&undo);
            for problem in &undone.problems { assert_ne!(problem.code, ProblemCode::InternalFault, "{problem:?} {other}\n{now}"); }
            headers_are_names(&own, &format!("undo after {other}\n{now}"));
            let mut only_theirs = rebuilt(&before_mine);
            let moves_all = ["\"Data!1:", ":{0}"].iter().any(|_| false) || edits.contains("insertCells") || edits.contains("deleteCells") || edits.contains("moveCells") || edits.contains("Data!F") || edits.contains("Data!G") || edits.contains(":G") || edits.contains(":H") || edits.contains(":I");
            if is_elsewhere && !moves_all && undone.status == EditStatus::Changed {
                counts[3] += 1;
                edit(&mut only_theirs, &other, false);
                let expected = state(&only_theirs);
                let got = state(&own);
                if got != expected { found.push(format!("UNDO BESIDE {other} {:?}\n{now}\n{}", codes(&undone), difference(&expected, &got))); }
            }
            if undone.status == EditStatus::Changed {
                own.redo(&undo);
                let again = state(&own);
                if is_elsewhere && again != with_theirs { found.push(format!("REDO BESIDE {other}\n{now}\n{}", difference(&with_theirs, &again))); }
                headers_are_names(&own, &format!("redo after {other}\n{now}"));
            } else { counts[4] += 1; }
        }
        // Go on from the edit, made once.
        before_mine.push((edits, skips));
        mine = rebuilt(&before_mine);
    }
    found
}

/// My edit, then a larger change of somebody else (rows, columns, cells, tables), then my undo
/// and redo, twice. Where nobody is told of a problem, a redo gives what was there before.
#[test]
fn zz_tables_beside_larger_changes() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (first, count) = (number("SEED", 1), number("STORIES", 300));
    std::panic::set_hook(Box::new(|_| {}));
    let mut counts = [0_usize; 5];
    let mut kinds: std::collections::BTreeMap<String, (usize, String)> = std::collections::BTreeMap::new();
    for seed in first..first + count {
        let mut found: Vec<(String, String)> = Vec::new();
        let told = catch_unwind(AssertUnwindSafe(|| {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            for _ in 0..5 { random.next(); }
            let mut objects: Vec<String> = OBJECTS.iter().filter(|_| random.one_in(6)).map(|own| (*own).to_owned()).collect();
            let has_below = objects.iter().any(|own| own.contains("\"t2\""));
            objects.retain(|own| !(has_below && own.contains("\"m1\"")));
            let mine = match random.below(6) {
                0 => format!("{},{}", other_edit(&mut random), table_edit(&mut random)),
                1 | 2 | 3 => other_edit(&mut random),
                _ => table_edit(&mut random),
            };
            let theirs = match random.below(6) {
                0 | 1 => table_edit(&mut random),
                2 | 3 => field_edit(&mut random).to_owned(),
                _ => other_edit(&mut random),
            };
            let now = format!("seed {seed}\n objects {objects:#?}\n now {mine}\n theirs {theirs}");

            let mut own = start(&objects);
            if edit(&mut own, &mine, false).0.status != EditStatus::Changed { return; }
            counts[0] += 1;
            let both = { let mut copy = start(&objects); edit(&mut copy, &mine, false); copy };
            let (_, Some(reply)) = sent(both, &theirs, false) else { return };
            if own.make_confirmed(reply).is_err() { return; }
            counts[1] += 1;
            let options = UndoOptions::default();
            let with_theirs = state(&own);
            headers_are_names(&own, &format!("BEFORE MY UNDO\n{now}"));

            let mut undone_states: Vec<String> = Vec::new();
            for turn in ["first", "second"] {
                let undone = own.undo(&options);
                headers_are_names(&own, &format!("{turn} undo\n{now}"));
                for problem in &undone.problems { assert_ne!(problem.code, ProblemCode::InternalFault, "{turn} undo {problem:?}\n{now}"); }
                if undone.status != EditStatus::Changed || !undone.problems.is_empty() { counts[2] += 1; return; }
                let after_undo = state(&own);
                for mark in MARKS {
                    if theirs.contains(mark) && with_theirs.contains(mark) && !after_undo.contains(mark) {
                        found.push((format!("{turn} UNDO LOSES {mark} | {}", kind(&mine, &theirs)), format!("{now}\n{}", difference(&with_theirs, &after_undo))));
                        return;
                    }
                }
                if let Some(before) = undone_states.last() {
                    if *before != after_undo { found.push((format!("SECOND UNDO | {}", kind(&mine, &theirs)), format!("{now}\n{}", difference(before, &after_undo)))); }
                }
                undone_states.push(after_undo);

                let redone = own.redo(&options);
                headers_are_names(&own, &format!("{turn} redo\n{now}"));
                for problem in &redone.problems { assert_ne!(problem.code, ProblemCode::InternalFault, "{turn} redo {problem:?}\n{now}"); }
                if redone.status != EditStatus::Changed || !redone.problems.is_empty() { counts[3] += 1; return; }
                counts[4] += 1;
                let again = state(&own);
                if again != with_theirs { found.push((format!("{turn} REDO | {}", kind(&mine, &theirs)), format!("{now}\n{}", difference(&with_theirs, &again)))); return; }
            }
        }));
        if let Err(fault) = told {
            let text = fault.downcast_ref::<String>().cloned().unwrap_or_default();
            let start: String = text.lines().next().unwrap_or("").chars().filter(|own| !own.is_ascii_digit()).take(70).collect();
            found.push((format!("PANIC | {start}"), format!("seed {seed}\n{text}")));
        }
        for (head, text) in found {
            let entry = kinds.entry(head).or_insert_with(|| (0, String::new()));
            entry.0 += 1;
            if entry.1.is_empty() || text.len() < entry.1.len() { entry.1 = text; }
        }
    }
    let _ = std::panic::take_hook();
    println!("mine made {} beside theirs {} undo with a problem {} redo with a problem {} redone and compared {}", counts[0], counts[1], counts[2], counts[3], counts[4]);
    for (head, (times, example)) in &kinds { println!("=== {times} x {head}\n{example}\n"); }
}

/// The smallest cases: only lines of mine, and a change of the whole table by somebody else.
#[test]
fn zz_whole_table_of_others() {
    let told = |workbook: &Workbook| {
        let store = workbook.store();
        let table = store.sheet_objects(0, "table").unwrap_or_default();
        let only: String = table.split(r#","columns""#).next().unwrap_or("").chars().take(110).collect();
        let sums: Vec<_> = (0..4).flat_map(|row| (5..9).map(move |column| (row, column))).filter(|&(row, column)| formula_text(store, 0, row, column).contains("SUM(")).map(|(row, column)| format!("{}={}", formula_text(store, 0, row, column), value(store, 0, row, column))).take(1).collect();
        let hides = if table.contains("hideHeader") { " no header" } else { "" };
        format!("{only}{hides} {sums:?}")
    };
    for mine in [
        r#"{"action":"deleteCells","target":"Data!5:5"}"#,
        r#"{"action":"deleteCells","target":"Data!9:9"}"#,
        r#"{"action":"deleteCells","target":"Data!1:1"}"#,
        r#"{"action":"deleteCells","target":"Data!4:4"}"#,
        r#"{"action":"deleteCells","target":"Data!7:7"}"#,
        r#"{"action":"deleteCells","target":"Data!7:8"}"#,
        r#"{"action":"deleteCells","target":"Data!6:7"}"#,
        r#"{"action":"deleteCells","target":"Data!A:A"}"#,
        r#"{"action":"deleteCells","target":"Data!B:B"}"#,
        r#"{"action":"deleteCells","target":"Data!C:C"}"#,
        r#"{"action":"deleteCells","target":"Data!D:D"}"#,
        r#"{"action":"deleteCells","target":"Data!B3:B7","shift":"left"}"#,
        r#"{"action":"deleteCells","target":"Data!A5:C5","shift":"up"}"#,
        r#"{"action":"deleteCells","target":"Data!A7:C7","shift":"up"}"#,
        r#"{"action":"insertCells","target":"Data!8:8"}"#,
        r#"{"action":"insertCells","target":"Data!B3:B7","shift":"right"}"#,
        r#"{"action":"insertCells","target":"Data!A5:C5","shift":"down"}"#,
        r#"{"action":"moveCells","source":"Data!A3:C7","startCell":"Data!A14"}"#,
        r#"{"action":"resizeTable","name":"Sales","target":"Data!A3:C6"}"#,
        r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
        r#"{"action":"writeCells","target":"Data!B3","values":"Count"}"#,
        r#"{"action":"insertCells","target":"Data!5:5"}"#,
        r#"{"action":"insertCells","target":"Data!B:B"}"#,
        r#"{"action":"insertCells","target":"Data!1:1"}"#,
    ] {
        for theirs in [
            r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#,
            r#"{"action":"setTableRows","name":"Sales","header":false}"#,
            r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
            r#"{"action":"resizeTable","name":"Sales","target":"Data!A3:B8"}"#,
            r#"{"action":"moveCells","source":"WHOLE","startCell":"Data!A12"}"#,
        ] {
            let mut own = start(&[]);
            edit(&mut own, mine, false);
            let both = { let mut copy = start(&[]); edit(&mut copy, mine, false); copy };
            let table = both.store().sheet_objects(0, "table").unwrap();
            let area = table.split(r#""area":""#).nth(1).unwrap().split('"').next().unwrap().to_owned();
            let theirs = theirs.replace("WHOLE", &format!("Data!{area}"));
            let (_, Some(reply)) = sent(both, &theirs, false) else { println!("WHOLE {mine} | {theirs}: refused"); continue };
            own.make_confirmed(reply).unwrap();
            let before = told(&own);
            let undone = own.undo(&UndoOptions::default());
            let middle = told(&own);
            let redone = own.redo(&UndoOptions::default());
            let after = told(&own);
            // What is only theirs must still be there between my undo and my redo.
            let is_theirs_there = if theirs.contains("Orders") { middle.contains("Orders") }
                else if theirs.contains("header") { middle.contains("hideHeader") || middle.contains("no header") }
                else if theirs.contains("totals") { middle.contains("totals\":true") }
                else if theirs.contains("moveCells") { !middle.contains("\"area\":\"A3") && !middle.contains("\"area\":\"A2") }
                else { !middle.contains(":C7\"") };
            let is_said = undone.status != EditStatus::Changed || !undone.problems.is_empty();
            let verdict = match (is_theirs_there, is_said, before == after) {
                (true, _, true) => "SAME",
                (true, _, false) => "REDO DIFFERS",
                (false, true, _) => "SAID",
                (false, false, _) => "LOST IN UNDO",
            };
            if verdict == "LOST IN UNDO" { println!("LOSS {mine} | {}", theirs.split("\"action\":\"").nth(1).unwrap()); }
            println!("WHOLE {verdict} {mine} | {theirs}");
            if before != after {
                println!("    with theirs {before}\n    undo {:?} {:?} {middle}\n    redo {:?} {:?} {after}", undone.status, codes(&undone), redone.status, codes(&redone));
            }
        }
    }
}

/// They move what my deletion had cut, I undo, and I redo.
#[test]
fn zz_moved_then_redone() {
    let told = |workbook: &Workbook| {
        let store = workbook.store();
        let mut all = Vec::new();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let formula = formula_text(store, 0, row, column);
                if !formula.is_empty() { all.push(format!("{formula} -> {}", value(store, 0, row, column))); }
            }
        }
        all.join("  ;  ")
    };
    let delete = |target: &str| format!(r#"{{"action":"deleteCells","target":"Data!{target}"}}"#);
    for (mine, source) in [("7:7", "A3:C6"), ("5:5", "A3:C6"), ("B:B", "A3:B7"), ("C:C", "A3:B7"), ("D:D", "A3:C7"), ("1:1", "A2:C6"), ("4:4", "A3:C6"), ("7:7", "B4:B6"), ("7:7", "A1:C6")] {
        for plain in [false, true] {
            let begin = || {
                let mut own = start(&[]);
                if plain { edit(&mut own, r#"{"action":"tableToCells","name":"Sales"}"#, false); }
                own
            };
            let theirs = format!(r#"{{"action":"moveCells","source":"Data!{source}","startCell":"Data!A20"}}"#);
            let mut own = begin();
            edit(&mut own, &delete(mine), false);
            let mut copy = begin();
            edit(&mut copy, &delete(mine), false);
            let (_, Some(reply)) = sent(copy, &theirs, false) else { println!("MOVED {mine} {source} plain {plain}: refused"); continue };
            own.make_confirmed(reply).unwrap();
            let before = told(&own);
            let undone = own.undo(&UndoOptions::default());
            let middle = told(&own);
            let redone = own.redo(&UndoOptions::default());
            let after = told(&own);
            println!("MOVED {} {mine} {source} plain {plain}\n    theirs {before}\n    undo {:?} {:?} {middle}\n    redo {:?} {:?} {after}", if before == after { "same" } else { "DIFFERS" }, undone.status, codes(&undone), redone.status, codes(&redone));
        }
    }
}

/// After my undo, everything is as if only they had made their edit.
#[test]
fn zz_as_if_alone() {
    let rename = r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#;
    let head = |cell: &str| format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":"Count"}}"#);
    let shift = |from: &str, to: &str| format!(r#"{{"action":"moveCells","source":"Data!{from}","startCell":"Data!{to}"}}"#);
    let delete = |target: &str| format!(r#"{{"action":"deleteCells","target":"Data!{target}"}}"#);
    let objects = [
        r#"{"type":"validationRule","sheetId":"s1","put":{"id":"v9","areas":["E9:E10"],"alert":{"style":"stop"},"condition":{"custom":{"formula":"=COUNTA(Sales)>1"}}}}"#,
        r#"{"type":"validationRule","sheetId":"s1","put":{"id":"v8","areas":["B4:C8"],"alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=SUM(Sales[Price])"}}}}}"#,
        r#"{"type":"conditionalFormat","sheetId":"s1","put":{"id":"c9","areas":["E9:E10"],"rule":{"formula":{"formula":"=COUNTA(Sales)>1","style":{"font":{"bold":true}}}},"priority":1}}"#,
        r#"{"type":"name","put":{"id":"d1","name":"Total","target":{"formula":"=SUM(Sales[Units])"}}}"#,
    ];
    let begin = || {
        let mut own = start(&[]);
        for object in objects {
            let answer = own.store.change_objects(&format!("[{object}]"));
            if answer.contains("\"code\"") { println!("NOT PUT {object} {answer}"); }
        }
        write(&mut own, "Data!C4:C7", r#"[[{"formula":"=[@Units]*2"}],[{"formula":"=[@Units]*2"}],[{"formula":"=Sales[@Units]*2"}],[{"formula":"=[@Units]*2"}]]"#);
        write(&mut own, "Data!E9:E10", r#"[[1],[{"formula":"=SUM(Sales[Units])"}]]"#);
        own
    };
    let mut cases = Vec::new();
    for mine in ["A:A", "B:B", "C:C", "5:5", "7:7", "9:10", "1:1", "E:E"] {
        let row = if mine == "1:1" { "2" } else { "3" };
        let column = if mine == "A:A" { "A" } else { "B" };
        let end = match mine { "A:A" | "B:B" | "C:C" => "B", _ => "C" };
        let last = match mine { "5:5" | "7:7" | "1:1" => 6, _ => 7 };
        let whole = format!("A{row}:{end}{last}");
        cases.push((mine, rename.to_owned(), rename.to_owned()));
        if mine != "B:B" { cases.push((mine, head(&format!("{column}{row}")), head("B3"))); }
        if mine != "B:B" { cases.push((mine, format!("{},{},{}", rename, head(&format!("{column}{row}")), shift(&whole, "A20")), format!("{},{},{}", rename, head("B3"), shift("A3:C7", "A20")))); }
        cases.push((mine, format!("{rename},{}", shift(&whole, "A20")), format!("{rename},{}", shift("A3:C7", "A20"))));
    }
    let (mut same, mut all) = (0, 0);
    for (mine, beside, alone_edit) in &cases {
        for turns in 0..3 {
            let mut alone = begin();
            edit(&mut alone, alone_edit, false);
            let mut own = begin();
            edit(&mut own, &delete(mine), false);
            let mut copy = begin();
            edit(&mut copy, &delete(mine), false);
            // They rename only after my undo and redo.
            for _ in 0..turns {
                own.undo(&UndoOptions::default());
                own.redo(&UndoOptions::default());
            }
            let (_, Some(reply)) = sent(copy, beside, false) else { println!("REFUSED {mine} {beside}"); break };
            if let Err(why) = own.make_confirmed(reply) { println!("NOT CONFIRMED {mine} {why:?}"); break; }
            let with_both = state(&own);
            let undone = own.undo(&UndoOptions::default());
            all += 1;
            if state(&own) == state(&alone) { same += 1; } else { println!("ALONE {mine} | {beside} | turns {turns} {:?} {:?}\n{}", undone.status, codes(&undone), difference(&state(&alone), &state(&own))); }
            let redone = own.redo(&UndoOptions::default());
            if undone.status == EditStatus::Changed && state(&own) != with_both { println!("REDO {mine} | {beside} | turns {turns} {:?} {:?}\n{}", redone.status, codes(&redone), difference(&with_both, &state(&own))); }
        }
    }
    println!("AS IF ALONE {same} of {all}");
}

/// Harder renames. `mine` are my edits, one step each; `theirs` come after them, and `late`
/// between my undo and my redo.
#[test]
fn zz_names_traded() {
    let told = |workbook: &Workbook| {
        let store = workbook.store();
        let mut all = Vec::new();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let formula = formula_text(store, 0, row, column);
                if !formula.is_empty() {
                    all.push(format!("{formula} -> {}", value(store, 0, row, column)));
                }
            }
        }
        all.join("  ;  ")
    };
    let table = |id: &str, name: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"{id}","object":{{"name":"{name}"}}}}"#);
    let other = r#"{"type":"table","sheetId":"s1","put":{"id":"t2","name":"Rates","area":"A13:B15","columns":[{"id":"k","name":"Low"},{"id":"l","name":"High"}]}}"#;
    let defined = r#"{"type":"name","put":{"id":"d1","name":"Total","target":{"formula":"=SUM(Sales[Units])"}}}"#;
    let delete = |target: &str| format!(r#"{{"action":"deleteCells","target":"Data!{target}"}}"#);
    let head = |cell: &str, text: &str| format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":"{text}"}}"#);
    let trade = format!("{},{},{}", table("t1", "Spare"), table("t2", "Sales"), table("t1", "Rates"));
    for (name, mine, theirs, late) in [
        ("names traded", vec![delete("B:B")], trade.clone(), String::new()),
        ("names traded, column C", vec![delete("C:C")], trade.clone(), String::new()),
        ("old name to another table", vec![delete("B:B")], format!("{},{}", table("t1", "Orders"), table("t2", "Sales")), String::new()),
        ("renamed between undo and redo", vec![delete("B:B")], String::new(), table("t1", "Orders")),
        ("renamed before the undo and before the redo", vec![delete("B:B")], table("t1", "Orders"), table("t1", "Again")),
        ("two edits of mine, then renamed", vec![delete("B:B"), delete("5:5")], table("t1", "Orders"), String::new()),
        ("two edits of mine, renamed late", vec![delete("B:B"), delete("5:5")], String::new(), table("t1", "Orders")),
        ("I rename too", vec![table("t1", "Mine"), delete("B:B")], table("t1", "Theirs"), String::new()),
        ("only I rename", vec![table("t1", "Mine"), delete("B:B")], String::new(), String::new()),
        ("columns traded", vec![delete("A:A")], format!("{},{},{}", head("A3", "Spare"), head("B3", "Units"), head("A3", "Price")), String::new()),
        ("columns traded, row deleted", vec![delete("1:1")], format!("{},{},{}", head("B2", "Spare"), head("C2", "Units"), head("B2", "Price")), String::new()),
        ("column renamed, row deleted", vec![delete("1:1")], head("B2", "Count"), String::new()),
        ("defined name renamed, its table column deleted", vec![delete("B:B")], r#"{"action":"setObject","type":"name","id":"d1","object":{"name":"Summe"}}"#.to_owned(), String::new()),
        ("defined name renamed, row with the formula deleted", vec![delete("9:9")], r#"{"action":"setObject","type":"name","id":"d1","object":{"name":"Summe"}}"#.to_owned(), String::new()),
        ("table renamed, what the defined name reads", vec![delete("B:B")], table("t1", "Orders"), String::new()),
    ] {
        let begin = || {
            let mut own = start(&[other.to_owned(), defined.to_owned()]);
            write(&mut own, "Data!H5:H9", r#"[[{"formula":"=SUM(Rates[High])"}],[{"formula":"=Total"}],[{"formula":"=COUNTA(Rates)"}],[{"formula":"=SUM(Sales[Price])"}],[{"formula":"=Total+B4"}]]"#);
            for one in &mine {
                let made = edit(&mut own, one, false).0;
                assert_eq!(made.status, EditStatus::Changed, "{name} {one} {:?}", codes(&made));
            }
            own
        };
        let mut own = begin();
        println!("TRADE {name}\n  mine   {}", told(&own));
        if !theirs.is_empty() {
            let (_, reply) = sent(begin(), &theirs, false);
            let Some(reply) = reply else { println!("  REFUSED"); continue };
            own.make_confirmed(reply).unwrap();
            println!("  theirs {}", told(&own));
        }
        for _ in &mine {
            let undone = own.undo(&UndoOptions::default());
            println!("  undo {:?} {:?} {}", undone.status, codes(&undone), told(&own));
        }
        if !late.is_empty() {
            let mut copy = begin();
            if !theirs.is_empty() { let (_, reply) = sent(begin(), &theirs, false); copy.make_confirmed(reply.unwrap()).unwrap(); }
            for _ in &mine { copy.undo(&UndoOptions::default()); }
            let (_, reply) = sent(copy, &late, false);
            let Some(reply) = reply else { println!("  LATE REFUSED"); continue };
            own.make_confirmed(reply).unwrap();
            println!("  late   {}", told(&own));
        }
        for _ in &mine {
            let redone = own.redo(&UndoOptions::default());
            println!("  redo {:?} {:?} {}", redone.status, codes(&redone), told(&own));
        }
        for _ in &mine { own.undo(&UndoOptions::default()); }
        println!("  again  {}", told(&own));
    }
}

/// Every formula beside a renamed table, after each step.
#[test]
fn zz_renamed_beside_a_deletion() {
    let told = |workbook: &Workbook| {
        let store = workbook.store();
        let mut all = Vec::new();
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let formula = formula_text(store, 0, row, column);
                if !formula.is_empty() {
                    all.push(format!("{formula} -> {}", value(store, 0, row, column)));
                }
            }
        }
        all.join("  ;  ")
    };
    for theirs in [
        r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#,
        r#"{"action":"writeCells","target":"Data!HEAD","values":"Count"}"#,
        r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Units"}}"#,
    ] {
    for mine in ["Data!A:A", "Data!B:B", "Data!C:C", "Data!D:D", "Data!5:5", "Data!7:7", "Data!1:1"] {
        // The header of `Units`, where my deletion has left it.
        let head = match mine { "Data!A:A" => "A3", "Data!1:1" => "B2", _ => "B3" };
        if mine == "Data!B:B" && theirs.contains("HEAD") { continue; }
        let theirs = theirs.replace("HEAD", head);
        let mine = format!(r#"{{"action":"deleteCells","target":"{mine}"}}"#);
        let mut own = start(&[]);
        edit(&mut own, &mine, false);
        let both = { let mut copy = start(&[]); edit(&mut copy, &mine, false); copy };
        let (_, Some(reply)) = sent(both, &theirs, false) else { println!("REFUSED {theirs}"); continue };
        own.make_confirmed(reply).unwrap();
        println!("CASE {mine} | {theirs}\n  theirs {}", told(&own));
        for turn in 1..3 {
            let undone = own.undo(&UndoOptions::default());
            println!("  undo {turn} {:?} {:?} {}", undone.status, codes(&undone), told(&own));
            let redone = own.redo(&UndoOptions::default());
            println!("  redo {turn} {:?} {:?} {}", redone.status, codes(&redone), told(&own));
        }
    }
    }
}

const MARKS: &[&str] = &["Theirs", "theirMessage", "priority\\\":77", "Orders"];

/// Somebody changes one field of an object and leaves its cells alone.
fn field_edit(random: &mut Random) -> &'static str {
    random.pick(&[
        r#"{"action":"setObject","sheetName":"Data","type":"validationRule","id":"v1","object":{"alert":{"style":"warning","message":"theirMessage"}}}"#,
        r#"{"action":"setObject","sheetName":"Data","type":"conditionalFormat","id":"f1","object":{"priority":77}}"#,
        r#"{"action":"setObject","type":"name","id":"d1","object":{"comment":"Theirs"}}"#,
        r#"{"action":"setObject","type":"name","id":"d2","object":{"comment":"Theirs"}}"#,
        r#"{"action":"setObject","sheetName":"Data","type":"note","id":"n1","object":{"text":"Theirs"}}"#,
        r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#,
    ])
}

fn kind(mine: &str, theirs: &str) -> String {
    let actions = |edits: &str| {
        let names: Vec<_> = edits.split("\"action\":\"").skip(1).filter_map(|rest| rest.split('"').next().map(str::to_owned)).collect();
        names.join("+")
    };
    format!("{} | {}", actions(mine), actions(theirs))
}

/// Hides a totals row after random edits, alone or with another edit. One line for each seed
/// with all that comes of it, to compare two builds or two switches.
#[test]
fn zz_hidden_totals_fingerprints() {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let detail = number("DETAIL", 0);
    let (first, count) = if detail > 0 { (detail, 1) } else { (number("SEED", 1), number("STORIES", 300)) };
    let (mut hidden, mut refused, mut panics) = (0, 0, 0);
    std::panic::set_hook(Box::new(|_| {}));
    for seed in first..first + count {
        let told = catch_unwind(AssertUnwindSafe(|| {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            for _ in 0..5 { random.next(); }
            let mut objects: Vec<String> = OBJECTS.iter().filter(|_| random.one_in(4)).map(|own| (*own).to_owned()).collect();
            let has_below = objects.iter().any(|own| own.contains("\"t2\""));
            objects.retain(|own| !(has_below && own.contains("\"m1\"")));
            let mut mine = start(&objects);
            let shown = r#"{"action":"setTableRows","name":"Sales","totals":true}"#;
            let mut steps = vec![shown.to_owned()];
            for _ in 0..random.below(4) {
                steps.push(if random.one_in(3) { table_edit(&mut random) } else { other_edit(&mut random) });
            }
            let total = random.pick(&["=SUM(Sales[Units])", "=Sales[[#Totals],[Units]]+1", "=B4*2", "=SUM(B3:B8)", "=C8"]);
            let cell = random.pick(&["A8", "B8", "C8", "D8", "G1"]);
            steps.push(format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":{{"formula":"{total}"}}}}"#));
            if random.one_in(2) { steps.push(shown.to_owned()); }
            for step in &steps { edit(&mut mine, step, false); }

            if random.one_in(3) {
                let locked = random.pick(&["A8:C8", "B8", "A9:C9", "B9", "D8", "A7:C7", "A8:C12", "A1:I2"]);
                put(&mut mine, &format!(r#"{{"type":"protectedRange","sheetId":"s1","put":{{"id":"r4","areas":["{locked}"]}}}}"#));
            }

            let hide = random.pick(&[r#"{"action":"setTableRows","name":"Sales","totals":false}"#, r#"{"action":"setTableRows","name":"Sales","totals":false,"header":false}"#]);
            let edits = match random.below(4) {
                0 => format!("{hide},{}", table_edit(&mut random)),
                1 => format!("{},{hide}", other_edit(&mut random)),
                _ => hide.to_owned(),
            };
            let before = state(&mine);
            let (result, _) = edit(&mut mine, &edits, random.one_in(4));
            let problems: Vec<_> = result.problems.iter().map(|own| format!("{own:?}")).collect();
            let after = state(&mine);
            let undone = mine.undo(&UndoOptions::default());
            let back = state(&mine);
            let redone = mine.redo(&UndoOptions::default());
            let again = state(&mine);
            (result.status == EditStatus::Changed, format!("{steps:#?}\n{edits}\n{:?} {problems:#?}\nBEFORE\n{before}\nAFTER\n{after}\nUNDO {:?} {:?}\n{back}\nREDO {:?} {:?}\n{again}", result.status, undone.status, codes(&undone), redone.status, codes(&redone)))
        }));
        let text = match told {
            Ok((true, text)) => { hidden += 1; text }
            Ok((false, text)) => { refused += 1; text }
            Err(fault) => { panics += 1; fault.downcast_ref::<String>().cloned().unwrap_or_default() }
        };
        if detail > 0 { println!("{text}"); }
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        println!("SEED {seed} {:016x}", hasher.finish());
    }
    let _ = std::panic::take_hook();
    println!("TOTAL changed {hidden} refused {refused} panics {panics}");
}

#[test]
fn zz_table_stories() {
    let number = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (first, count) = (number("SEED", 1), number("STORIES", 300));
    std::panic::set_hook(Box::new(|_| {}));
    let mut counts = [0; 6];
    let mut kinds: std::collections::BTreeMap<String, (usize, String)> = std::collections::BTreeMap::new();
    for seed in first..first + count {
        let told = catch_unwind(AssertUnwindSafe(|| story(seed, &mut counts)));
        let list = match told {
            Ok(list) => list,
            Err(fault) => {
                let text = fault.downcast_ref::<String>().cloned().or_else(|| fault.downcast_ref::<&str>().map(|own| (*own).to_owned()));
                vec![format!("PANIC\nseed {seed}\n{}", text.unwrap_or_default())]
            }
        };
        for one in list {
            let mut lines = one.lines();
            let start: String = lines.next().unwrap().chars().take(60).collect();
            // Known kinds must not hide the others: what was done, and what it was about.
            let now = one.lines().find(|line| line.starts_with(" now ")).unwrap_or("");
            let actions: Vec<_> = now.split("\"action\":\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
            let about = if start == "PANIC" {
                one.lines().find_map(|line| line.split(": ").nth(1)).unwrap_or("").chars().filter(|own| !own.is_ascii_digit()).take(40).collect()
            } else {
                String::new()
            };
            let head = format!("{start} | {} | {about}", actions.join("+"));
            let entry = kinds.entry(head).or_insert_with(|| (0, String::new()));
            entry.0 += 1;
            if entry.1.is_empty() || one.len() < entry.1.len() { entry.1 = one; }
        }
    }
    let _ = std::panic::take_hook();
    println!("edits {} made {} with somebody else {} compared {} undo refused {}", counts[0], counts[1], counts[2], counts[3], counts[4]);
    for (head, (times, example)) in &kinds { println!("=== {times} x {head}\n{example}\n"); }
}
