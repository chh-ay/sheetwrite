//! Throwaway: LETs inside LETs with the names x and y alone, so inner ones hide outer ones all the
//! time. Quick: as typed. Long: a range name in front rules the quick way out. Written: no LET.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};

use crate::store::CellStore;

struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

/// The text with names and the text without.
#[derive(Clone)]
struct Both(String, String);

type Names = Vec<(&'static str, String)>;

fn around(text: &str, inner: &[&Both]) -> Both {
    let fill = |pick: fn(&Both) -> &String| {
        let mut out = text.to_owned();
        for (at, one) in inner.iter().enumerate() {
            out = out.replace(&format!("@{at}"), pick(one));
        }
        out
    };
    Both(fill(|one| &one.0), fill(|one| &one.1))
}

fn leaf(r: &mut Random, names: &Names) -> Both {
    if !names.is_empty() && r.next(4) > 0 {
        let name = if r.next(3) > 0 { names[names.len() - 1].0 } else { names[r.next(names.len())].0 };
        // The last one of that name counts.
        let meant = names.iter().rev().find(|own| own.0 == name).unwrap();
        let typed = if r.next(5) == 0 { name.to_uppercase() } else { name.to_owned() };
        return Both(typed, meant.1.clone());
    }
    let text = ["IF(A1>1,B1,B2)", "IF(A1>9,B1,B3)", "IFS(A1>1,B4,TRUE,B1)", "CHOOSE(A2,B2,B1)", "XLOOKUP(7,A1:A3,B1:B3)", "SWITCH(A1,5,B1,B2)", "2", "\"t\"", "A1+1"][r.next(9)];
    Both(text.to_owned(), text.to_owned())
}

fn part(r: &mut Random, names: &Names, depth: usize) -> Both {
    if depth == 0 {
        return leaf(r, names);
    }
    match r.next(15) {
        0..=3 => nested(r, names, depth - 1),
        4 => around("IF(A1>1,@0,@1)", &[&part(r, names, depth - 1), &leaf(r, names)]),
        5 => around("IF(A1>9,@0,@1)", &[&leaf(r, names), &part(r, names, depth - 1)]),
        6 => around("CHOOSE(2,@0,@1)", &[&leaf(r, names), &part(r, names, depth - 1)]),
        7 => around("IFS(FALSE,@0,TRUE,@1)", &[&leaf(r, names), &part(r, names, depth - 1)]),
        8 => around("(@0&\"|\"&@1)", &[&part(r, names, depth - 1), &reader(r, names)]),
        9 => around("ROUND(@0,1)", &[&part(r, names, depth - 1)]),
        10 => around("LEN(@0)", &[&part(r, names, depth - 1)]),
        11 | 12 => reader(r, names),
        13 => around("COUNTA(@0)", &[&part(r, names, depth - 1)]),
        _ => around("IF(@0=\"\",@1,7)", &[&part(r, names, depth - 1), &part(r, names, depth - 1)]),
    }
}

/// Tells a cell from its value.
fn reader(r: &mut Random, names: &Names) -> Both {
    let form = ["COUNTA(@0)", "ISREF(@0)", "COUNTBLANK(IF(ISREF(@0),@0,B1))", "SUM(@0)", "ISBLANK(@0)", "AVERAGEA(@0,4)", "TYPE(@0)", "ROWS(@0)", "(@0*1)", "MAX(@0,0)"][r.next(10)];
    around(form, &[&leaf(r, names)])
}

fn nested(r: &mut Random, names: &Names, depth: usize) -> Both {
    let mut inside = names.clone();
    let mut typed = "LET(".to_owned();
    for _ in 0..1 + r.next(2) {
        let name = if std::env::var_os("CH_LETTERS").is_some() { ["ärger", "arger"][r.next(2)] } else { ["x", "y"][r.next(2)] };
        let bound = part(r, &inside, depth);
        typed.push_str(&format!("{name},{},", bound.0));
        inside.push((name, bound.1));
    }
    let result = part(r, &inside, depth);
    Both(format!("{typed}{})", result.0), result.1)
}

fn store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(8, 10);
    for (row, number) in [5.0, 2.0, 7.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, number, 0);
    }
    // B1 is empty.
    store.set_string(sheet, 1, 1, "7", 0);
    store.set_bool(sheet, 2, 1, true, 0);
    store.set_formula(sheet, 3, 1, "=\"\"", 0);
    (store, sheet)
}

