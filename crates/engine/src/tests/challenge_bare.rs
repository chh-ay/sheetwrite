//! Throwaway: a LET name used bare, before and after a use as an argument or an array.

use crate::store::CellStore;

fn shown(formula: &str) -> String {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 14);
    store.set_sheet_name(sheet, "d", "D");
    for row in 0..3 {
        store.set_number(sheet, row, 0, [5.0, 2.0, 7.0][row], 0);
        store.set_number(sheet, row, 2, [10.0, 20.0, 30.0][row], 0);
    }
    store.set_formula(sheet, 6, 6, formula, 0);
    store.commit_sources();
    let cell = store.get_cell(sheet, 6, 6);
    cell.string().unwrap_or_else(|| cell.num().to_string())
}

#[test]
fn challenge_bare_names() {
    let given = [
        "RAND()", "RAND()+1", "RANDBETWEEN(1,1000000000)", "ROUND(RAND(),9)", "IF(TRUE,RAND(),5)", "MAX(RAND(),0)", "IF(TRUE,RAND(),A1:A3)", "IF(TRUE,RAND(),A1)",
        "INDEX(RANDARRAY(3),2)", "@RANDARRAY(3)", "SUM(RANDARRAY(3))", "LET(q,RAND(),q)", "LAMBDA(z,RAND())(1)", "IFERROR(RAND(),1)", "XLOOKUP(5,A1:A3,RANDARRAY(3))",
    ];
    // In front: nothing, and what keeps a LET from the path for plain values.
    let fronts = ["", "r,A1:A3,", "r,A1,", "f,LAMBDA(q,q),", "r,SEQUENCE(3),", "r,OFFSET(A1,0,0),"];
    let uses = [
        "x", "(x*1)", "N(x)", "ROUND(x,12)", "IF(TRUE,x,1)", "SUM(x)", "MAX(x)", "SUM(x+0)", "SUM(x*{1,0})", "SUMPRODUCT(x)", "AVERAGE(x)", "INDEX(x,1)", "SUM(IF(TRUE,x,1))", "IFERROR(x,1)",
        "SUM(x,0)", "ABS(x)", "LET(y,x,y)", "LET(y,x,SUM(y))", "SUM(VSTACK(x,0))", "LAMBDA(v,v)(x)", "LAMBDA(v,SUM(v))(x)", "SUM(MAP(x,LAMBDA(v,v)))",
    ];
    let (mut asked, mut wrong) = (0, 0);
    for front in fronts {
        for value in given {
            let mut bad = Vec::new();
            for first in uses {
                for second in uses {
                    asked += 1;
                    let result = shown(&format!("=LET({front}x,{value},ROUND({first}-{second},9))"));
                    if result != "0" {
                        wrong += 1;
                        bad.push(format!("{first}-{second}={result}"));
                    }
                }
            }
            if !bad.is_empty() {
                println!("== LET({front}x,{value},…): {} of 484, such as {}", bad.len(), bad[..bad.len().min(6)].join("  "));
            }
        }
    }
    println!("## bare: {asked} asked, {wrong} not 0");
    for formula in [
        "=LET(data,A1:A3,x,RAND(),x-SUM(x))", "=LET(data,A1:A3,x,RAND(),SUM(x)-x)", "=LET(x,RAND(),x-SUM(x))", "=LET(x,IF(TRUE,A2,5),ISREF(x))", "=LET(x,IF(TRUE,A2,5),MATCH(2,x,0))",
        "=LET(x,IF(A1>1,A2,A3),COUNTBLANK(x))", "=LET(x,IF(A1>1,A2,A3),SUMIF(x,\">1\"))", "=LET(x,IF(A1>1,A2,A3),ROW(x))", "=LET(x,IF(A1>1,B1,B2),COUNTA(x))", "=LET(x,XLOOKUP(5,A1:A3,C1:C3),ROW(x))",
        "=LET(x,IF(TRUE,(A1:A2,C1:C2),1),SUM(x))", "=SUM(IF(TRUE,(A1:A2,C1:C2),1))",
    ] {
        println!("## one {formula} -> {}", shown(formula));
    }
}
