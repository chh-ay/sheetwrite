//! Names and tables that locks read, changed at random by somebody who may not open the locks.
//! Rows 1 to 10 of A:C are closed while the cell in H says "Done" or shows an error. H is closed
//! itself, so the person can only reach it through names, tables, F1:F4 and the table's cells.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use sheetwrite_document::{edits_from_json, EditOptions, EditStatus, UndoOptions};

use super::{empty, protect, workbook_of, Workbook};
use crate::store::CellStore;
use crate::tests::support::{shown, xorshift};

const CONTROLS: [&str; 10] = [
    "=State",
    "=INDEX(Many,2)",
    "=IF(SUM(T[Count])>6,\"Done\",\"Open\")",
    "=IF(ROWS(T)>2,\"Done\",\"Open\")",
    "=Deep",
    "=Data!State",
    "=IF(COUNTA(Many)>3,\"Done\",\"Open\")",
    "=LET(x,State,x)",
    "=State",
    "=IF(SUM(T[Count])>6,\"Done\",\"Open\")",
];
const TARGETS: [&str; 9] = [
    r#"{"cells":{"sheetId":"s1","area":"F1"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"F2"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"F1:F4"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"F3:F4"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"G9"}}"#,
    r#"{"formula":"=\"Open\""}"#,
    r#"{"formula":"=\"Done\""}"#,
    r#"{"formula":"=Data!$F$2"}"#,
    r#"{"formula":"=State"}"#,
];
const NAMES: [&str; 5] = ["State", "Many", "Deep", "T", "Other"];

