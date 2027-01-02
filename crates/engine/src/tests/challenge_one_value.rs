//! Throwaway: a value that comes out of a formula that could have given an array counts like the
//! value itself. Prints both, so that two commits can be compared.

use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use crate::store::CellStore;

const VALUES: [&str; 14] = [
    "5", "2", "1", "2.5", "TRUE", "FALSE", "\"7\"", "\"a\"", "\"\"", "NA()", "1/0", "SUM(A1:A3)", "E1", "B1",
];

const WRAPS: [&str; 11] = [
    "LET(p,A1:A3,@)",
    "LET(p,A1:A3,q,p*2,@)",
    "LET(p,A1:A3,LET(q,p,@))",
    "IF(TRUE,@,A1:A3)",
    "IF(TRUE,IF(TRUE,@,A1:A3),A1:A3)",
    "CHOOSE(1,@,A1:A3)",
    "SWITCH(1,1,@,A1:A3)",
    "IFS(TRUE,@,TRUE,A1:A3)",
    "LAMBDA(z,@)(A1:A3)",
    "LET(p,A1:A3,IF(TRUE,@,p))",
    "IF(TRUE,LET(p,A1:A3,@))",
];

const CALLS: [&str; 132] = [
    "@", "SUM(@)", "SUM(@,1)", "SUMSQ(@)", "PRODUCT(@)", "PRODUCT(@,3)", "AVERAGE(@)", "AVERAGE(@,1)", "AVERAGEA(@)", "COUNT(@)", "COUNT(@,1)", "COUNTA(@)",
    "MAX(@)", "MAXA(@)", "MIN(@,9)", "MINA(@,9)", "MEDIAN(@)", "MEDIAN(@,1)", "STDEV(@,1)", "STDEVA(@,1)", "VAR(@,1)", "VARA(@,1)", "AND(@)", "OR(@)", "XOR(@)", "NOT(@)",
    "CONCAT(@)", "CONCATENATE(@,\"x\")", "TEXTJOIN(\",\",TRUE,@,1)", "TEXTJOIN(\",\",FALSE,@,1)", "LEN(@)", "ABS(@)", "OCT2BIN(@)", "BIN2DEC(@)", "DEC2BIN(@)", "DEC2HEX(@)", "GCD(@,10)", "LCM(@,3)",
    "MULTINOMIAL(@,1)", "SERIESSUM(@,1,1,A1:A3)", "SERIESSUM(2,1,1,@)", "N(@)", "T(@)", "TYPE(@)", "ISNUMBER(@)", "ISERROR(@)", "ISBLANK(@)", "ISTEXT(@)", "ISLOGICAL(@)", "ISNONTEXT(@)", "ISNA(@)",
    "ISREF(@)", "ERROR.TYPE(@)", "IFERROR(@,9)", "IFNA(@,9)", "ROWS(@)", "COLUMNS(@)", "SUMPRODUCT(@)", "SUMPRODUCT(@,@)", "SUMPRODUCT(@,2)", "SUMPRODUCT(--ISNUMBER(@))", "MMULT(@,1)", "TRANSPOSE(@)",
    "SORT(@)", "UNIQUE(@)", "TOCOL(@)", "TOCOL(@,1)", "TOCOL(@,2)", "TAKE(@,1)", "ROWS(VSTACK(@,1))", "INDEX(VSTACK(1,@),2)", "INDEX(HSTACK(1,@),2)", "EXPAND(@,2,2,0)", "INDEX(@,1)", "INDEX(A1:C3,@,1)",
    "CHOOSE(@,7,8,9)", "IF(@,7,8)", "MATCH(@,A1:A3,0)", "XMATCH(@,A1:A3)", "XLOOKUP(@,A1:A3,C1:C3)", "VLOOKUP(@,A1:C3,2,FALSE)", "LARGE(A1:A3,@)", "LARGE(@,1)", "SMALL(VSTACK(@,3),1)",
    "SUM(SEQUENCE(@))", "DATE(2020,@,1)", "EDATE(45000,@)", "WEEKNUM(@)", "YEARFRAC(@,45000)", "NETWORKDAYS(@,40)", "WORKDAY(40,1,@)", "ROUND(@,1)", "ROUND(7.777,@)", "TEXT(@,\"0.0\")", "NPV(0.1,@)", "NPV(@,1,2)",
    "IRR(@)", "AGGREGATE(9,6,@)", "AGGREGATE(14,6,@,1)", "SUM(@,A1:A3)", "SUM(MAP(@,LAMBDA(x,IF(ISERROR(x),1,2))))", "REDUCE(0,@,LAMBDA(a,b,IFERROR(a+b,50)))", "BYROW(@,LAMBDA(w,COUNTA(w)))",
    "LAMBDA(x,TYPE(x))(@)", "LAMBDA(x,SUM(x))(@)", "LAMBDA(x,COUNT(x))(@)", "LAMBDA(x,IFERROR(x,0))(@)", "SUM(FREQUENCY(@,3))", "MODE(VSTACK(@,@))", "CORREL(VSTACK(@,2,3),A1:A3)", "SUM(LINEST(VSTACK(@,2,4)))",
    "COLUMNS(@&{1,2})", "SUM(IFERROR({1,2}+@,4))", "COLUMNS(@={1,2})", "TYPE(-@)", "TYPE(@%)", "PERCENTILE(@,0.5)", "SWITCH(@,5,1,TRUE,2,\"a\",3,4)", "IFS(@,1,TRUE,2)", "SKEW(@,2,3)", "GEOMEAN(@,2)",
    "DEVSQ(@,2)", "SUMXMY2(@,3)", "ROMAN(@)", "RANK(5,A1:A3,@)", "SUM(TOROW(@),1)", "TEXTSPLIT(@,\"7\")", "SUMIF(A1:A3,@)", "COUNTIF(A1:A3,@)", "SUM(FILTER(A1:A3,@,0))", "SORTBY(@,@)", "SUBSTITUTE(@,\"a\",\"b\")",
];

fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 12);
    store.set_sheet_name(sheet, "d", "D");
    for row in 0..3 {
        store.set_number(sheet, row, 0, [5.0, 2.0, 7.0][row], 0);
        store.set_number(sheet, row, 2, [10.0, 20.0, 30.0][row], 0);
    }
    store.set_formula(sheet, 0, 1, "=NA()", 0);
    store.set_number(sheet, 1, 1, 8.0, 0);
    store.set_number(sheet, 2, 1, 9.0, 0);
    (store, sheet)
}

/// The filled cells of up to 4 by 4 from F6 on.
fn shown(formula: &str) -> String {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let (mut store, sheet) = store();
        store.set_formula(sheet, 5, 5, formula, 0);
        store.commit_sources();
        let mut out = String::new();
        for row in 5..9 {
            for column in 5..9 {
                let cell = store.get_cell(sheet, row, column);
                if cell.kind() != 0 {
                    let text = cell.string();
                    out.push_str(&format!("{}{}:{}/{}/{} ", row - 5, column - 5, cell.kind(), cell.num(), text.unwrap_or_default()));
                }
            }
        }
        out
    }));
    result.unwrap_or_else(|_| "STOPPED".into())
}

#[test]
fn challenge_one_value_counts_like_itself() {
    let stops: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = Arc::clone(&stops);
    let old = take_hook();
    set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        seen.lock().unwrap().push(place);
    }));
    for call in CALLS {
        for value in VALUES {
            let plain = shown(&format!("={}", call.replace('@', value)));
            println!("@@\t{call}\t{value}\t-\t{plain}");
            for wrap in WRAPS {
                let whole = format!("={}", call.replace('@', &wrap.replace('@', value)));
                println!("@@\t{call}\t{value}\t{wrap}\t{}", shown(&whole));
            }
        }
    }
    set_hook(old);
    let mut stops = stops.lock().unwrap().clone();
    stops.sort();
    stops.dedup();
    println!("## stops at {stops:?}");
}

