//! Random edits of names, tables and cells, also undone, redone and by somebody else. After each
//! one, every formula must show what the same formulas show in a second workbook, which gets the
//! document as it is now and has each formula typed again.

use std::collections::BTreeMap;

use sheetwrite_document::{edits_from_json, EditOptions, EditStatus, UndoOptions};

use super::{workbook_of, Workbook};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::tests::support::{shown, test_clock, xorshift};

const NAMES: [&str; 12] = [
    "Rate", "RATE", "Maße", "MASSE", "Total", "total", "Æon", "aeon", "é1x", "e\u{301}1x", "តម្លៃ", "T",
];
const TARGETS: [&str; 13] = [
    r#"{"cells":{"sheetId":"s1","area":"A2:B4"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"B:B"}}"#,
    r#"{"cells":{"sheetId":"s2","area":"A1:A3"}}"#,
    r#"{"cells":{"sheetId":"s1","area":"B3"}}"#,
    r#"{"formula":"=SUM(T[Count])"}"#,
    r#"{"formula":"=Data!A2"}"#,
    r#"{"formula":"=Rate*2"}"#,
    r#"{"formula":"=LET(total,5,total+Rate)"}"#,
    r#"{"formula":"=LAMBDA(x,x+Data!$A$2)"}"#,
    r#"{"formula":"=Other!$A$1+Data!$B$3"}"#,
    r#"{"formula":"=T"}"#,
    r#"{"formula":"=7"}"#,
    r#"{"formula":"=Other!Total+1"}"#,
];
const FORMULAS: [&str; 12] = [
    "=SUM(Rate)", "=Maße+1", "=ROWS(Total)", "=Other!Rate", "=LET(rate,3,rate+Total)", "=SUM(aeon)",
    "=e\u{301}1x", "=តម្លៃ*2", "=Rate(1)", "=SUM(T[Count])", "=ROWS(T)", "=Data!Total",
];

fn start() -> Workbook {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(12, 14);
        assert!(store.set_sheet_name(sheet, id, name));
        for row in 0..6 {
            for column in 0..2 {
                store.set_number(sheet, row, column, (row * 3 + column + 1) as f64, 0);
            }
        }
    }
    let table = r#"[{"type":"table","sheetId":"s1","put":{"id":"t1","name":"T","area":"A1:B4",
        "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}}]"#;
    let answer = store.change_objects(table);
    assert!(!answer.contains("\"code\""), "{answer}");
    for (at, text) in FORMULAS.iter().enumerate() {
        store.set_formula(0, at % 10, 5 + at / 10, text, 0);
        store.set_formula(1, at % 10, 5 + at / 10, text, 0);
    }
    store.recompute_all_sheets();
    workbook_of(store)
}

type Shown = BTreeMap<(u32, usize, usize), (String, String)>;

fn formulas(store: &CellStore) -> Shown {
    let mut found = Shown::new();
    for sheet in 0..2 {
        let cells = &store.sheets[SheetHandle::from_raw(sheet)].cells;
        for row in 0..cells.row_count() {
            for column in 0..cells.n_cols() {
                if let Some(text) = store.formula_source(sheet, row, column) {
                    found.insert((sheet, row, column), (text, shown(store, sheet, row, column)));
                }
            }
        }
    }
    found
}

/// The same document and cells, with every formula typed again.
fn typed_again(store: &CellStore, texts: &Shown) -> Shown {
    let bytes = store.export_memory_state();
    let mut copy = CellStore::read_memory_state(test_clock(), &bytes).expect("a sound transfer");
    for (&(sheet, row, column), (text, _)) in texts {
        copy.set_formula(sheet, row, column, text, 0);
    }
    copy.recompute_all_sheets();
    formulas(&copy)
}

struct Story {
    seed: u32,
    known: Vec<(String, String)>,
}

impl Story {
    fn below(&mut self, limit: usize) -> usize {
        xorshift(&mut self.seed, limit)
    }

