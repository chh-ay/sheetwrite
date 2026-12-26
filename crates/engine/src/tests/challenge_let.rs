//! Throwaway: what a use of a LET name gives doesn't hang on the uses before it.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use crate::store::CellStore;

const GIVEN: [&str; 33] = [
    "5", "\"7\"", "TRUE", "A1", "B5", "A1:A3", "A1:C3", "IF(TRUE,A1:A3,5)", "IF(TRUE,5,A1:A3)", "IF(TRUE,\"7\",A1:A3)", "IF(TRUE,TRUE,A1)", "IF(TRUE,B5,A1:A3)", "IF(TRUE,A2,5)",
    "CHOOSE(2,A1,A2:A3)", "OFFSET(A1,0,0,3,1)", "OFFSET(A1,1,0)", "INDIRECT(\"A1:A3\")", "(A1:A2,C1:C2)", "IF(TRUE,(A1:A2,C1:C2),1)", "INDEX(A1:C3,0,1)", "INDEX(A1:C3,2,1)",
    "IF(TRUE,{1,2,3},A1)", "XLOOKUP(5,A1:A3,C1:C3)", "NA()", "IF(TRUE,NA(),A1:A3)", "IF({1;0},A1:A2,C1:C2)", "SWITCH(1,1,A1:A3,5)", "IFERROR(A1:A3,0)", "A1:A3*1", "IF(E1=\"\",A1:A3,5)",
    "LAMBDA(z,IF(TRUE,z,A1))(A1:A3)", "LET(q,A1:A3,IF(TRUE,q,1))", "D1#",
];
const USES: [&str; 31] = [
    "SUM(x)", "COUNT(x)", "COUNTA(x)", "SUM(x+0)", "ROWS(x)", "COLUMNS(x)", "TYPE(x)", "SUM(ROW(x))", "ISREF(x)", "SUM(N(x))", "MAX(x,0)", "TEXTJOIN(\",\",FALSE,x)", "SUMPRODUCT(x)",
    "INDEX(x,1)", "SUM(MAP(x,LAMBDA(v,N(v))))", "COUNTBLANK(x)", "SUM(OFFSET(x,0,0))", "AREAS(x)", "SUM(IF(x=5,1,2))", "CONCAT(x&\"!\")", "LAMBDA(v,SUM(v))(x)", "LAMBDA(v,ROWS(v))(x)",
    "LET(y,x,SUM(y))", "SUMIF(x,\">1\")", "SUM(--ISBLANK(x))", "LARGE(x,1)", "IFERROR(MATCH(2,x,0),\"none\")", "SUM(IF(TRUE,x,1))", "AND(x)", "SUM(x,x)", "ROWS(VSTACK(x,1))",
];

fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 14);
    store.set_sheet_name(sheet, "d", "D");
    for row in 0..3 {
        store.set_number(sheet, row, 0, [5.0, 2.0, 7.0][row], 0);
        store.set_number(sheet, row, 2, [10.0, 20.0, 30.0][row], 0);
    }
    store.set_string(sheet, 1, 1, "text", 0);
    store.set_formula(sheet, 0, 3, "=SEQUENCE(3)+1", 0);
    (store, sheet)
}

fn shown(formula: &str) -> String {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let (mut store, sheet) = store();
        store.set_formula(sheet, 6, 6, formula, 0);
        store.commit_sources();
        let cell = store.get_cell(sheet, 6, 6);
        cell.string().unwrap_or_else(|| cell.num().to_string())
    }));
    result.unwrap_or_else(|_| "STOPPED".into())
}

fn told(used: &str) -> String {
    format!("IFERROR({used}&\"\",\"error \"&ERROR.TYPE({used}))")
}

#[test]
fn challenge_uses_of_a_name_stand_alone() {
    let old = take_hook();
    set_hook(Box::new(|_| {}));
    let (mut asked, mut wrong) = (0, 0);
    let mut kinds: BTreeMap<(String, String), usize> = BTreeMap::new();
    for given in GIVEN {
        let alone: Vec<String> = USES.iter().map(|used| shown(&format!("=LET(x,{given},{used}&\"\")"))).collect();
        for (used, text) in USES.iter().zip(&alone) {
            let inline = shown(&format!("={}&\"\"", used.replace("(x", &format!("({given}")).replace(",x", &format!(",{given}"))));
            if *text != inline {
                println!("%%\talone\t{given}\t{used}\t{text}\t{inline}");
            }
        }
        for (first, first_text) in USES.iter().zip(&alone) {
            for (second, second_text) in USES.iter().zip(&alone) {
                asked += 1;
                let both = shown(&format!("=LET(x,{given},IFERROR({first}&\"\",\"E\")&\" | \"&IFERROR({second}&\"\",\"E\"))"));
                let clean = |text: &str| if text.starts_with('#') { "E".to_owned() } else { text.to_owned() };
                let expected = format!("{} | {}", clean(first_text), clean(second_text));
                if both != expected {
                    wrong += 1;
                    let count = kinds.entry((given.to_owned(), format!("{first} then"))).or_default();
                    *count += 1;
                    if *count <= 2 {
                        println!("== LET(x,{given},…) {first} then {second}: {both}, alone {expected}");
                    }
                }
            }
        }
    }
    set_hook(old);
    println!("## uses: {asked} pairs, {wrong} differ from the uses alone");
}