/// A random formula with one range replaced by a value, plain and wrapped up to three deep.
#[test]
fn challenge_nested_value_counts_like_itself() {
    use super::challenge_arrays::{data, whole, Rng};
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    const FAILS: [(&str, &str); 4] = [
        ("(\"a\"*1)", "SORT(D!A1:A3,9)"),
        ("(\"a\"*1)", "TAKE(D!A1:A3,\"a\")"),
        ("NA()", "IF(TRUE,NA(),D!A1:A3)"),
        ("(1/0)", "LET(p,D!A1:A3,q,1/0,q)"),
    ];
    let stops: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = Arc::clone(&stops);
    let old = take_hook();
    set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        seen.lock().unwrap().push(place);
    }));
    let (mut asked, mut unlike, mut stopped) = (0, 0, 0);
    for seed in read("CH_FROM", 1)..read("CH_FROM", 1) + read("CH_COUNT", 6000) {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let formula = whole(&mut r);
        let places: Vec<(usize, usize)> = formula
            .match_indices("D!")
            .filter_map(|(start, _)| {
                let length = formula[start..].find([',', ')', '+', '-', '*', '/', '^', '&', '=', '<', '>', '%', '}', '#'])?;
                formula[start..start + length].contains(':').then_some((start, start + length))
            })
            .collect();
        if places.is_empty() {
            continue;
        }
        let (start, end) = places[r.next(places.len())];
        let (plain, wrapped) = if r.next(4) == 0 {
            let (plain, fails) = FAILS[r.next(4)];
            (plain.to_owned(), fails.to_owned())
        } else {
            let value = r.of(&VALUES).replace("A1:A3", "D!A1:A3").replace("E1", "D!Z99").replace("B1", "D!C5");
            let mut wrapped = value.clone();
            for _ in 0..1 + r.next(3) {
                wrapped = r.of(&WRAPS).replace("A1:A3", "D!A1:A3").replace('@', &wrapped);
            }
            (value, wrapped)
        };
        let results: Vec<String> = [&plain, &wrapped]
            .into_iter()
            .map(|inside| {
                let whole = format!("{}{inside}{}", &formula[..start], &formula[end..]);
                let result = catch_unwind(AssertUnwindSafe(|| {
                    let mut store = CellStore::new();
                    let mut same = Rng(seed | 1);
                    data(&mut store, &mut same);
                    let sheet = store.add_sheet(80, 90);
                    store.set_formula(sheet, 0, 0, &whole, 0);
                    store.commit_sources();
                    let mut out = String::new();
                    for row in 0..80 {
                        for column in 0..80 {
                            let cell = store.get_cell(sheet, row, column);
                            if cell.kind() != 0 {
                                out.push_str(&format!("{row},{column}:{}/{}/{} ", cell.kind(), cell.num(), cell.string().unwrap_or_default()));
                            }
                        }
                    }
                    out
                }));
                result.unwrap_or_else(|_| "STOPPED".into())
            })
            .collect();
        asked += 1;
        if results.iter().any(|result| result == "STOPPED") {
            stopped += 1;
        }
        if results[0] != results[1] {
            unlike += 1;
            let short = |text: &str| text.chars().take(90).collect::<String>();
            println!("%%\t{seed}\t{plain}\t{wrapped}\t{}\t{}\t{}@{}", short(&results[0]), short(&results[1]), &formula[..start], &formula[end..]);
        }
    }
    set_hook(old);
    let mut stops = stops.lock().unwrap().clone();
    let count = stops.len();
    stops.sort();
    stops.dedup();
    println!("## nested: {asked} asked, {unlike} unlike, {stopped} stopped, {count} panics at {stops:?}");
}

