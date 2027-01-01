//! Throwaway: random formulas over arrays. Two commits print the same lines, or something changed.

use std::hash::{Hash, Hasher};

use crate::store::CellStore;

pub(super) struct Rng(pub(super) u64);
impl Rng {
    pub(super) fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n as u64) as usize
    }
    pub(super) fn of<'t>(&mut self, list: &[&'t str]) -> &'t str {
        list[self.next(list.len())]
    }
}

fn col(c: usize) -> String {
    if c < 26 {
        char::from(b'A' + c as u8).to_string()
    } else {
        format!("{}{}", char::from(b'A' + (c / 26 - 1) as u8), char::from(b'A' + (c % 26) as u8))
    }
}

#[derive(Clone, Copy)]
struct Size(usize, usize);

/// Of the result, or smaller in one direction or both, or a single row, column or cell.
fn smaller(r: &mut Rng, Size(rows, columns): Size) -> Size {
    let pick = |r: &mut Rng, n: usize| match r.next(6) {
        0..=2 => n,
        3 | 4 => 1,
        _ => 1 + r.next(n),
    };
    Size(pick(r, rows), pick(r, columns))
}

fn constant(r: &mut Rng, Size(rows, columns): Size) -> String {
    let rows: Vec<String> = (0..rows)
        .map(|_| {
            let cells: Vec<_> = (0..columns)
                .map(|_| r.of(&["1", "2", "0", "-3", "5.5", "\"a\"", "\"\"", "TRUE", "FALSE", "#N/A", "#DIV/0!", "\"7\"", "1E+300"]))
                .collect();
            cells.join(",")
        })
        .collect();
    format!("{{{}}}", rows.join(";"))
}

fn range(r: &mut Rng, Size(rows, columns): Size) -> String {
    // Data ends at row 90 and column L; some ranges begin before the end and go past it.
    let row = [0, 0, 3, 20, 60, 85][r.next(6)];
    let column = r.next(8);
    format!("D!{}{}:{}{}", col(column), row + 1, col(column + columns - 1), row + rows)
}

fn array(r: &mut Rng, size: Size, depth: usize) -> String {
    let own = smaller(r, size);
    let Size(rows, columns) = own;
    match r.next(if depth == 0 { 11 } else { 16 }) {
        0..=3 => range(r, own),
        4 if rows * columns <= 80 => constant(r, own),
        4 => range(r, own),
        5 => format!("ROW(D!A{0}:A{1})", 1 + r.next(3), rows + 2),
        6 => format!("COLUMN(D!A1:{}1)", col(columns - 1)),
        7 => format!("SEQUENCE({rows},{columns},{},{})", r.next(5), r.next(3)),
        8 => r.of(&["1", "0", "\"a\"", "TRUE", "#N/A", "D!A1", "D!C5", "D!Z99", "2", "\"\""]).to_owned(),
        9 => r
            .of(&[
                "Named", "D!N1#", "D!P1#", "LongSpill", "ROW(D!A1:A64)", "ROW(D!A1:A65)",
                // Some rows are past the sheet's end, so these end in equal rows.
                "SORT(D!A80:A99)", "SORT(D!A85:B100)", "SORT(D!C60:C123)", "SORT(D!C60:C124)",
                "TOCOL(D!A85:C95)", "SORTBY(D!A80:A100,D!B80:B100)", "UNIQUE(D!C80:C110)",
                "SORT(D!A88:A95,1,-1)", "CHOOSEROWS(D!A85:B96,{1;9;10;11;12})",
                "FILTER(D!A1:A90,D!A1:A90>4,0)", "TAKE(D!A80:B100,-12)",
            ])
            .to_owned(),
        10 => range(r, own),
        _ => call(r, own, depth - 1),
    }
}

