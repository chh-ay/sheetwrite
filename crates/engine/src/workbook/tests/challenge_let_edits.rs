//! Throwaway: a LET name stands for cells that edits switch. After each edit, the formula with the
//! name has to show what the written-out form shows, and what a new workbook shows.

use std::collections::BTreeMap;

use super::{make, workbook_of};
use crate::store::CellStore;
use crate::workbook::Workbook;

const GIVEN: [&str; 17] = [
    "IF(E1>0,B1,B2)",
    "IFS(E1>0,B1,TRUE,C2)",
    "SWITCH(E1,1,B1,2,C1,B3)",
    "CHOOSE(E2,A1,B2,C3)",
    "XLOOKUP(E2,A1:A3,B1:B3)",
    "XLOOKUP(E2,A1:A3,B1:C3)",
    "INDEX(B1:B3,E2)",
    "INDEX(A1:C3,E2,2)",
    "OFFSET(B1,E1,0)",
    "INDIRECT(\"B\"&E2)",
    "IF(E1>0,A1:A3,B2)",
    "IF(E1>0,D1#,B1)",
    "IF(E1>0,SEQUENCE(E2),A1)",
    "IF(E1>0,IF(E2>1,B1,C1),A2)",
    "IFERROR(B1,C1)",
    "IF(E1>0,B1:B3,C1:C3)",
    "IF(E1>0,A1+1,B1)",
];

/// `@` is the name, or what it stands for.
const USES: [&str; 34] = [
    "SUM(@)",
    "COUNTA(@)",
    "COUNTBLANK(@)",
    "ROWS(@)",
    "ROW(@)",
    "ISREF(@)",
    "SUM(@)+COUNTA(@)",
    "COUNTA(@)+SUM(@)",
    "SUM(@+0)+COUNTA(@)",
    "SUMIF(@,\">1\")",
    "MATCH(2,@,0)",
    "TEXTJOIN(\",\",FALSE,@)",
    "INDEX(@,1)",
    "SUM(IF(TRUE,@,1))",
    "SUBTOTAL(103,@)",
    "SUM(OFFSET(@,0,0))",
    "ISBLANK(INDEX(@,1))",
    "SUMPRODUCT(--(@=\"\"))",
    "AVERAGEA(@)",
    "LAMBDA(v,COUNTA(v)+ROWS(v))(@)",
    "COUNTA(@)+LAMBDA(v,COUNTA(@)+v)(1)",
    "SUM(MAP(SEQUENCE(2),LAMBDA(n,COUNTA(@)*n)))+COUNTA(@)",
    "SUM(@)+SUM(MAP(SEQUENCE(2),LAMBDA(n,SUM(@)*n)))",
    "REDUCE(0,SEQUENCE(3),LAMBDA(a,n,a+ROWS(@)+n))",
    "LET(f,LAMBDA(n,COUNTA(@)+n),f(1)+f(2)+SUM(@))",
    "LET(f,LAMBDA(me,n,IF(n<1,COUNTA(@),me(me,n-1)+SUM(@))),f(f,3))",
    "LAMBDA(x,SUM(x))(5)+COUNTA(@)",
    "LET(y,@,COUNTA(y)+ISREF(y))",
    "LET(y,@,z,y,COUNTA(z)+SUM(y))",
    "LET(y,IF(E2>1,@,A1),COUNTA(y)+COUNTA(@))",
    "LET(y,@,LET(z,IF(E1>0,y,A3),COUNTA(z)+ROWS(y)))",
    "IF(E2>1,COUNTA(@),SUM(@))",
    "ROWS(VSTACK(@,1))+COUNTA(@)",
    "AGGREGATE(3,6,@)",
];

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

fn shown(workbook: &Workbook, row: usize, column: usize) -> String {
    let cell = workbook.store().get_cell(0, row, column);
    let number = if cell.num() == 0.0 { 0.0 } else { cell.num() };
    format!("{}/{number}/{}", cell.kind(), cell.string().unwrap_or_default())
}