#[test]
fn challenge_smallest_forms() {
    let old = take_hook();
    set_hook(Box::new(|_| {}));
    for formula in [
        "=SORT(A1:A3,9)^{1,2,3}", "={1,2,3}+SORT(A1:A3,9)", "=ROWS(SORT(A1:A3,9)^{1,2,3})", "=COLUMNS(SORT(A1:A3,9)^{1,2,3})",
        "=ROWS(SORT(A1:A3,9))", "=SORT(A1:A3,9)&{1;2;3;4}", "=SORTBY(A1:A3,A1:A2)&{1,2}", "=TRANSPOSE(SORT(A1:A3,9))&{1,2}", "=UNIQUE(SORT(A1:A3,9))&{1,2}",
        "=MAP(A1:A3,LAMBDA(x,x,x))&{1,2}", "=MMULT(A1:A3,A1:A3)&{1,2}", "=SEQUENCE(\"a\")&{1,2}", "=SEQUENCE(3,NA())&{1,2}", "=EXPAND(A1:A3,2)&{1,2}",
        "=IFERROR(NA(),A1:A3)", "=IFERROR(IF(TRUE,NA(),A1:A3),A1:A3)", "=IFERROR(CHOOSE(1,SWITCH(1,1,NA(),A1:A3),A1:A3),A1:A3)", "=IFERROR(SORT(A1:A3,9),A1:A3)", "=IFERROR(FILTER(A1:A3,A1:A3>99),A1:A3)", "=IFERROR(FILTER(A1:A3,A1:A3>99),{1,2})",
        "=ROUND(A1:A3,FALSE)", "=ROUND(A1:A3,IF(TRUE,FALSE,A1:A3))", "=ROUND(A1:A3,SWITCH(1,1,IFS(TRUE,FALSE,TRUE,A1:A3),A1:A3))", "=ROUND(A1:A3,IF(TRUE,0,A1:A3))",
        "=IF(FALSE,1,A1:A3)", "=IF(IF(TRUE,FALSE,A1:A3),1,A1:A3)", "=LET(x,5,y,A1:A3,IF(ISERROR(x),y,x))", "=LET(x,IF(TRUE,5,A1:A3),y,A1:A3,IF(ISERROR(x),y,x))",
        "=SUBSTITUTE(1,NA(),\"z\")", "=SUBSTITUTE(1,IF(TRUE,NA(),A1:A3),\"z\")", "=MID(\"abc\",IF(TRUE,NA(),A1:A3),1)", "=LOOKUP(7,{0,1,5},{\"p\",\"q\",\"r\"})", "=LOOKUP(IF(TRUE,7,A1:A3),{0,1,5},{\"p\",\"q\",\"r\"})",
        "=LOOKUP(\"7\",{0,1,5},{\"p\",\"q\",\"r\"})", "=LOOKUP(IF(TRUE,\"7\",A1:A3),{0,1,5},{\"p\",\"q\",\"r\"})", "=SUM(LEFT(12,1))", "=SUM(LEFT(12,IF(TRUE,1,A1:A3)))",
        "=SUM(IF(TRUE,\"5\",A1:A3))", "=LET(x,IF(TRUE,RAND(),A1:A3),x-x)", "=LET(x,RAND(),SUM(x)-SUM(x))", "=LET(x,IF(TRUE,RAND(),A1:A3),SUM(x)-SUM(x))", "=LET(x,RANDARRAY(3),SUM(x)-SUM(x))",
    ] {
        println!("## form {formula}\t{}", shown(formula));
    }
    set_hook(old);
}

/// One call of RAND gives one number, wherever the value comes out.
#[test]
fn challenge_random_once() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(12, 12);
    for formula in [
        "=LET(p,A1:A3,RAND())-LET(p,A1:A3,RAND())=0",
        "=LET(x,LET(p,A1:A3,RAND()),x-x)",
        "=LET(x,IF(TRUE,RAND(),A1:A3),SUM(x)-SUM(x))",
        "=LAMBDA(x,x-x)(LET(p,A1:A3,RAND()))",
        "=LET(x,LET(p,A1:A3,RAND())&{1,1},SUM(--(INDEX(x,1)=INDEX(x,2))))",
        "=SUM(LET(p,A1:A3,RAND())*{1,-1})",
        "=SUM(EXPAND(LET(p,A1:A3,RAND()),1,2,0)*{1,0})>0",
        "=TYPE(LET(p,A1:A3,RAND()))",
        "=SUM(VSTACK(LET(p,A1:A3,1),LET(p,A1:A3,RAND()*0)))",
    ] {
        store.set_formula(sheet, 5, 5, formula, 0);
        store.commit_sources();
        let cell = store.get_cell(sheet, 5, 5);
        println!("## once {formula}: {}/{} {:?}", cell.kind(), cell.num(), cell.string());
    }
}

