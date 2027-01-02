//! Throwaway: random simple formulas, each result printed to the last bit, to be compared between two commits.

use crate::store::CellStore;

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n as u64) as usize
    }
    fn of<'t>(&mut self, list: &[&'t str]) -> &'t str {
        list[self.next(list.len())]
    }
}

const NUMBERS: [f64; 16] = [0.0, -0.0, 0.1, 0.2, 0.3, -0.3, 1e16, -1e16, 1.0, 1e-300, 1e308, -1e308, 3.0, 1.005, 123_456_789.123, -7.0];

fn cell(r: &mut Rng) -> String {
    let place = format!("{}{}", r.of(&["A", "B", "C", "D", "$A", "B$"]), 1 + r.next(9)).replace("$$", "$");
    if r.next(5) == 0 { format!("D!{place}") } else { place }
}

fn area(r: &mut Rng) -> String {
    let (column, line) = (r.of(&["A", "B", "C"]), 1 + r.next(7));
    let sheet = if r.next(5) == 0 { "D!" } else { "" };
    match r.next(5) {
        0 => format!("{sheet}{column}{line}:{column}{line}"),
        1 => format!("{sheet}{column}:{column}"),
        2 => format!("{sheet}A{line}:D{line}"),
        _ => format!("{sheet}{column}{line}:{column}{}", line + 1 + r.next(3)),
    }
}

/// One value.
fn value(r: &mut Rng, deep: usize) -> String {
    if deep == 0 {
        return match r.next(8) {
            0 => r.of(&["1", "0", "0.1", "-2", "1E+16", "7"]).to_owned(),
            1 => r.of(&["TRUE", "\"5\"", "\"a\"", "\"\"", "NA()", "FALSE"]).to_owned(),
            _ => cell(r),
        };
    }
    let down = deep - 1;
    match r.next(22) {
        0..=3 => format!("{}{}{}", value(r, down), r.of(&["+", "-", "*", "/", "^", "&"]), value(r, down)),
        4 => format!("({}{}{})", value(r, down), r.of(&["<", ">", "=", "<>", "<=", ">="]), value(r, down)),
        5..=10 => {
            let count = 1 + r.next(4);
            let list: Vec<String> = (0..count).map(|_| if r.next(3) == 0 { area(r) } else { value(r, down) }).collect();
            format!("{}({})", r.of(&["SUM", "MAX", "MIN", "AVERAGE", "COUNT", "COUNTA", "PRODUCT", "SUM", "MEDIAN", "STDEV.P", "AND", "SUMSQ"]), list.join(","))
        }
        11..=13 => format!("IF({},{},{})", value(r, down), chosen(r, down), chosen(r, down)),
        14 => format!("SUM(IF({},{},{}),{})", value(r, down), chosen(r, down), chosen(r, down), value(r, down)),
        15 => format!("IFERROR({},{})", value(r, down), value(r, down)),
        16 => format!("SUM(CHOOSE({},{},{}))", r.of(&["1", "2", "A1", "3"]), chosen(r, down), chosen(r, down)),
        17 => format!("IFS({},{},TRUE,{})", value(r, down), chosen(r, down), chosen(r, down)),
        18 => format!("SUM(SWITCH({},1,{},{}))", value(r, down), chosen(r, down), chosen(r, down)),
        19 => format!("-{}%", cell(r)),
        20 => format!("LET(x,{},SUM(x,IF(x>1,x,{})))", value(r, down), value(r, down)),
        _ => format!("ROUND({},{})", value(r, down), r.of(&["0", "2", "-1"])),
    }
}

/// What a branch gives: also nothing, a range or several areas.
fn chosen(r: &mut Rng, deep: usize) -> String {
    match r.next(9) {
        0 => String::new(),
        1 => area(r),
        2 => "(A1:A2,C3)".to_owned(),
        3 => "{1,2;3,4}".to_owned(),
        _ => value(r, deep),
    }
}

