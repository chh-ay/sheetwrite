//! Throwaway: every function with one cell that XLOOKUP found in a calculated list. Two commits write the same lines.

use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use crate::store::CellStore;

fn shown(formula: &str) -> String {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(14, 24);
        store.set_sheet_name(sheet, "d", "D");
        for row in 0..3 {
            store.set_number(sheet, row, 0, [1.0, 2.0, 3.0][row], 0);
            store.set_number(sheet, row, 2, [10.0, 20.0, 30.0][row], 0);
            store.set_string(sheet, row, 3, ["6", "7", "8"][row], 0);
        }
        store.set_formula(sheet, 12, 6, formula, 0);
        store.commit_sources();
        let mut all = Vec::new();
        for row in 12..18 {
            for column in 6..9 {
                let cell = store.get_cell(sheet, row, column);
                if cell.kind() != 0 {
                    all.push(format!("{}:{}:{}", cell.kind(), cell.num(), cell.string().unwrap_or_default()));
                }
            }
        }
        all.join(" ")
    }));
    result.unwrap_or_else(|_| "STOPPED".into())
}

#[test]
fn challenge_asked_in_excel() {
    for (number, formula, excel) in [
        (101, "=IFERROR(\"7\",A1:A3)", "?"),
        (102, "=IFERROR(D2,A1:A3)", "?"),
        (103, "=IFNA(5,A1:A3)", "?"),
        (104, "=SWITCH(7,2,A1:A3,2)", "?"),
        (105, "=IFERROR(XLOOKUP(2,A1:A3,D1:D3),A1:A3)", "?"),
        (106, "=IFERROR(NA(),A1:A3)", "?"),
        (107, "=IFERROR(XLOOKUP(9,A1:A3,D1:D3),A1:A3)", "?"),
        (108, "=IFERROR(XLOOKUP(9,A1:A3*1,D1:D3),A1:A3)", "?"),
        (109, "=ROWS(ABS(XLOOKUP(2,A1:A3*1,C1:C3)))", "?"),
        (110, "=SUM(ABS(XLOOKUP(2,A1:A3*1,C1:C3))+A1:A3)", "?"),
        (111, "=SUM(XLOOKUP(2,A1:A3*1,D1:D3)&\"\")", "?"),
        (112, "=SUM(D2&\"\")", "?"),
        (1, "=SUM(XLOOKUP(2,A1:A3,D1:D3&\"\"))", "7"),
        (2, "=COUNT(XLOOKUP(2,A1:A3,D1:D3&\"\"))", "1"),
        (3, "=SUM(XLOOKUP(2,A1:A3,{\"6\";\"7\";\"8\"}))", "7"),
        (4, "=SUM(XLOOKUP(2,A1:A3,A1:A3=2))", "1"),
        (5, "=SUM(XLOOKUP(2,A1:A3,IF(A1:A3=2,\"x\",1)))", "#VALUE!"),
        (6, "=AVERAGE(2,XLOOKUP(2,A1:A3,IF(A1:A3=2,\"\",1)))", "#VALUE!"),
        (7, "=SUM(XLOOKUP(9,A1:A3,C1:C3*1,\"7\"))", "7"),
        (8, "=SUM(XLOOKUP(2,FILTER(A1:A3,A1:A3>1),FILTER(D1:D3,A1:A3>1)))", "7"),
        (9, "=SUM(XLOOKUP({2},A1:A3,D1:D3&\"\"))", "0"),
        (10, "=SUM(XLOOKUP(2,A1:A3,D1:D3))", "0"),
        (11, "=SUM(INDEX(D1:D3&\"\",2))", "0"),
        (12, "=MUNIT(XLOOKUP(2,A1:A3,D1:D3&\"\"))", "7 by 7 unit matrix"),
        (13, "=SEQUENCE(XLOOKUP(2,A1:A3,A1:A3*1))", "1, 2"),
        (14, "=SMALL(XLOOKUP(2,A1:A3,IF(A1:A3=2,\"\",1)),1)", "#VALUE!"),
        (15, "=GROUPBY(A1:A3,A1:A3,LAMBDA(v,SUM(XLOOKUP(2,v,v&\"\",0))))", "1 0, 2 2, 3 0, Total 2"),
    ] {
        println!("## {number} Excel {excel} | here {} | {formula}", shown(formula));
    }
}

#[test]
fn challenge_found_cells() {
    let old = take_hook();
    set_hook(Box::new(|_| {}));
    let skipped = ["RAND", "RANDBETWEEN", "RANDARRAY", "NOW", "TODAY", "LET", "LAMBDA"];
    let names: Vec<String> = crate::calc::function_names().into_iter().filter(|name| !skipped.contains(&name.as_str())).collect();
    let found = [
        "XLOOKUP(2,A1:A3,D1:D3&\"\")", "XLOOKUP(2,A1:A3,A1:A3=2)", "XLOOKUP(2,A1:A3,IF(A1:A3=2,\"\",1))", "XLOOKUP(2,A1:A3,IF(A1:A3=2,B1:B3,1))", "XLOOKUP(2,A1:A3*1,D1:D3)", "XLOOKUP(9,A1:A3,C1:C3*1,\"7\")",
        "XLOOKUP(9,A1:A3,C1:C3*1,B1)", "XLOOKUP(9,A1:A3,C1:C3*1,TRUE)", "XLOOKUP(2,FILTER(A1:A3,A1:A3>1),FILTER(D1:D3,A1:A3>1))", "XLOOKUP({2},A1:A3,D1:D3&\"\")", "XLOOKUP(2,A1:A3,C1:C3*1)",
        "XLOOKUP(2,FILTER(A1:A3,A1:A3>1),FILTER(C1:C3,A1:A3>1))",
    ];
    let fillers: [&[&str]; 5] = [&["2"], &["A1:A3"], &["\"a\""], &["A1:A3", "2"], &["2", "A1:A3", "C1:C3"]];
    for value in found {
        for name in &names {
            for count in 1..=4 {
                for place in 0..count {
                    for filler in fillers {
                        if count == 1 && filler != fillers[0] {
                            continue;
                        }
                        let arguments: Vec<&str> = (0..count).map(|at| if at == place { value } else { filler[at % filler.len()] }).collect();
                        let formula = format!("={name}({})", arguments.join(","));
                        println!("%%\t{formula}\t{}", shown(&formula));
                    }
                }
            }
        }
        for body in ["LAMBDA(v,SUM(v))(@)", "SUM(@,1)", "@&\"\"", "@+1", "LET(x,@,SUM(x))", "LET(x,@,ROWS(x))", "SUM(@:A3)", "ISREF(@)", "SUM((@,A1))", "@", "MAP(@,LAMBDA(v,v))", "IF(@,1,2)", "SUM(IF(TRUE,@,1))", "SUM(CHOOSE({1,2},@,1))"] {
            let formula = format!("={}", body.replace('@', value));
            println!("%%\t{formula}\t{}", shown(&formula));
        }
    }
    set_hook(old);
}
