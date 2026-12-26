//! Throwaway: a use of a LET name that is taken for a plain value, although the function can tell a cell from it.
//! Quick: `LET(x,…)`. Long: the same with a range name in front, which rules the slots out. Written: without LET.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use crate::store::CellStore;

fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(24, 14);
    store.set_sheet_name(sheet, "d", "D");
    for row in 0..3 {
        store.set_number(sheet, row, 0, [5.0, 2.0, 7.0][row], 0);
        store.set_number(sheet, row, 2, [10.0, 20.0, 30.0][row], 0);
    }
    // B1 is empty.
    store.set_string(sheet, 1, 1, "7", 0);
    store.set_bool(sheet, 2, 1, true, 0);
    store.set_number(sheet, 3, 1, 3.0, 0);
    store.set_formula(sheet, 4, 1, "=\"\"", 0);
    store.set_string(sheet, 5, 1, "abc", 0);
    store.set_formula(sheet, 6, 1, "=NA()", 0);
    store.set_string(sheet, 7, 1, "2024-05-06", 0);
    store.set_number(sheet, 8, 1, 45000.0, 0);
    store.commit_sources();
    (store, sheet)
}

fn all(formulas: &[String]) -> Vec<String> {
    formulas
        .iter()
        .map(|formula| {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let (mut store, sheet) = store();
                store.set_formula(sheet, 12, 6, formula, 0);
                store.commit_sources();
                let cell = store.get_cell(sheet, 12, 6);
                format!("{}:{}", cell.kind(), cell.string().unwrap_or_else(|| cell.num().to_string()))
            }));
            result.unwrap_or_else(|_| "STOPPED".into())
        })
        .collect()
}

#[test]
fn challenge_reads_of_every_function() {
    let old = take_hook();
    set_hook(Box::new(|_| {}));
    let volatile = ["RAND", "RANDBETWEEN", "RANDARRAY", "NOW", "TODAY", "LET", "LAMBDA"];
    let names: Vec<String> = crate::calc::function_names().into_iter().filter(|name| !volatile.contains(&name.as_str())).collect();
    let cells = ["B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B9"];
    let fillers: [&[&str]; 5] = [&["2"], &["A1:A3"], &["\"a\""], &["A1:A3", "2"], &["2", "A1:A3", "C1:C3"]];
    let forms = ["x", "IF(TRUE,x,1)", "IFERROR(x,1)", "CHOOSE(1,x)", "(x)", "+x", "IF(x=\"\",x,x)"];
    let (mut asked, mut wrong, mut unlike) = (0, 0, 0);
    let mut kinds: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut against: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for name in &names {
        for count in 1..=5 {
            for place in 0..count {
                for filler in fillers {
                    if count == 1 && filler != fillers[0] {
                        continue;
                    }
                    for (number, form) in forms.iter().enumerate() {
                        if number > 0 && (count > 3 || filler.len() > 1) {
                            continue;
                        }
                        let arguments: Vec<&str> = (0..count).map(|at| if at == place { *form } else { filler[at % filler.len()] }).collect();
                        let call = format!("{name}({})", arguments.join(","));
                        for cell in cells {
                            let value = std::env::var("CH_VALUE").unwrap_or_else(|_| "IF(TRUE,@,5)".into()).replace('@', cell);
                            let written = format!("{name}({})", (0..count).map(|at| if at == place { form.replace('x', &value) } else { filler[at % filler.len()].to_owned() }).collect::<Vec<_>>().join(","));
                            let got = all(&[format!("=LET(x,{value},{call})"), format!("=LET(r,A1:A3,x,{value},{call})"), format!("={written}")]);
                            asked += 1;
                            if got[0] != got[1] {
                                wrong += 1;
                                let entry = kinds.entry(format!("{name} {place}")).or_insert_with(|| (0, format!("{call} with x={cell}: quick {} long {} written {}", got[0], got[1], got[2])));
                                entry.0 += 1;
                            }
                            if got[1] != got[2] {
                                unlike += 1;
                                let are_errors = got[1].starts_with("2:#") && got[2].starts_with("2:#");
                                if !are_errors {
                                    println!("VALUE {call} with x={cell}: LET {} written {}", got[1], got[2]);
                                }
                                let entry = against.entry(format!("{name} {place}")).or_insert_with(|| (0, format!("{call} with x={cell}: quick {} long {} written {}", got[0], got[1], got[2])));
                                entry.0 += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    set_hook(old);
    println!("## every function: {} functions, {asked} asked, {wrong} quick unlike long, {unlike} long unlike written", names.len());
    for (kind, (count, example)) in kinds {
        println!("== quick/long {count} x {kind}: {example}");
    }
    for (kind, (count, example)) in against {
        println!("-- long/written {count} x {kind}: {example}");
    }
}

/// A name of the workbook whose formula is a LET that gives a cell.
#[test]
fn challenge_reads_through_a_workbook_name() {
    for value in ["IF(TRUE,D!$B$1,5)", "IF(TRUE,D!$A$2,5)", "XLOOKUP(5,D!$A$1:$A$3,D!$C$1:$C$3)", "CHOOSE(1,D!$A$2)"] {
        for used in ["ISREF(N)", "ROW(N)", "COUNTA(N)", "COUNTBLANK(N)", "SUMIF(N,\">1\")", "MATCH(2,N,0)", "SUM(OFFSET(N,0,0))", "ROWS(N:A3)", "SUM(A1:N)", "ISBLANK(N)", "TYPE(N)", "LAMBDA(v,ISREF(v))(N)", "LET(y,N,ISREF(y))", "N&\"\""] {
            let mut seen = Vec::new();
            for source in [format!("={value}"), format!("=LET(x,{value},x)"), format!("=LET(q,D!$A$1:$A$3,x,{value},x)"), format!("=LET(x,{value},y,x,y)")] {
                let (mut store, sheet) = store();
                assert!(store.set_named_formula("N", -1, &source));
                store.set_formula(sheet, 12, 6, &format!("={used}"), 0);
                store.commit_sources();
                let cell = store.get_cell(sheet, 12, 6);
                seen.push(format!("{}:{}", cell.kind(), cell.string().unwrap_or_else(|| cell.num().to_string())));
            }
            let is_equal = seen.iter().all(|one| *one == seen[0]);
            println!("## name {} {used} of {value}: without LET {}, LET {}, long LET {}, two names {}", if is_equal { "right" } else { "DIFFERS" }, seen[0], seen[1], seen[2], seen[3]);
        }
    }
}