fn test(r: &mut Rng, size: Size, depth: usize) -> String {
    let left = array(r, size, depth);
    match r.next(5) {
        0 => format!("ISNUMBER({left})"),
        1 => left,
        2 => format!("{left}{}{}", r.of(&["=", "<>"]), array(r, size, 0)),
        _ => format!("{left}{}{}", r.of(&[">", "<", "="]), r.next(6)),
    }
}

fn call(r: &mut Rng, size: Size, depth: usize) -> String {
    let mut a = |r: &mut Rng| array(r, size, depth);
    match r.next(40) {
        0..=3 => {
            let t = test(r, size, depth);
            format!("IF({t},{},{})", a(r), a(r))
        }
        4 => {
            let t = test(r, size, depth);
            format!("IF({t},{})", a(r))
        }
        5 => {
            let t = test(r, size, depth);
            format!("IF({t},{},)", a(r))
        }
        6 | 7 => {
            let (t, u) = (test(r, size, depth), test(r, size, depth));
            format!("IFS({t},{},{u},{})", a(r), a(r))
        }
        8 | 9 => format!("SWITCH({},{},{},{},{},{})", a(r), r.next(4), a(r), a(r), a(r), a(r)),
        10 => format!("SWITCH({},{},{})", a(r), a(r), a(r)),
        11 | 12 => format!("CHOOSE({},{},{},{})", a(r), a(r), a(r), a(r)),
        13 | 14 => format!("IFERROR({},{})", a(r), a(r)),
        15 => format!("IFNA({},{})", a(r), a(r)),
        16..=18 => format!("({}{}{})", a(r), r.of(&["+", "-", "*", "/", "^", "&", "=", "<", ">="]), a(r)),
        19 => format!("LEN({})", a(r)),
        20 => format!("ROUND({},{})", a(r), a(r)),
        21 => format!("LEFT({},{})", a(r), a(r)),
        22 => format!("MID({},{},{})", a(r), a(r), a(r)),
        23 => format!("DATE({},{},{})", a(r), a(r), a(r)),
        24 => format!("TEXT({},{})", a(r), r.of(&["\"0.0\"", "{\"0\",\"0.00\"}", "\"@x\"", "D!D1:D3"])),
        25 => format!("SUBSTITUTE({},{},\"zz\")", a(r), a(r)),
        26 => format!("MOD({},{})", a(r), a(r)),
        27 => format!("-{}%", a(r)),
        28 => format!("TYPE({})", a(r)),
        29 => format!("MAP({},LAMBDA(x,IF(x>1,x,\"n\")))", a(r)),
        30 => format!("MAP({},{},LAMBDA(x,y,IFERROR(x/y,IFS(x=1,y,TRUE,x))))", a(r), a(r)),
        31 => format!("BYROW({},LAMBDA(w,SUM(IF(ISNUMBER(w),w,1))))", a(r)),
        32 => format!("BYCOL({},LAMBDA(w,SUM(IFERROR(w*1,0))))", a(r)),
        33 => format!("LET(x,{},y,{},IF(ISERROR(x),y,x))", a(r), a(r)),
        34 => format!("MAKEARRAY({},{},LAMBDA(i,j,CHOOSE(MOD(i+j,3)+1,i,j,\"k\")))", size.0, size.1),
        35 => format!("SCAN(0,{},LAMBDA(s,x,IFERROR(s+x,s)))", a(r)),
        36 => format!("LOOKUP({},{{0,1,2,5}},{{\"p\",\"q\",\"r\",\"s\"}})", a(r)),
        37 => format!("INDEX(D!A1:C9,{},{})", a(r), a(r)),
        38 => format!("AND({})+{}", a(r), a(r)),
        _ => format!("IF(NOT({}),{},{})", a(r), a(r), a(r)),
    }
}