    fn one<'t>(&mut self, of: &[&'t str]) -> &'t str {
        of[self.below(of.len())]
    }

    fn scope(&mut self) -> &'static str {
        ["", "", r#""sheetName":"Data","#, r#""sheetName":"Other","#][self.below(4)]
    }

    fn known(&mut self) -> Option<(String, String)> {
        let at = self.below(self.known.len().max(1));
        self.known.get(at).cloned()
    }

    fn edit(&mut self) -> String {
        let (row, count) = (1 + self.below(6), 1 + self.below(2));
        let rows = format!("{row}:{}", row + count - 1);
        let sheet = self.one(&["Data", "Other"]);
        match self.below(16) {
            0..=3 => {
                let (name, target, scope) = (self.one(&NAMES), self.one(&TARGETS), self.scope());
                format!(r#"{{"action":"setObject",{scope}"type":"name","object":{{"name":"{name}","target":{target}}}}}"#)
            }
            4 | 5 => {
                let name = self.one(&NAMES);
                self.of_known("setObject", &format!(r#","object":{{"name":"{name}"}}"#))
            }
            6 => {
                let target = self.one(&TARGETS);
                self.of_known("setObject", &format!(r#","object":{{"target":{target}}}"#))
            }
            7 => self.of_known("removeObject", ""),
            8 | 9 => format!(r#"{{"action":"insertCells","target":"{sheet}!{rows}"}}"#),
            10 | 11 => format!(r#"{{"action":"deleteCells","target":"{sheet}!{rows}"}}"#),
            12 => format!(r#"{{"action":"moveCells","source":"{sheet}!A{row}:B{}","startCell":"Data!C{}"}}"#, row + count, 1 + self.below(5)),
            13 => {
                let name = self.one(&NAMES);
                format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{name}"}}}}"#)
            }
            14 => r#"{"action":"tableToCells","name":"T"}"#.to_owned(),
            _ => format!(r#"{{"action":"writeCells","target":"{sheet}!H{row}","values":[[{{"formula":"{}"}}]]}}"#, self.one(&FORMULAS)),
        }
    }

    fn of_known(&mut self, action: &str, rest: &str) -> String {
        match self.known() {
            Some((scope, id)) => {
                let on = if scope.is_empty() { String::new() } else { format!(r#""sheetName":"{scope}","#) };
                format!(r#"{{"action":"{action}",{on}"type":"name","id":"{id}"{rest}}}"#)
            }
            None => r#"{"action":"insertCells","target":"Data!9:9"}"#.to_owned(),
        }
    }

    /// From the document's own JSON, so that ids made by the engine are known.
    fn learn(&mut self, workbook: &Workbook) {
        use sheetwrite_document::{DocumentObject, ObjectScope, ObjectType, SheetId};
        self.known.clear();
        let scopes = [
            (String::new(), ObjectScope::Workbook),
            ("Data".to_owned(), ObjectScope::Sheet(SheetId::new("s1").unwrap())),
            ("Other".to_owned(), ObjectScope::Sheet(SheetId::new("s2").unwrap())),
        ];
        for (shown_as, scope) in scopes {
            let objects = workbook.store().document().objects();
            for object in objects.iter(&scope, ObjectType::DefinedName) {
                if let DocumentObject::DefinedName(name) = object {
                    self.known.push((shown_as.clone(), name.id.as_str().to_owned()));
                }
            }
        }
    }
}

fn run(stories: u32, steps: usize, checks: bool) -> (BTreeMap<String, u32>, u32) {
    let mut counts = BTreeMap::new();
    let mut wrong = 0;
    for number in 1..=stories {
        let mut story = Story { seed: number.wrapping_mul(0x9E37_79B9) | 1, known: Vec::new() };
        let mut workbook = start();
        let mut told = Vec::new();
        for _ in 0..steps {
            story.learn(&workbook);
            let what = match story.below(10) {
                0 | 1 => {
                    let result = workbook.undo(&UndoOptions::default());
                    format!("undo {:?}", result.status)
                }
                2 => {
                    let result = workbook.redo(&UndoOptions::default());
                    format!("redo {:?}", result.status)
                }
                3 => {
                    // Somebody else's, which no undo of mine takes back.
                    let (name, target) = (story.one(&NAMES), story.one(&TARGETS));
                    let id = story.below(3);
                    let put = format!(
                        r#"[{{"type":"name","put":{{"id":"theirs{id}","name":"{name}","target":{target}}}}}]"#
                    );
                    let answer = workbook.store.change_objects_made_by(&put, sheetwrite_document::MadeBy::Peer);
                    let is_refused = answer.contains("\"refused\"");
                    told.push(put);
                    workbook.store.recompute_all_sheets();
                    format!("theirs {}", if is_refused { "Refused" } else { "Changed" })
                }
                _ => {
                    let edit = story.edit();
                    let edits = match edits_from_json(&format!("[{edit}]")) {
                        Ok(edits) => edits,
                        Err(error) => panic!("{edit}: {error:?}"),
                    };
                    let result = workbook.edit(edits, &EditOptions::default());
                    let action = edit.split('"').nth(3).unwrap_or_default().to_owned();
                    if result.status == EditStatus::Refused {
                        let code = result.problems.first().map(|problem| problem.code);
                        *counts.entry(format!("refused {action} {code:?}")).or_default() += 1;
                    }
                    told.push(edit);
                    format!("{action} {:?}", result.status)
                }
            };
            told.push(what.clone());
            *counts.entry(what).or_default() += 1;
            if !checks {
                continue;
            }

            let mine = formulas(workbook.store());
            let theirs = typed_again(workbook.store(), &mine);
            if mine != theirs {
                wrong += 1;
                if wrong <= 6 {
                    let differs: Vec<_> = mine.iter().filter(|(at, value)| theirs.get(at) != Some(value)).take(3)
                        .map(|(at, value)| format!("{at:?} {value:?}, typed again {:?}", theirs.get(at))).collect();
                    println!("PROBE WRONG story {number} after {} steps\n  {}\n  {}", told.len(), told.join("\n  "), differs.join("\n  "));
                }
                break;
            }
        }
    }
    (counts, wrong)
}

#[test]
fn probe_rename_onto_a_variable() {
    let name = r#"{"action":"setObject","type":"name","object":{"name":"Total","target":{"formula":"=100"}}}"#;
    let rename_name = |id: &str| format!(r#"{{"action":"setObject","type":"name","id":"{id}","object":{{"name":"Rate"}}}}"#);
    let table = |to: &str| format!(r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{{"name":"{to}"}}}}"#);
    for is_table in [false, true] {
        let mut workbook = start();
        let mut edit = |workbook: &mut Workbook, text: &str| {
            let result = workbook.edit(edits_from_json(&format!("[{text}]")).unwrap(), &EditOptions::default());
            println!("PROBE variable | {text} -> {:?} {:?}", result.status, result.problems.first().map(|one| &one.message));
        };
        if is_table {
            edit(&mut workbook, &table("Total"));
        } else {
            edit(&mut workbook, name);
        }
        edit(&mut workbook, r#"{"action":"writeCells","target":"Data!L1","values":[[{"formula":"=LET(rate,3,rate+SUM(Total))"}]]}"#);
        let at = (0, 0, 11);
        println!("PROBE variable | before {:?}", formulas(workbook.store()).get(&at));
        if is_table {
            edit(&mut workbook, &table("Rate"));
        } else {
            let mut story = Story { seed: 1, known: Vec::new() };
            story.learn(&workbook);
            let id = story.known[0].1.clone();
            edit(&mut workbook, &rename_name(&id));
        }
        let mine = formulas(workbook.store());
        println!("PROBE variable | after {:?}, typed again {:?}", mine.get(&at), typed_again(workbook.store(), &mine).get(&at));
    }
}

#[test]
fn probe_names_stay_right() {
    let (counts, wrong) = run(1500, 12, true);
    for (what, count) in counts {
        println!("PROBE count {count:6} {what}");
    }
    println!("PROBE names: {wrong} wrong stories of 1500");
}