fn write(workbook: &mut Workbook, cell: &str, content: &str) {
    make_if_new(workbook, &format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":[[{content}]]}}"#));
}

fn make_if_new(workbook: &mut Workbook, edit: &str) {
    let edits = sheetwrite_document::edits_from_json(&format!("[{edit}]")).unwrap();
    _ = workbook.edit(edits, &sheetwrite_document::EditOptions::default());
}

fn formula(text: &str) -> String {
    format!(r#"{{"formula":"={}"}}"#, text.replace('"', "\\\""))
}

/// The inputs by cell, and the pairs of formulas from row 6 on.
fn built(inputs: &BTreeMap<&'static str, String>, pairs: &[(String, String)]) -> Workbook {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(40, 30);
    store.set_sheet_name(sheet, "s1", "Data");
    let mut workbook = workbook_of(store);
    for (cell, content) in inputs {
        write(&mut workbook, cell, content);
    }
    for (at, (named, written)) in pairs.iter().enumerate() {
        write(&mut workbook, &format!("F{}", at * 2 + 8), &formula(named));
        write(&mut workbook, &format!("H{}", at * 2 + 8), &formula(written));
    }
    workbook
}

#[test]
fn challenge_let_edits() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (from, count) = (read("CH_FROM", 1), read("CH_COUNT", 1500));
    let (mut asked, mut unlike_written, mut unlike_new) = (0, 0, 0);
    let mut written_kinds: BTreeMap<String, (u32, String)> = BTreeMap::new();
    let mut new_kinds: BTreeMap<String, (u32, String)> = BTreeMap::new();
    for seed in from..from + count {
        let mut r = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next(7);
        }
        let mut inputs: BTreeMap<&'static str, String> = BTreeMap::new();
        for (cell, content) in [("A1", "1"), ("A2", "2"), ("A3", "3"), ("B2", "\"text\""), ("B3", "4"), ("E1", "1"), ("E2", "2")] {
            inputs.insert(cell, content.to_owned());
        }
        inputs.insert("C1", formula("A1*2"));
        inputs.insert("C2", formula("IF(E2>2,\"\",A2)"));
        inputs.insert("C3", formula("SUM(B1:B3)"));
        inputs.insert("D1", formula("SEQUENCE(E2)"));
        let pairs: Vec<(String, String, String)> = (0..8)
            .map(|_| {
                let (given, used) = (GIVEN[r.next(GIVEN.len())], USES[r.next(USES.len())]);
                (format!("LET(x,{given},{})", used.replace('@', "x")), used.replace('@', given), format!("{given} | {used}"))
            })
            .collect();
        let texts: Vec<(String, String)> = pairs.iter().map(|(named, written, _)| (named.clone(), written.clone())).collect();
        let mut workbook = built(&inputs, &texts);
        for step in 0..14 {
            let cells = ["A1", "A2", "A3", "B1", "B2", "B3", "E1", "E2", "E1", "E2", "C1", "B1"];
            let cell = cells[r.next(cells.len())];
            let content = match cell {
                "E1" => ["0", "1", "2"][r.next(3)].to_owned(),
                "E2" => ["1", "2", "3"][r.next(3)].to_owned(),
                _ => match r.next(8) {
                    0 | 1 => "null".to_owned(),
                    2 => "\"word\"".to_owned(),
                    3 => formula("NA()"),
                    4 => formula("E2+1"),
                    5 => formula("\"\""),
                    _ => r.next(6).to_string(),
                },
            };
            write(&mut workbook, cell, &content);
            inputs.insert(cell, content.clone());
            let fresh = built(&inputs, &texts);
            for (at, (_, _, kind)) in pairs.iter().enumerate() {
                asked += 1;
                let row = at * 2 + 7;
                let (named, written) = (shown(&workbook, row, 5), shown(&workbook, row, 7));
                let (named_new, written_new) = (shown(&fresh, row, 5), shown(&fresh, row, 7));
                if named != named_new || written != written_new {
                    unlike_new += 1;
                    let entry = new_kinds.entry(kind.clone()).or_insert_with(|| (0, format!("seed {seed} step {step} {cell}={content}: named {named} new {named_new}, written {written} new {written_new}")));
                    entry.0 += 1;
                }
                if named_new != written_new {
                    unlike_written += 1;
                    let entry = written_kinds.entry(kind.clone()).or_insert_with(|| (0, format!("seed {seed} step {step}: named {named_new} written {written_new} with {inputs:?}")));
                    entry.0 += 1;
                }
            }
        }
    }
    println!("## let edits: {asked} asked, {unlike_new} unlike a new workbook, {unlike_written} name unlike written");
    for (kind, (times, example)) in new_kinds {
        println!("== OLD VALUE {times} x {kind}: {example}");
    }
    for (kind, (times, example)) in written_kinds {
        println!("-- NAME/WRITTEN {times} x {kind}: {example}");
    }
}

#[test]
fn challenge_let_letters() {
    for text in ["LET(größe,5,größe*2)", "LET(Größe,IF(E1>0,B1,B2),COUNTA(größe))", "LET(Xa,IF(E1>0,B1,B2),COUNTA(xA))", "LET(x,IF(E1>0,B1,B2),COUNTA(X))", "LET(_a.b,IF(E1>0,B1,B2),ROW(_A.B))", "LET(項目,3,項目+1)"] {
        let inputs: BTreeMap<&'static str, String> = [("E1", "1".to_owned()), ("B2", "4".to_owned())].into_iter().collect();
        let workbook = built(&inputs, &[(text.to_owned(), "1".to_owned())]);
        println!("## letters {text}: {}", shown(&workbook, 7, 5));
    }
    let _ = make;
}