pub(super) fn whole(r: &mut Rng) -> String {
    let size = match r.next(12) {
        0 => Size(64, 1),
        1 => Size(65, 1),
        2 => Size(1, 64),
        3 => Size(1, 65),
        4 => Size(8, 8),
        5 => Size(13, 5),
        6 => Size(32, 2),
        7 => Size(33, 2),
        8 => Size(1, 1),
        _ => Size(1 + r.next(20), 1 + r.next(6)),
    };
    let inner = call(r, size, 2);
    match r.next(9) {
        0 => format!("=SUM(IFERROR({inner},0))"),
        1 => format!("=SUMPRODUCT(--ISNUMBER({inner}))"),
        2 => format!("=TEXTJOIN(\"|\",FALSE,IFERROR({inner},\"E\"))"),
        3 => format!("=SUM({inner})"),
        4 => format!("=COUNTA(UNIQUE({inner}))"),
        _ => format!("={inner}"),
    }
}

pub(super) fn data(store: &mut CellStore, r: &mut Rng) -> u32 {
    let sheet = store.add_sheet(18, 90);
    store.set_sheet_name(sheet, "d", "D");
    for row in 0..90 {
        for column in 0..12 {
            match r.next(14) {
                0..=6 => _ = store.set_number(sheet, row, column, r.next(9) as f64 - 2.0, 0),
                7 => _ = store.set_number(sheet, row, column, r.next(900) as f64 / 7.0, 0),
                8 => _ = store.set_string(sheet, row, column, r.of(&["a", "", "7", "Straße", "B"]), 0),
                9 => _ = store.set_bool(sheet, row, column, r.next(2) == 0, 0),
                10 => _ = store.set_formula(sheet, row, column, r.of(&["=1/0", "=NA()", "=\"\"", "=1+1", "=A1"]), 0),
                _ => {}
            }
        }
    }
    store.set_formula(sheet, 0, 13, "=SEQUENCE(20)/4", 0);
    store.set_formula(sheet, 0, 15, "=IF(SEQUENCE(66,2)>3,SEQUENCE(66,2),\"t\")", 0);
    store.set_named_formula("Named", -1, "={1,2,3;\"a\",#N/A,TRUE}");
    store.set_named_formula("LongSpill", -1, "=SEQUENCE(66,1,5,-1)");
    sheet
}

#[test]
fn challenge_print_arrays() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    for seed in env("CH_FROM", 1)..env("CH_FROM", 1) + env("CH_COUNT", 1000) {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let mut store = CellStore::new();
        store.begin_mutation();
        let d = data(&mut store, &mut r);
        // One alone, or many formulas of one workbook.
        let count = if seed % 3 == 0 { 12 } else { 3 };
        let outs: Vec<_> = (0..count)
            .map(|_| {
                let sheet = store.add_sheet(90, 90);
                let formula = whole(&mut r);
                let is_read = store.set_formula(sheet, 0, 0, &formula, 0);
                (sheet, formula, is_read)
            })
            .collect();
        store.commit_sources();
        for round in 0..2 {
            for (index, (sheet, formula, is_read)) in outs.iter().enumerate() {
                let mut hash = std::hash::DefaultHasher::new();
                let mut filled = 0;
                let mut start = String::new();
                for row in 0..90 {
                    for column in 0..90 {
                        let cell = store.get_cell(*sheet, row, column);
                        let shown = (cell.kind(), cell.num().to_bits(), cell.string());
                        shown.hash(&mut hash);
                        if cell.kind() != 0 {
                            filled += 1;
                            if filled <= 6 {
                                start.push_str(&format!("{} {:?};", cell.num(), shown.2));
                            }
                        }
                    }
                }
                println!("@@ {seed}.{index}.{round} {is_read:?} {filled} {:016x} {start} {formula}", hash.finish());
            }
            store.set_number(d, 1, 0, 4.0, 0);
            store.set_string(d, 2, 1, "x", 0);
            store.commit_sources();
        }
    }
}