fn fill(store: &mut CellStore, sheet: u32, row: usize, column: usize, r: &mut Rng) {
    match r.next(12) {
        0 | 1 => {}
        2 => _ = store.set_string(sheet, row, column, r.of(&["a", "", "5", "TRUE"]), 0),
        3 => _ = store.set_bool(sheet, row, column, r.next(2) == 0, 0),
        4 => _ = store.set_formula(sheet, row, column, r.of(&["=NA()", "=1/0", "=\"\"", "=1/3", "=Z99", "=SUM(0.1,0.2)"]), 0),
        _ => _ = store.set_number(sheet, row, column, NUMBERS[r.next(NUMBERS.len())], 0),
    }
}

fn shown(store: &CellStore, sheet: u32, row: usize, column: usize) -> String {
    let at = store.get_cell(sheet, row, column);
    format!("{}/{:016x}/{}", at.kind(), at.num().to_bits(), at.string().unwrap_or_default())
}

#[test]
fn challenge_simple_formulas() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or);
    let (from, count) = (read("CH_FROM", 1), read("CH_COUNT", 6000));
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut store = CellStore::new();
        let own = store.add_sheet(30, 60);
        let data = store.add_sheet(8, 20);
        store.set_sheet_name(own, "s1", "Own");
        store.set_sheet_name(data, "s2", "D");
        for sheet in [own, data] {
            for row in 0..9 {
                for column in 0..4 {
                    fill(&mut store, sheet, row, column, &mut r);
                }
            }
        }
        // Each formula below may read those before it, through column F.
        let mut texts = Vec::new();
        for place in 0..12 {
            let deep = 1 + r.next(3);
            let mut text = value(&mut r, deep);
            if place > 0 && r.next(3) == 0 {
                text = format!("SUM({text},F{})*F{}", 1 + 2 * r.next(place), 1 + 2 * r.next(place));
            }
            store.set_formula(own, 2 * place, 5, &format!("={text}"), 0);
            texts.push(text);
        }
        store.commit_sources();
        for turn in 0..3 {
            for (place, text) in texts.iter().enumerate() {
                let all: Vec<String> = (0..2).map(|down| shown(&store, own, 2 * place + down, 5)).collect();
                println!("%% {seed} {turn} {place} {text} -> {}", all.join(" "));
            }
            for _ in 0..1 + r.next(3) {
                let (sheet, row, column) = ([own, data][r.next(2)], r.next(9), r.next(4));
                fill(&mut store, sheet, row, column, &mut r);
            }
            store.commit_sources();
        }
    }
}

/// How deep a formula may go before it gives an error must not change.
#[test]
fn challenge_depth_of_simple_formulas() {
    let (mut store, sheet) = (CellStore::new(), 0);
    store.add_sheet(8, 400);
    store.set_number(sheet, 0, 0, 2.0, 0);
    for (start, end, inner) in [("(1+", ")", "A1"), ("(A1+", ")", "A1"), ("SUM(A1,", ")", "A1"), ("SUM(IF(A1>1,", ",0))", "A1"), ("IF(A1>1,", ",0)", "A1"), ("MAX(", ")", "A1"), ("MAX(A1,", ")", "1"), ("(1*", ")", "1"), ("IF(1>", ",1,2)", "A1"), ("SUM(CHOOSE(1,", "))", "5"), ("-(", ")", "A1")] {
        let mut told = Vec::new();
        for deep in 1..400 {
            store.set_formula(sheet, 0, 2, &format!("={}{inner}{}", start.repeat(deep), end.repeat(deep)), 0);
            store.commit_sources();
            let got = store.get_cell(sheet, 0, 2);
            let state = if got.string().is_some_and(|text| text.to_string().starts_with('#')) { got.string().unwrap_or_default().to_string() } else { "a number".to_owned() };
            if told.last().is_none_or(|(_, last): &(usize, String)| *last != state) {
                told.push((deep, state));
            }
        }
        println!("%% depth {start}…{end} of {inner}: {told:?}");
    }
    // A chain of cells, each reading the one above.
    for row in 1..400 {
        store.set_formula(sheet, row, 4, &format!("=SUM(E{row},1)*1"), 0);
    }
    store.commit_sources();
    println!("%% chain {}", shown(&store, sheet, 399, 4));
}