#[test]
fn challenge_hidden_names() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (from, count) = (read("CH_FROM", 1), read("CH_COUNT", 60_000));
    let old = take_hook();
    set_hook(Box::new(|_| {}));
    let (mut asked, mut skipped, mut quick, mut stopped, mut long) = (0, 0, 0, 0, 0);
    let mut found: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for seed in from..from + count {
        let mut r = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next(7);
        }
        let depth = 2 + r.next(3);
        let both = nested(&mut r, &Vec::new(), depth);
        if both.1.len() > 7000 {
            skipped += 1;
            continue;
        }
        let texts = [format!("={}", both.0), format!("=LET(r,A1:A3,{})", both.0), format!("={}", both.1)];
        let seen = catch_unwind(AssertUnwindSafe(|| {
            let (mut store, sheet) = store();
            for (at, text) in texts.iter().enumerate() {
                store.set_formula(sheet, 6, 3 + at, text, 0);
            }
            store.commit_sources();
            let shown = |at: usize| {
                let cell = store.get_cell(sheet, 6, 3 + at);
                format!("{}:{}", cell.kind(), cell.string().map_or_else(|| cell.num().to_string(), |text| text.to_string()))
            };
            [shown(0), shown(1), shown(2)]
        }));
        let Ok(seen) = seen else {
            stopped += 1;
            found.entry("STOPPED").or_default().push(texts[0].clone());
            continue;
        };
        asked += 1;
        if seen[0] != seen[1] {
            quick += 1;
            found.entry("QUICK/LONG").or_default().push(format!("{} | {} | {} {}", seen[0], seen[1], seen[2], texts[0]));
        }
        if seen[1] != seen[2] {
            long += 1;
            found.entry("LONG/WRITTEN").or_default().push(format!("{} | {} | {} {}", seen[0], seen[1], seen[2], texts[0]));
        }
    }
    set_hook(old);
    println!("## hidden names: {asked} asked, {skipped} too long, {stopped} stopped, {quick} quick unlike long, {long} long unlike written");
    for (kind, mut all) in found {
        all.sort_by_key(String::len);
        for one in all.iter().take(12) {
            println!("== {kind} {}", one.chars().take(330).collect::<String>());
        }
    }
}

/// How many of these formulas take the quick way at all? Without them the test says nothing.
#[test]
fn challenge_hidden_by_hand() {
    for (formula, expected) in [
        ("LET(Ärger,IF(A1>1,B1,B2),COUNTA(ärger))", "0"),
        ("LET(ärger,IF(A1>1,B1,B2),ROW(ÄRGER))", "1"),
        ("LET(ärger,IF(A1>1,B1,B2),arger,5,COUNTA(Ärger)+arger)", "5"),
        ("LET(ärger,5,arger,IF(A1>1,B1,B2),COUNTA(ARGER)+Ärger)", "5"),
        ("LET(ärger,IF(A1>1,B1,B2),LET(Ärger,5,COUNTA(ärger)))", "1"),
        ("LET(ärger,5,LET(Ärger,IF(A1>1,B1,B2),COUNTA(ärger)))", "0"),
        ("LET(項目,IF(A1>1,B1,B2),COUNTA(項目))", "0"),
        ("LET(größe,IF(A1>1,B1,B2),COUNTA(GRÖßE))", "0"),
        ("LET(ärger,RAND(),ÄRGER-Ärger)", "0"),
        ("LET(ärger,IF(TRUE,RAND(),A1:A3),SUM(ÄRGER)-Ärger)", "0"),
        ("LAMBDA(ärger,COUNTA(Ärger))(IF(A1>1,B1,B2))", "0"),
        ("LET(ärger,IF(A1>1,B1,B2),LAMBDA(Ärger,COUNTA(ärger))(5)+COUNTA(ÄRGER))", "1"),
        ("LET(x,IF(A1>1,B1,B2),LET(x,5,COUNTA(x)))", "1"),
        ("LET(x,5,LET(x,IF(A1>1,B1,B2),COUNTA(x)))", "0"),
        ("LET(x,IF(A1>1,B1,B2),x,5,COUNTA(x))", "1"),
        ("LET(x,5,x,IF(A1>1,B1,B2),COUNTA(x))", "0"),
        ("LET(x,IF(A1>1,B1,B2),LET(x,x,COUNTA(x)))", "0"),
        ("LET(x,IF(A1>1,B1,B2),LET(x,x*1,COUNTA(x)))", "1"),
        ("LET(x,IF(A1>1,B1,B2),LET(y,LET(x,5,x),COUNTA(x)+y*10))", "50"),
        ("LET(x,IF(A1>1,B1,B2),LET(y,LET(x,5,x),z,LET(y,x,y),COUNTA(z)+y*10))", "50"),
        ("LET(y,LET(x,IF(A1>1,B1,B2),x),COUNTA(y))", "0"),
        ("LET(y,ROUND(LET(x,IF(A1>1,B1,B2),x),0),COUNTA(y))", "1"),
        ("LET(x,LET(x,LET(x,IF(A1>1,B1,B2),x),x),ROW(x))", "1"),
        ("LET(x,IF(A1>1,B1,B2),X,x,ISREF(X))", "true"),
    ] {
        let (mut store, sheet) = store();
        store.set_formula(sheet, 6, 3, &format!("={formula}"), 0);
        store.commit_sources();
        let cell = store.get_cell(sheet, 6, 3);
        let shown = if cell.kind() == 9 || cell.kind() == 3 { (cell.num() != 0.0).to_string() } else { cell.string().map_or_else(|| cell.num().to_string(), |text| text.to_string()) };
        println!("## by hand {}: {formula} = {shown} (kind {}), expected {expected}", if shown == expected { "right" } else { "LOOK" }, cell.kind());
    }
}