fn start(seed: &mut u32) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(14, 20);
    assert!(store.set_sheet_name(sheet, "s1", "Data"));
    for row in 0..4 {
        let text = ["Done", "Open"][xorshift(seed, 2)];
        store.set_string(sheet, row, 5, text, 0);
    }
    for (row, item) in ["Item", "a", "b", "c"].iter().enumerate() {
        store.set_string(sheet, row, 9, item, 0);
    }
    store.set_string(sheet, 0, 10, "Count", 0);
    for row in 1..4 {
        store.set_number(sheet, row, 10, (1 + xorshift(seed, 4)) as f64, 0);
    }
    let objects = format!(
        r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t1","name":"T","area":"J1:K4","columns":[{{"id":"c1","name":"Item"}},{{"id":"c2","name":"Count"}}]}}}},
        {{"type":"name","put":{{"id":"n1","name":"State","target":{}}}}},
        {{"type":"name","put":{{"id":"n2","name":"Many","target":{}}}}},
        {{"type":"name","put":{{"id":"n3","name":"Deep","target":{}}}}}]"#,
        TARGETS[0], TARGETS[2], TARGETS[8]
    );
    let answer = store.change_objects(&objects);
    assert!(!answer.contains("\"code\""), "{answer}");
    for (row, text) in CONTROLS.iter().enumerate() {
        store.set_formula(sheet, row, 7, text, 0);
    }
    store.recompute_all_sheets();
    let mut workbook = workbook_of(store);
    protect(&mut workbook, r#"{"id":"r1","areas":["A1:C8"],"lockedWhen":"=$H1=\"Done\""}"#);
    protect(&mut workbook, r#"{"id":"r2","areas":["A9:C9"],"lockedWhen":"=State=\"Done\""}"#);
    protect(&mut workbook, r#"{"id":"r3","areas":["A10:C10"],"lockedWhen":"=SUM(T[Count])>6"}"#);
    protect(&mut workbook, r#"{"id":"r4","areas":["H1:H10"]}"#);
    workbook
}

fn closed(workbook: &Workbook) -> BTreeSet<usize> {
    let is_closed = |row: &usize| {
        let text = shown(workbook.store(), 0, *row, 7);
        text == "Done" || text.starts_with('#')
    };
    (0..10).filter(is_closed).collect()
}

fn edit(workbook: &mut Workbook, text: &str) -> (EditStatus, String) {
    let edits = edits_from_json(&format!("[{text}]")).unwrap_or_else(|error| panic!("{text}: {error:?}"));
    let result = workbook.edit(edits, &EditOptions::default());
    let why = result.problems.first().map(|one| format!("{:?}", one.code));
    (result.status, why.unwrap_or_default())
}

/// The edit, and whether it changes only names or tables.
fn random_edit(seed: &mut u32) -> (String, bool) {
    let target = TARGETS[xorshift(seed, TARGETS.len())];
    let name = NAMES[xorshift(seed, NAMES.len())];
    let id = ["n1", "n2", "n3"][xorshift(seed, 3)];
    let row = 1 + xorshift(seed, 4);
    let last = 2 + xorshift(seed, 6);
    let is_on = ["true", "false"][xorshift(seed, 2)];
    match xorshift(seed, 15) {
        0..=2 => (format!(r#"{{"action":"setObject","type":"name","id":"{id}","object":{{"target":{target}}}}}"#), true),
        3 => (format!(r#"{{"action":"setObject","type":"name","id":"{id}","object":{{"name":"{name}"}}}}"#), true),
        4 => (format!(r#"{{"action":"setObject","type":"name","object":{{"name":"{name}","target":{target}}}}}"#), true),
        5 => (format!(r#"{{"action":"setObject","sheetName":"Data","type":"name","object":{{"name":"{name}","target":{target}}}}}"#), true),
        6 => (format!(r#"{{"action":"removeObject","type":"name","id":"{id}"}}"#), true),
        7 | 8 => (format!(r#"{{"action":"resizeTable","name":"T","target":"Data!J1:K{last}"}}"#), true),
        9 => (format!(r#"{{"action":"setTableRows","name":"T","totals":{is_on}}}"#), true),
        // A name that a formula has already is the known open point.
        10 => {
            let other = ["T", "Goods"][xorshift(seed, 2)];
            (format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{other}"}}}}"#), true)
        }
        11 => {
            let edits = [
                r#"{"action":"tableToCells","name":"T"}"#,
                r#"{"action":"removeObject","sheetName":"Data","type":"table","id":"t1"}"#,
                r#"{"action":"setTableRows","name":"T","header":false}"#,
            ];
            (edits[xorshift(seed, 3)].to_owned(), true)
        }
        12 | 13 => {
            let state = ["Done", "Open"][xorshift(seed, 2)];
            (format!(r#"{{"action":"writeCells","target":"Data!F{row}","values":[["{state}"]]}}"#), false)
        }
        _ => (format!(r#"{{"action":"writeCells","target":"Data!K{}","values":[[{last}]]}}"#, row + 1), false),
    }
}

#[test]
fn probe_locks_behind_names_stay_closed() {
    let mut counts = BTreeMap::<String, u32>::new();
    let mut wrong = 0;
    for number in 1..=12_000_u32 {
        story(number, None, &mut counts, &mut wrong);
    }
    for (what, count) in counts {
        println!("LOCKS count {count:6} {what}");
    }
    println!("LOCKS {wrong} wrong stories of 12000");
}

/// With `without_locks_at`, the locks go before the undo at this step, and the answer says what
/// that undo then opens beside what its own edit had closed.
fn story(
    number: u32,
    without_locks_at: Option<usize>,
    counts: &mut BTreeMap<String, u32>,
    wrong: &mut u32,
) -> Option<(EditStatus, BTreeSet<usize>)> {
        let mut seed = number.wrapping_mul(0x9E37_79B9) | 1;
        let mut workbook = start(&mut seed);
        let mut told = vec![format!("closed {:?}", closed(&workbook))];
        // Of each edit that can be undone: what it had closed, whether only names or tables
        // changed, what was closed before it, and whether others came since.
        let mut done: Vec<(BTreeSet<usize>, bool, BTreeSet<usize>, bool)> = Vec::new();
        for step in 0..12 {
            let before = closed(&workbook);
            let mut fault = None;
            match xorshift(&mut seed, 10) {
                0..=2 => {
                    if without_locks_at == Some(step) {
                        let own = done.last().map(|one| one.0.clone()).unwrap_or_default();
                        without_locks(&mut workbook);
                        let status = workbook.undo(&UndoOptions::default()).status;
                        let after = closed(&workbook);
                        let opened = before.difference(&after).filter(|row| !own.contains(row));
                        return Some((status, opened.copied().collect()));
                    }
                    let result = workbook.undo(&UndoOptions::default());
                    let after = closed(&workbook);
                    told.push(format!("undo {:?} {:?}", result.status, result.problems.first().map(|one| one.code)));
                    *counts.entry(format!("undo {:?}", result.status)).or_default() += 1;
                    if let Some((own, is_named, earlier, is_beside)) = done.last().cloned() {
                        if result.status == EditStatus::Refused {
                            let (again, opened) = story(number, Some(step), &mut BTreeMap::new(), &mut 0)
                                .expect("the same story has the same undo");
                            let code = result.problems.first().map(|one| one.code);
                            let is_needless = again != EditStatus::Refused && opened.is_empty();
                            let what = format!("refused undo {code:?}: beside others {is_beside}, without the locks {again:?}, needless {is_needless}");
                            *counts.entry(what).or_default() += 1;
                            if !is_needless {
                                break;
                            }
                            fault = Some(format!("the undo was refused, but would open nothing; beside others {is_beside}"));
                        } else if result.status == EditStatus::Changed {
                            done.pop();
                            let opened: BTreeSet<_> = before.difference(&after).copied().collect();
                            if is_named && !opened.is_subset(&own) {
                                fault = Some(format!("the undo opened {opened:?}, its edit had closed {own:?}"));
                            }
                            if !is_beside && after != earlier {
                                fault = Some(format!("after the undo {after:?}, before the edit {earlier:?}"));
                            }
                        }
                    }
                }
                3 => {
                    let target = TARGETS[xorshift(&mut seed, TARGETS.len())];
                    let put = if xorshift(&mut seed, 2) == 0 {
                        format!(r#"[{{"type":"name","put":{{"id":"n1","name":"State","target":{target}}}}}]"#)
                    } else {
                        format!(r#"[{{"type":"name","put":{{"id":"n2","name":"Many","target":{target}}}}}]"#)
                    };
                    let objects: sheetwrite_document::ObjectChanges = sheetwrite_document::from_json(&put).unwrap();
                    let change = sheetwrite_document::DocumentChanges::from(objects);
                    let made = workbook.make_confirmed(vec![sheetwrite_document::Change::Document(change)]);
                    told.push(format!("theirs {put} {}", made.is_ok()));
                    for own in &mut done {
                        own.3 = true;
                    }
                }
                _ => {
                    let (text, is_named) = random_edit(&mut seed);
                    let (status, why) = edit(&mut workbook, &text);
                    let after = closed(&workbook);
                    let action = text.split('"').nth(3).unwrap_or_default().to_owned();
                    *counts.entry(format!("{action} {status:?} {why}")).or_default() += 1;
                    told.push(format!("{text} {status:?} {why}, closed {after:?}"));
                    if status == EditStatus::Changed {
                        let opened: Vec<_> = before.difference(&after).copied().collect();
                        if is_named && !opened.is_empty() {
                            fault = Some(format!("the edit opened {opened:?}"));
                        }
                        let own = after.difference(&before).copied().collect();
                        done.push((own, is_named, before.clone(), false));
                    } else if after != before {
                        fault = Some("a refused edit changed the locks".to_owned());
                    }
                }
            }
            if let Some(what) = fault {
                *wrong += 1;
                if *wrong <= 12 {
                    println!("LOCKS WRONG story {number}: {what}\n  {}", told.join("\n  "));
                }
                break;
            }
        }

        // The locks themselves say the same as the cells in H. Rows 9 and 10 name more than cells.
        let expected = closed(&workbook);
        let has_locks = workbook.store().sheet_objects(0, "protectedRange").is_some_and(|all| all.contains("r1"));
        for row in 0..if has_locks { 8 } else { 0 } {
            let text = format!(r#"{{"action":"writeCells","target":"Data!A{}","values":[[7]]}}"#, row + 1);
            let (status, why) = edit(&mut workbook, &text);
            let is_closed = status == EditStatus::Refused;
            if is_closed != expected.contains(&row) {
                let says = shown(workbook.store(), 0, row, 7);
                *counts.entry(format!("MISMATCH row {} H says {says}, write {status:?} {why}", row + 1)).or_default() += 1;
            }
        }
        None
}

fn without_locks(workbook: &mut Workbook) {
    let removed = ["r1", "r2", "r3", "r4"]
        .map(|id| format!(r#"{{"type":"protectedRange","sheetId":"s1","remove":"{id}"}}"#));
    let changes = format!("[{}]", removed.join(","));
    let objects: sheetwrite_document::ObjectChanges = sheetwrite_document::from_json(&changes).unwrap();
    let change = sheetwrite_document::DocumentChanges::from(objects);
    workbook.make_confirmed(vec![sheetwrite_document::Change::Document(change)]).unwrap();
}

/// Story 1456: the table with totals gets a row more, and its undo is refused.
#[test]
fn probe_the_undo_of_a_larger_table() {
    for numbers in [[1, 1, 1], [1, 1, 3], [2, 2, 2], [4, 4, 4]] {
        let mut seed = 7;
        let mut workbook = start(&mut seed);
        for (row, number) in (1..).zip(numbers) {
            workbook.store.set_number(0, row, 10, f64::from(number), 0);
        }
        workbook.store.recompute_all_sheets();
        println!("LOCKS larger {numbers:?}: closed {:?}", closed(&workbook));
        for text in [
            r#"{"action":"setTableRows","name":"T","totals":true}"#,
            r#"{"action":"writeCells","target":"Data!K5","values":[[5]]}"#,
            r#"{"action":"resizeTable","name":"T","target":"Data!J1:K6"}"#,
        ] {
            let answer = edit(&mut workbook, text);
            let column: Vec<_> = (0..7).map(|row| shown(workbook.store(), 0, row, 10)).collect();
            println!("LOCKS larger   {text} {answer:?}, closed {:?}, K {column:?}", closed(&workbook));
        }
        let undone = workbook.undo(&UndoOptions::default());
        println!("LOCKS larger   undo {:?} {:?}", undone.status, undone.problems);
        if undone.status == EditStatus::Refused {
            let twice = workbook.undo(&UndoOptions::default());
            println!("LOCKS larger   again, with the locks: {:?}", twice.status);
            without_locks(&mut workbook);
            let again = workbook.undo(&UndoOptions::default()).status;
            let column: Vec<_> = (0..7).map(|row| shown(workbook.store(), 0, row, 10)).collect();
            println!("LOCKS larger   without the locks: undo {again:?}, closed {:?}, K {column:?}", closed(&workbook));
        }
    }
}

#[test]
fn probe_time_of_a_named_edit_beside_many_locks() {
    for rows in [5_000_usize, 10_000, 20_000] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(12, rows + 10);
        assert!(store.set_sheet_name(sheet, "s1", "Data"));
        for row in 0..rows {
            store.set_string(sheet, row, 7, if row % 2 == 0 { "Done" } else { "Open" }, 0);
        }
        store.set_string(sheet, 0, 9, "Item", 0);
        store.set_string(sheet, 1, 9, "a", 0);
        let objects = format!(
            r#"[{{"type":"table","sheetId":"s1","put":{{"id":"t1","name":"T","area":"J1:J2","columns":[{{"id":"c1","name":"Item"}}]}}}},{{"type":"name","put":{{"id":"n1","name":"State","target":{}}}}}]"#,
            TARGETS[0]
        );
        let answer = store.change_objects(&objects);
        assert!(!answer.contains("\"code\""), "{answer}");
        let mut workbook = workbook_of(store);
        protect(&mut workbook, &format!(r#"{{"id":"r1","areas":["A1:C{rows}"],"lockedWhen":"=$H1=\"Done\""}}"#));
        let mut times = Vec::new();
        for text in [
            r#"{"action":"writeCells","target":"Data!F1","values":[[1]]}"#.to_owned(),
            format!(r#"{{"action":"setObject","type":"name","id":"n1","object":{{"target":{}}}}}"#, TARGETS[1]),
            r#"{"action":"resizeTable","name":"T","target":"Data!J1:J4"}"#.to_owned(),
            r#"{"action":"writeCells","target":"Data!J1","values":[["Thing"]]}"#.to_owned(),
        ] {
            let begun = Instant::now();
            let (status, _) = edit(&mut workbook, &text);
            times.push(format!("{} {status:?} {:?}", text.split('"').nth(3).unwrap(), begun.elapsed()));
        }
        let begun = Instant::now();
        let status = workbook.undo(&UndoOptions::default()).status;
        times.push(format!("undo {status:?} {:?}", begun.elapsed()));
        println!("LOCKS time {rows} rows: {}", times.join(", "));
    }
}

/// The formula of a name and a lock that read a table called like a variable of theirs.
#[test]
fn probe_variables_in_names_and_locks() {
    let mut workbook = empty();
    for (row, number) in [20.0, 25.0].into_iter().enumerate() {
        workbook.store.set_number(0, row + 1, 1, number, 0);
    }
    workbook.store.set_string(0, 0, 1, "Count", 0);
    let objects = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"Total","area":"B1:B3","columns":[{"id":"c1","name":"Count"}]}},
        {"type":"name","put":{"id":"n1","name":"Calc","target":{"formula":"=LET(rate,3,rate+SUM(Total))"}}}]"#;
    let answer = workbook.store.change_objects(objects);
    assert!(!answer.contains("\"code\""), "{answer}");
    workbook.store.set_formula(0, 0, 2, "=Calc", 0);
    workbook.store.recompute_all_sheets();
    protect(&mut workbook, r#"{"id":"r1","areas":["A1"],"lockedWhen":"=LET(rate,3,rate+SUM(Total))=48"}"#);
    let told = |workbook: &mut Workbook, when: &str| {
        let value = shown(workbook.store(), 0, 0, 2);
        let objects = workbook.store().document().objects();
        let mut texts = Vec::new();
        for object_type in [sheetwrite_document::ObjectType::DefinedName] {
            for object in objects.iter(&sheetwrite_document::ObjectScope::Workbook, object_type) {
                texts.push(format!("{object:?}"));
            }
        }
        let locks = workbook.store().sheet_objects(0, "protectedRange").unwrap_or_default();
        let (status, _) = edit(workbook, r#"{"action":"writeCells","target":"Data!A1","values":[[1]]}"#);
        println!("LOCKS variable | {when}: =Calc shows {value}, write to A1 {status:?}, {locks}, {texts:?}");
    };
    told(&mut workbook, "before");
    let renamed = edit(&mut workbook, r#"{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Rate"}}"#);
    println!("LOCKS variable | renamed {renamed:?}");
    told(&mut workbook, "after");
    workbook.undo(&UndoOptions::default());
    told(&mut workbook, "undone");
}