/// LET in LET, and in arguments of LET: the time must grow with the length, not with its power.
/// Only entering the formula: may it take the quick way? That check must not double with each level.
#[test]
fn challenge_nested_let_checks() {
    for (name, start_with, wrap) in [
        ("in the binding", "IF(A1>1,A2,A3)", "LET(own_#,@,own_#*1)"),
        ("in the binding, a cell", "IF(A1>1,A2,A3)", "LET(own_#,@,own_#)"),
        ("in the binding, chosen", "A1+1", "LET(own_#,@,IF(own_#>1,own_#,A2))"),
        ("in the result", "A1+1", "LET(own_#,IF(A1>1,A2,A3),@)"),
        ("in both", "IF(A1>1,A2,A3)", "LET(own_#,@,more_#,IF(A2>1,own_#,A3),more_#+1)"),
        ("in a branch", "A1+1", "LET(own_#,IF(A1>1,@,A3),own_#*1)"),
        ("in an argument", "A1+1", "LET(own_#,ROUND(@,1),own_#*1)"),
        ("used by a cell reader", "IF(A1>1,A2,A3)", "LET(own_#,@,COUNTA(own_#))"),
    ] {
        let mut line = String::new();
        for depth in [4, 8, 12, 16, 18, 20, 22, 24, 40] {
            let formula = (0..depth).fold(start_with.to_owned(), |body, level: u32| wrap.replace('@', &body).replace('#', &level.to_string()));
            let (mut store, sheet) = store();
            let start = std::time::Instant::now();
            store.set_formula(sheet, 5, 5, &format!("={formula}"), 0);
            store.commit_sources();
            let took = start.elapsed();
            let cell = store.get_cell(sheet, 5, 5);
            line.push_str(&format!(" {depth}:{}µs({})", took.as_micros(), cell.string().map_or_else(|| cell.num().to_string(), |text| text.to_string())));
            if took.as_millis() > 400 {
                line.push_str(" STOPPED HERE");
                break;
            }
        }
        println!("## check {name}:{line}");
    }
}

#[test]
fn challenge_nested_let_times() {
    for depth in [2, 4, 8, 12, 16, 20] {
        let mut inside = "SUM(p)".to_owned();
        let mut chain = "A1:A3".to_owned();
        for level in 0..depth {
            inside = format!("LET(own_{level},A1:A3,{inside})");
            chain = format!("LET(own_{level},{chain},own_{level}*1)");
        }
        let branches = (0..depth).fold("p".to_owned(), |body, level| format!("IF(TRUE,LET(own_{level},A1:A3,{body}),A1:A3)"));
        for (name, formula) in [
            ("inside", format!("=LET(p,A1:A3,{inside})")),
            ("values", format!("=SUM({chain})")),
            ("branches", format!("=LET(p,5,TYPE({branches}))")),
            ("branches in a sum", format!("=LET(p,5,SUM({branches},1))")),
            ("branches beside an array", format!("=LET(p,5,SUM({branches}*{{1,2}}))")),
        ] {
            let (mut store, sheet) = store();
            let start = std::time::Instant::now();
            store.set_formula(sheet, 5, 5, &formula, 0);
            store.commit_sources();
            let first = start.elapsed();
            let start = std::time::Instant::now();
            for turn in 0..20 {
                store.set_number(sheet, 0, 0, f64::from(turn), 0);
                store.commit_sources();
            }
            let cell = store.get_cell(sheet, 5, 5);
            println!("## {name} {depth}: first {first:?}, each {:?} -> {} {:?}", start.elapsed() / 20, cell.num(), cell.string());
        }
    }
}