/// Three formulas that the PR changed against develop, beside their written-out forms.
#[test]
fn challenge_three_changed() {
    for (seed, x, y, around, cells) in [
        (902_382_u64, "IF(D!F61:H68,ROW(D!A1:A10),)", "INDEX(D!A1:C9,ROW(D!A3:A3),D!A1)", "TEXTJOIN(\"|\",FALSE,IFERROR(TEXT(@,{\"0\",\"0.00\"}),\"E\"))", [(0, 0), (2, 0), (2, 1), (2, 2)]),
        (906_530, "CHOOSEROWS(D!A85:B96,{1;9;10;11;12})", "INDEX(D!A1:C9,(D!A1:A1<D!A1),D!G4:G4)", "TEXTJOIN(\"|\",FALSE,IFERROR(@,\"E\"))", [(0, 0), (3, 6), (0, 1), (0, 2)]),
        (918_795, "ROW(D!A1:A65)", "INDEX(D!A1:C9,D!D86:D86,D!E1:E1)", "SUM(MOD(@,ROW(D!A3:A3)))", [(85, 3), (0, 4), (0, 0), (0, 1)]),
    ] {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let mut store = CellStore::new();
        store.begin_mutation();
        let d = data(&mut store, &mut r);
        let out = store.add_sheet(90, 90);
        let named = |body: &str| around.replace('@', body);
        let formulas = [
            ("name", named(&format!("LET(x,{x},y,{y},IF(ISERROR(x),y,x))"))),
            ("only y a name", named(&format!("LET(y,{y},IF(ISERROR({x}),y,{x}))"))),
            ("only x a name", named(&format!("LET(x,{x},IF(ISERROR(x),{y},x))"))),
            ("written", named(&format!("IF(ISERROR({x}),{y},{x})"))),
            ("rows of y", format!("ROWS({y})*100+COLUMNS({y})")),
            ("rows of x", format!("ROWS({x})*100+COLUMNS({x})")),
            ("rows of both", format!("ROWS(IF(ISERROR({x}),{y},{x}))*100+COLUMNS(IF(ISERROR({x}),{y},{x}))")),
            ("rows, name", format!("LET(x,{x},y,{y},ROWS(IF(ISERROR(x),y,x))*100+COLUMNS(IF(ISERROR(x),y,x)))")),
        ];
        for (at, (_, formula)) in formulas.iter().enumerate() {
            store.set_formula(out, at, 0, &format!("={formula}"), 0);
        }
        store.commit_sources();
        let shown = |sheet: u32, row: usize, column: usize| {
            let cell = store.get_cell(sheet, row, column);
            format!("{}:{}", cell.kind(), cell.string().map_or_else(|| cell.num().to_string(), |text| text.to_string()))
        };
        println!("## seed {seed}, cells {:?}", cells.map(|(row, column)| format!("{row},{column}={}", shown(d, row, column))));
        for (at, (what, _)) in formulas.iter().enumerate() {
            println!("##   {what}: {}", shown(out, at, 0).chars().take(150).collect::<String>());
        }
    }
}

/// Each element of a volatile function has a number of its own, also over equal rows.
#[test]
fn challenge_random_numbers() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(200, 200);
    store.set_sheet_name(sheet, "d", "D");
    for formula in [
        "=COUNT(UNIQUE(RANDBETWEEN({1;1;1;1},1000000000)))",
        "=COUNT(UNIQUE(RANDBETWEEN(Z1:Z40,1000000000)))",
        "=COUNT(UNIQUE(RANDBETWEEN(ROW(Z1:Z40)*0,1000000000)))",
        "=COUNT(UNIQUE(RANDBETWEEN(ROW(Z1:Z40),1000000000)))",
        "=COUNT(UNIQUE(RANDBETWEEN(Z1:Z70,1000000000)))",
        "=COUNT(UNIQUE(RANDBETWEEN(Z1:AC10,1000000000)))",
        "=COUNT(UNIQUE(IF(Z1:Z40=0,RANDBETWEEN(Z1:Z40,1000000000),0)))",
        "=COUNT(UNIQUE(MAP(Z1:Z40,LAMBDA(x,RAND()))))",
        "=COUNT(UNIQUE(MAP(Z1:Z40,LAMBDA(x,IF(x=0,RAND(),1)))))",
        "=COUNT(UNIQUE(IF(Z1:Z40=0,RANDARRAY(40),0)))",
        "=COUNT(UNIQUE(IF({1;1;1},RAND(),0)))",
    ] {
        store.set_formula(sheet, 0, 0, formula, 0);
        store.commit_sources();
        println!("@@ random {formula} {}", store.get_cell(sheet, 0, 0).num());
    }
}