/// Every use of a random name shows one number, and every call of a LAMBDA draws a new one.
#[test]
fn challenge_random_names() {
    const R: &str = "RANDBETWEEN(1,1000000000)";
    let given: Vec<String> = [
        "@", "IF(TRUE,@,A1:A3)", "IF(TRUE,@,A1)", "CHOOSE(1,@,A1:A3)", "SWITCH(1,1,@,A1:A3)", "IFS(TRUE,@,TRUE,A1:A3)", "IFERROR(@,A1:A3)", "IF(@>0,@,A1:A3)", "LET(q,@,IF(TRUE,q,A1:A3))",
        "IF(TRUE,IF(TRUE,@,A1),A1:A3)", "LAMBDA(z,IF(TRUE,@,z))(A1:A3)", "IF(TRUE,LET(p,A1:A3,@),A1)", "IF(TRUE,@+{0;0},A1)", "IF(TRUE,RANDARRAY(2,1,1,9999999,TRUE),A1:A3)", "INDEX(RANDARRAY(3),2)", "IF(FALSE,A1:A3,@)",
        "XLOOKUP(5,A1:A3,RANDARRAY(3))", "IF({1;1},@,A1)", "IF(TRUE,@,(A1:A2,C1:C2))", "IF(TRUE,@,OFFSET(A1,0,0,2))", "MAX(IF(TRUE,@,A1:A3))",
    ]
    .iter()
    .map(|text| text.replace('@', R))
    .collect();
    let uses = [
        "SUM(x)", "SUM(x+0)", "SUM(MAP(x,LAMBDA(v,v)))", "LAMBDA(v,SUM(v))(x)", "LET(y,x,SUM(y))", "SUMPRODUCT(x)", "SUM(IF(TRUE,x,1))", "SUM(x,0)", "REDUCE(0,x,LAMBDA(a,b,a+b))", "SUM(-x)*-1", "SUM(TOCOL(x))",
        "SUM(VSTACK(x,0))", "SUM(INDEX(x,0))", "SUM(CHOOSE(1,x,2))", "SUM(IFERROR(x,1))", "AVERAGE(x)*COUNT(x)", "SUBTOTAL(9,x)", "AGGREGATE(9,6,x)", "SUM(N(+x))", "SUM(LARGE(x,SEQUENCE(ROWS(x))))",
    ];
    let (mut asked, mut wrong) = (0, 0);
    for given in &given {
        for first in uses {
            for second in uses {
                asked += 1;
                let shown = shown(&format!("=LET(x,{given},ROUND({first}-{second},4))"));
                if shown != "0" && !(shown.starts_with('#') && (first.contains("SUBTOTAL") || second.contains("SUBTOTAL"))) {
                    wrong += 1;
                    if wrong <= 25 {
                        println!("== {given}: {first} - {second} is {shown}");
                    }
                }
            }
        }
        for used in ["SUM(x)", "SUM(x+0)", "SUM(MAP(x,LAMBDA(v,v)))"] {
            for call in [
                "ROWS(UNIQUE(MAP(SEQUENCE(9),LAMBDA(k,LET(x,@,$+0*k)))))",
                "ROWS(UNIQUE(TOCOL(MAKEARRAY(3,3,LAMBDA(a,b,LET(x,@,$+0*a))))))",
                "LET(f,LAMBDA(k,LET(x,@,$)),ROWS(UNIQUE(VSTACK(f(1),f(2),f(3),f(1),f(2),f(3),f(1),f(2),f(3)))))",
                "LET(f,LAMBDA(me,k,LET(x,@,IF(k<2,$,VSTACK($,me(me,k-1))))),ROWS(UNIQUE(f(f,9))))",
            ] {
                asked += 1;
                let formula = format!("={}", call.replace('@', given).replace('$', used));
                let count = shown(&formula);
                let expected = if given.starts_with("MAX(") || !given.is_empty() { "9" } else { "" };
                if count != expected {
                    println!("== calls: {formula} gives {count} different numbers of 9");
                }
            }
            let calls = shown(&format!("=SUM(MAP(SEQUENCE(9),LAMBDA(k,LET(x,{given},ROUND({used}-SUM(x),4)))))"));
            if calls != "0" {
                println!("== in calls: {given} {used} - SUM(x) is {calls}");
            }
        }
    }
    println!("## random: {asked} asked, {wrong} pairs differ");
}

/// How deep a recursion goes, and that it ends with an error and not with a stop.
#[test]
fn challenge_depth_of_calls() {
    for body in [
        "IF(k<1,0,1+me(me,k-1))", "IF(k<1,0,SUM(me(me,k-1),1))", "IF(k<1,0,LET(x,IF(TRUE,me(me,k-1),A1:A3),SUM(x)+1))", "IF(k<1,0,SUM({1,0}*me(me,k-1))+1)",
        "IF(k<1,0,SUM(MAP({1},LAMBDA(v,me(me,k-1)+v))))", "IF(k<1,0,LET(x,IF(TRUE,me(me,k-1),A1:A3),y,IF(TRUE,x,A1:A3),SUM(y)+1))",
    ] {
        let reaches = |k: usize| shown(&format!("=LET(f,LAMBDA(me,k,{body}),f(f,{k}))")) == k.to_string();
        let (mut low, mut high) = (0, 4096);
        while low + 1 < high {
            let middle = (low + high) / 2;
            if reaches(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
        println!("## depth {low}: {body}, then {}", shown(&format!("=LET(f,LAMBDA(me,k,{body}),f(f,4000))")));
    }
}