/// How many different numbers an array of random numbers has.
#[test]
fn challenge_print_random_columns() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(200, 200);
    store.set_sheet_name(sheet, "d", "D");
    for (array, count) in [
        // Small arrays that end in equal rows: these stay in blocks.
        ("SORT(Z1:AB3)*0", 9),
        ("SORT(D!Z190:AB205)", 48),
        ("SORT(D!Z190:Z205)", 16),
        ("TOCOL(D!Z195:AB205)", 33),
        ("SORT(D!Z190:Z205)*COLUMN(A1:C1)*0", 48),
        ("SORTBY(D!Z195:AB205,D!A195:A205)", 33),
        ("IF(Z1:AB3=0,0)", 9),
        ("IF(Z1:AG8=0,0)", 64),
        ("IF(Z1:AG9=0,0)", 72),
        ("Z1:AB3*1", 9),
        ("Z1:AG8*1", 64),
        ("Z1:AG1*1", 8),
        ("Z1:AG9*1", 72),
        ("ROW(Z1:Z3)*0+COLUMN(Z1:AB1)*0", 9),
        ("ROW(Z1:Z9)*COLUMN(Z1:AG1)*0", 72),
        ("EXPAND(0,3,3,0)", 9),
        ("EXPAND(0,9,9,0)", 81),
        ("IF({1,1,1},0)", 3),
        ("SEQUENCE(3,3,0,0)", 9),
        ("SEQUENCE(9,9,0,0)", 81),
        ("SEQUENCE(1,9,0,0)", 9),
        ("SEQUENCE(1,90,0,0)", 90),
        ("ROW(Z1:Z3)", 3),
        ("ROW(Z1:Z65)", 65),
    ] {
        for formula in [
            format!("=ROWS(UNIQUE(TOCOL(RANDBETWEEN({array},1000000000))))"),
            format!("=ROWS(UNIQUE(TOCOL(RANDBETWEEN(0,1000000000+{array}))))"),
            format!("=ROWS(UNIQUE(TOCOL(RANDBETWEEN({array},IF({array}<999,1000000000)))))"),
        ] {
            store.set_formula(sheet, 0, 0, &formula, 0);
            store.commit_sources();
            let cell = store.get_cell(sheet, 0, 0);
            let mark = if cell.num() == f64::from(count) { "" } else { "  <-- WRONG" };
            println!("@@ columns {formula} {} {:?} of {count}{mark}", cell.num(), cell.string());
        }
    }
}

/// Prints the formulas of one workbook, each calculated alone.
#[test]
fn challenge_name_formula() {
    let Some(seed) = std::env::var("CH_SEED").ok().and_then(|v| v.parse::<u64>().ok()) else {
        return;
    };
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    for _ in 0..5 {
        r.next(2);
    }
    let mut store = CellStore::new();
    data(&mut store, &mut r);
    store.commit_sources();
    let sheet = store.add_sheet(90, 90);
    for _ in 0..if seed % 3 == 0 { 12 } else { 3 } {
        let formula = whole(&mut r);
        println!("@@ calculating {formula}");
        store.set_formula(sheet, 0, 0, &formula, 0);
        store.commit_sources();
    }
}
