//! Throwaway: after each edit of a sheet that lives on, every cell shows what a new store with the
//! same contents shows.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, set_hook, take_hook, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use crate::store::CellStore;

const ROWS: usize = 18;
const COLUMNS: usize = 12;
/// Contents stand in the first rows and columns, so spills meet each other.
const USED_ROWS: usize = 9;
const USED_COLUMNS: usize = 7;

/// With `limit`, formulas read only the columns before it: such a sheet has no loop.
pub(crate) struct Rng(pub(crate) u64, pub(crate) usize, pub(crate) bool, pub(crate) bool);
impl Rng {
    pub(crate) fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % n as u64) as usize
    }
    pub(crate) fn of<'t>(&mut self, list: &[&'t str]) -> &'t str {
        list[self.next(list.len())]
    }
}

/// Sheet, row and column with what is typed there; the sheet 9 is a name, the row says which.
pub(crate) type Typed = (u32, usize, usize, String);
pub(crate) type Edit = Vec<Typed>;

const NAMES: [&str; 4] = ["Area", "Grows", "Filled", "One"];

thread_local! {
    /// Where each lane stands on the sheet.
    static LANES: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(crate) fn mix_lanes(r: &mut Rng) {
    let mut lanes: Vec<usize> = (0..COLUMNS).collect();
    if r.2 || r.3 {
        for index in (1..9).rev() {
            lanes.swap(index, r.next(index + 1));
        }
    }
    LANES.with(|all| *all.borrow_mut() = lanes);
}

pub(crate) fn is_mixed() -> bool {
    LANES.with(|all| all.borrow().iter().enumerate().any(|(lane, &column)| lane != column))
}

pub(crate) fn lane_column(lane: usize) -> usize {
    LANES.with(|all| all.borrow()[lane])
}

pub(crate) fn lane(lane: usize) -> char {
    letter(lane_column(lane))
}

pub(crate) fn letter(column: usize) -> char {
    char::from(b'A' + column as u8)
}

pub(crate) fn at(r: &mut Rng) -> (usize, usize) {
    {
        let limit = r.1.max(1);
        (r.next(USED_ROWS), r.next(limit))
    }
}

pub(crate) fn sheet(r: &mut Rng) -> &'static str {
    r.of(&["", "", "", "", "S!", "T!"])
}

pub(crate) fn cell(r: &mut Rng) -> String {
    let (row, column) = at(r);
    format!("{}{}{}", sheet(r), lane(column), row + 1)
}

pub(crate) fn size(r: &mut Rng) -> String {
    match r.next(5) {
        0 | 1 => format!("{}", 1 + r.next(4)),
        2 => format!("COUNT({})", range(r)),
        _ => format!("MIN(4,ABS(N({})))+1", cell(r)),
    }
}

pub(crate) fn range(r: &mut Rng) -> String {
    let (row, column) = at(r);
    let (height, mut width) = (r.next(5), r.next(3));
    if r.2 {
        width = if is_mixed() { 0 } else { width.min(r.1.max(1) - 1 - column) };
    }
    let (first, last) = (lane(column), lane(column + width));
    let s = sheet(r);
    let form = r.next(16);
    let form = if r.2 && (form == 11 || form > 13 && r.1 < 3) { 0 } else { form };
    match form {
        0..=6 => format!("{s}{first}{}:{last}{}", row + 1, row + 1 + height),
        7 => format!("{s}{first}{}:.{last}{}", row + 1, row + 5 + height),
        8 => format!("{s}{first}{}.:.{last}{}", row + 1, row + 5 + height),
        9 if r.next(12) == 0 => format!("{s}{first}:{last}"),
        9 => format!("{s}{first}{}.:{last}{}", row + 1, row + 5 + height),
        10 => format!("{s}{first}:.{last}"),
        11 => format!("{s}{}:{}", row + 1, row + 1 + r.next(2)),
        12 | 13 => format!("{s}{first}{}#", row + 1),
        _ => r.of(&NAMES).to_owned(),
    }
}

pub(crate) fn runtime(r: &mut Rng) -> String {
    let (row, column) = at(r);
    match r.next(7) {
        0 => format!("OFFSET({},{},{})", cell(r), r.next(3), if r.2 { 0 } else { r.next(2) }),
        1 => format!("OFFSET({},0,0,{},{})", cell(r), size(r), if r.2 { 1 } else { 1 + r.next(2) }),
        2 => format!("OFFSET({},ABS(N({})),0)", cell(r), cell(r)),
        3 => format!("INDIRECT(\"{}{}\")", lane(column), row + 1),
        4 => format!("INDIRECT(\"{}{}:{}\"&({}))", lane(column), row + 1, lane(if r.2 { column } else { column + 1 }), size(r)),
        5 => format!("INDIRECT(\"{}{}#\")", lane(column), row + 1),
        _ => format!("INDIRECT(\"{}\"&({}))", lane(column), size(r)),
    }
}

pub(crate) fn source(r: &mut Rng) -> String {
    match r.next(6) {
        0 => runtime(r),
        _ => range(r),
    }
}

/// A sum over a few cells, through a reference that only the calculation knows or a written one.
pub(crate) fn part(r: &mut Rng) -> String {
    let (row, column) = at(r);
    let area = format!("{}{}{}:{}{}", sheet(r), lane(column), row + 1, lane(column), row + 2 + r.next(3));
    match r.next(5) {
        0 => format!("SUM({area})"),
        1 => format!("COUNT(INDIRECT(\"{area}\"))"),
        2 => format!("SUM(OFFSET({}{},{},0,3,1))", lane(column), row + 1, r.next(2)),
        _ => format!("SUM(INDIRECT(\"{area}\"))"),
    }
}

/// Spills whose size hangs on other spills, so that they change more than once in a calculation.
pub(crate) fn swinging(r: &mut Rng) -> String {
    let base = r.next(8);
    let parts: Vec<String> = (0..1 + r.next(3)).map(|_| part(r)).collect();
    let count = format!("MAX(1,MIN(8,{base}+{}))", parts.join("+"));
    match r.next(5) {
        0 => format!("SEQUENCE({count})*0"),
        1 => format!("IF(SEQUENCE({count})>1,\"\",1)"),
        _ => format!("SEQUENCE({count})"),
    }
}

/// How many cells of an area are filled, asked in many ways, as a value or as a size.
pub(crate) fn counting(r: &mut Rng) -> String {
    let a = range(r);
    let asked = match r.next(18) {
        0 => format!("ROWS({a})"),
        1 => format!("COUNT({a})"),
        2 => format!("SUBTOTAL(3,{a})"),
        3 => format!("COUNTA({a})"),
        4 => format!("COUNTBLANK({a})"),
        5 => format!("IFERROR(MEDIAN({a}),0)"),
        6 => format!("SUMSQ({a})"),
        7 => format!("IFERROR(MATCH(9E9,{a}),0)"),
        8 => format!("SUMPRODUCT(--ISBLANK({a}))"),
        9 => format!("IFERROR(ROWS(TRIMRANGE({a})),0)"),
        10 => format!("COUNTIF({a},\"<>\")"),
        11 => format!("COUNTIFS({a},\">0\",{a},\"<9\")"),
        12 => format!("IFERROR(XMATCH(\"\",{a}&\"\"),0)"),
        13 => format!("AGGREGATE(2,6,{a})"),
        14 => format!("IFERROR(LARGE({a},2),0)"),
        15 => format!("LEN(CONCAT({a}))"),
        16 => format!("IFERROR(GCD({a}),0)"),
        _ => format!("IFERROR(STDEV({a}),0)+MAX({a})"),
    };
    if r.next(2) == 0 {
        format!("SEQUENCE(MAX(1,MIN(8,1+ROUND({asked},0))))")
    } else {
        asked
    }
}

pub(crate) fn formula(r: &mut Rng) -> String {
    match r.next(10) {
        0 | 1 => return swinging(r),
        2 | 3 => return counting(r),
        _ => {}
    }
    let a = source(r);
    let b = source(r);
    let c = cell(r);
    let n = size(r);
    match r.next(78) {
        0 => format!("SUM({a})"),
        1 => format!("COUNTA({a})"),
        2 => format!("COUNTBLANK({a})"),
        3 => format!("MATCH({c},{a},0)"),
        4 => format!("MATCH({c},{a})"),
        5 => format!("IFERROR(MATCH(\"x\",{a},0),0)"),
        6 => format!("XMATCH({c},{a},0,-1)"),
        7 => format!("LOOKUP(9E9,{a})"),
        8 => format!("LOOKUP(2,1/({a}<>\"\"),{a})"),
        9 => format!("VLOOKUP({c},{a},1,FALSE)"),
        10 => format!("XLOOKUP({c},{a},{b},\"none\")"),
        11 => format!("INDEX({a},{n})"),
        12 => format!("INDEX({a},{n},1)"),
        13 => format!("INDEX({a},0,1)"),
        14 => format!("SUMIF({a},\">1\")"),
        15 => format!("SUMIF({a},\">1\",{b})"),
        16 => format!("COUNTIF({a},{c})"),
        17 => format!("SUMIFS({a},{a},\"<>\")"),
        18 => format!("SUMPRODUCT(--({a}<>\"\"))"),
        19 => format!("MAX({a})+MIN({b})"),
        20 => format!("TEXTJOIN(\",\",TRUE,{a})"),
        21 => format!("AGGREGATE(9,6,{a})"),
        22 => format!("SUBTOTAL(103,{a})"),
        23 => format!("ISBLANK({c})"),
        24 => format!("IF({c}=\"\",0,{c})"),
        25 => format!("IF({c}>1,{a},0)"),
        26 => format!("IF(SUM({a})>3,{c},{n})"),
        27 => format!("IFERROR({c}+1,COUNT({a}))"),
        28 => format!("CHOOSE({n},{c},SUM({a}),COUNTA({b}))"),
        29 => format!("ROWS({a})*10+COLUMNS({a})"),
        30..=33 => format!("SEQUENCE({n})"),
        34 => format!("SEQUENCE({n},2)"),
        35 => format!("SEQUENCE(1,{n})"),
        36 | 37 => format!("{a}*2"),
        38 => format!("{a}&\"\""),
        39 => format!("FILTER({a},{a}<>\"\",\"none\")"),
        40 => format!("SORT({a})"),
        41 => format!("UNIQUE({a})"),
        42 => format!("TAKE({a},{n})"),
        43 => format!("DROP({a},1)"),
        44 => format!("TRIMRANGE({a})"),
        45 => format!("ROWS(TRIMRANGE({a}))"),
        46 => format!("TOCOL({a},1)"),
        47 => format!("TRANSPOSE({a})"),
        48 => format!("VSTACK({a},{c})"),
        49 => format!("EXPAND({c},{n},1,0)"),
        50 => format!("SUM(TRIMRANGE({a}))"),
        51 => format!("COUNTA(TRIMRANGE({a},2))"),
        52..=54 => runtime(r),
        55 => format!("SUM({})", runtime(r)),
        56 => format!("COUNTA({})", runtime(r)),
        57 => format!("{c}+1"),
        58 => format!("{c}&\"\""),
        59 => c,
        60 => a,
        61 => format!("LET(x,{a},IF(COUNT(x)>1,x,{c}))"),
        62 => format!("SUM(MAP({a},LAMBDA(x,IF(ISNUMBER(x),x,1))))"),
        63 => format!("BYROW({a},LAMBDA(w,COUNTA(w)))"),
        64 => format!("REDUCE(0,{a},LAMBDA(s,x,s+N(x)))"),
        65 => format!("AND({a})"),
        66 => format!("SUM({a},{b})"),
        67 => format!("SUM({c}:{c})"),
        68 => format!("SUM({c}:INDEX({},{n},1))", range(r)),
        69 => format!("LARGE({a},{n})"),
        70 => format!("FREQUENCY({a},{b})"),
        71 => format!("COUNTIFS({a},\"\")"),
        72 => format!("ISREF({a})&TYPE({c})"),
        73 => format!("GROUPBY({a},{a},SUM)"),
        74 => format!("AVERAGE({a})"),
        75 => format!("ISFORMULA({c})&IFERROR(FORMULATEXT({c}),\"\")"),
        76 => format!("DSUM({a},1,{b})"),
        _ => format!("CONCAT({a})"),
    }
}

/// What is typed into `column`.
pub(crate) fn typed(r: &mut Rng, column: usize) -> String {
    if r.2 {
        r.1 = column;
        if column == 0 {
            return match r.next(3) {
                0 => format!("=SEQUENCE({})", 1 + r.next(5)),
                _ => (r.next(8) as i64 - 3).to_string(),
            };
        }
    }
    if r.next(6) == 0 {
        return format!("=SEQUENCE({},1,0,{})", 2 + r.next(2), [-4, -2, 1, 2, 4][r.next(5)]);
    }
    match r.next(12) {
        0..=2 => r.next(6).to_string(),
        3 => r.of(&["-1", "0", "0.5", "7"]).to_owned(),
        4 => r.of(&["'x", "'", "'3", "TRUE"]).to_owned(),
        _ => format!("={}", formula(r)),
    }
}

pub(crate) fn name(r: &mut Rng) -> Typed {
    if r.2 {
        r.1 = 2;
    }
    let which = r.next(NAMES.len());
    let source = match r.next(5) {
        0 => format!("=OFFSET(S!$A$1,0,0,COUNT(S!${0}:${0})+1,1)", {
            let limit = r.1.max(1);
            lane(r.next(limit))
        }),
        1 => {
            let (row, column) = at(r);
            format!("=S!${}${}#", lane(column), row + 1)
        }
        2 => {
            let (row, column) = at(r);
            format!("=S!${}${}", lane(column), row + 1)
        }
        _ => {
            let (row, column) = at(r);
            format!("={}${}${}:${}${}", r.of(&["S!", "S!", "T!"]), lane(column), row + 1, lane(if is_mixed() { column } else { column + 1 }), row + 1 + r.next(5))
        }
    };
    (9, which, 0, source)
}

pub(crate) fn place(r: &mut Rng) -> (usize, usize) {
    (r.next(USED_ROWS), r.next(USED_COLUMNS))
}

/// Spills with sums in their second and third cell, spills whose size hangs on those cells, and
/// readers of the cells that come and go. The columns stand in any order.
pub(crate) fn aimed(r: &mut Rng, is_first: bool) -> Edit {
    let step = |r: &mut Rng| [-5, -4, -3, -2, -1, 1, 2, 3, 4, 5][r.next(10)];
    let source = |r: &mut Rng| match r.next(8) {
        0 => format!("=SEQUENCE({},1,{},{})", 1 + r.next(3), r.next(3), step(r)),
        1 => String::new(),
        2 => format!("=SEQUENCE(2,1,0,{})*{}{}", step(r), lane(r.next(2)), 9),
        _ => format!("=SEQUENCE({},1,0,{})", 2 + r.next(2), step(r)),
    };
    // Lanes 0 to 2 are sources, 3 and 4 swing, 5 to 8 read.
    let part = |r: &mut Rng, lanes: usize| {
        let from = r.next(lanes);
        let area = format!("{}{}:{0}{}", lane(from), 2 + r.next(2), 3);
        match r.next(6) {
            0 => format!("SUM({area})"),
            1 => format!("N(OFFSET({}1,{},0))", lane(from), 1 + r.next(2)),
            2 => format!("SUM(OFFSET({}1,1,0,2,1))", lane(from)),
            3 => format!("COUNT(INDIRECT(\"{area}\"))"),
            _ => format!("SUM(INDIRECT(\"{area}\"))"),
        }
    };
    let swing = |r: &mut Rng, lanes: usize| {
        let parts: Vec<String> = (0..1 + r.next(3)).map(|_| part(r, lanes)).collect();
        let count = format!("MAX(1,MIN(9,{}+{}))", 1 + r.next(8), parts.join("+"));
        match r.next(8) {
            0 => format!("=IF(SEQUENCE({count})>2,\"\",1)"),
            1 => format!("=SEQUENCE({count})&\"\""),
            2 => format!("=SEQUENCE({count},1,0,0)"),
            _ => format!("=SEQUENCE({count})"),
        }
    };
    let reader = |r: &mut Rng, to: usize| {
        let from = 3 + r.next(to - 3);
        let (first, last) = (2 + r.next(7), 9 + r.next(4));
        let last = if r.next(2) == 0 { first + 1 } else { last };
        let l = lane(from);
        let area = match r.next(9) {
            0 => format!("{l}{first}:.{l}{last}"),
            1 => format!("{l}{first}.:{l}{last}"),
            2 => format!("{l}{first}.:.{l}{last}"),
            3 => format!("INDIRECT(\"{l}{first}:{l}{last}\")"),
            4 => format!("OFFSET({l}{first},0,0,{},1)", last - first + 1),
            5 => format!("{l}1#"),
            _ => format!("{l}{first}:{l}{last}"),
        };
        let a = area.as_str();
        let asked = match r.next(44) {
            0 => format!("IFERROR(ROWS({a}),0)"),
            1 => format!("COUNT({a})"),
            2 => format!("SUBTOTAL({},{a})", r.of(&["2", "3", "9", "103", "109", "4"])),
            3 => format!("COUNTA({a})"),
            4 => format!("COUNTBLANK({a})"),
            5 => format!("IFERROR(MEDIAN({a}),0)"),
            6 => format!("SUMSQ({a})/9"),
            7 => format!("IFERROR(MATCH(9E9,{a}),0)"),
            8 => format!("SUMPRODUCT(--ISBLANK({a}))"),
            9 => format!("IFERROR(ROWS(TRIMRANGE({a})),0)"),
            10 => format!("COUNTIF({a},\"<>\")"),
            11 => format!("COUNTIFS({a},\">0\",{a},\"<9\")"),
            12 => format!("IFERROR(XMATCH(\"\",{a}&\"\"),0)"),
            13 => format!("AGGREGATE({},6,{a})", r.of(&["2", "3", "4", "9"])),
            14 => format!("IFERROR(LARGE({a},2),0)"),
            15 => format!("LEN(CONCAT({a}))"),
            16 => format!("IFERROR(GCD({a}),0)"),
            17 => format!("IFERROR(STDEV({a}),0)"),
            18 => format!("MAX({a})"),
            19 => format!("SUM({a})/3"),
            20 => format!("IFERROR(AVERAGE({a}),0)"),
            21 => format!("IFERROR(MODE({a},{a}),0)"),
            22 => format!("DEVSQ({a})"),
            23 => format!("IFERROR(LOOKUP(9E9,{a}),0)"),
            24 => format!("IFERROR(VLOOKUP({},{a},1,FALSE),0)", 1 + r.next(9)),
            25 => format!("IFERROR(XLOOKUP({},{a},{a},0,-1),0)", 1 + r.next(9)),
            26 => format!("SUMIF({a},\">1\")/4"),
            27 => format!("LEN(TEXTJOIN(\",\",TRUE,{a}))"),
            28 => format!("ROWS(FILTER({a},{a}<>\"\",0))"),
            29 => format!("ROWS(UNIQUE({a}))"),
            30 => format!("IFERROR(ROWS(TOCOL({a},1)),0)"),
            31 => format!("IFERROR(PERCENTILE({a},0.5),0)"),
            32 => format!("IFERROR(RANK({},{a}),0)", 1 + r.next(9)),
            33 => format!("IFERROR(SLOPE({a},{a}),0)"),
            34 => format!("SUM(MAP({a},LAMBDA(x,--ISBLANK(x))))"),
            35 => format!("IFERROR(SUMXMY2({a},{a}+1),0)"),
            36 => format!("COUNT(INDEX({a},{}))", 1 + r.next(3)),
            37 => format!("IFERROR(NPV(0.1,{a}),0)"),
            38 => format!("SUM(N({a}))+IFERROR(PRODUCT({a}),0)/99"),
            39 => format!("IF(OR({a}),1,0)+COUNTIF({a},\"\")"),
            40 => format!("IF({l}{first}=\"\",3,1)"),
            41 => format!("ISBLANK({l}{first})*2"),
            42 => format!("IFERROR(FORECAST(3,{a},{a}),0)"),
            _ => format!("MIN({a})+IFERROR(QUARTILE({a},1),0)"),
        };
        if r.next(3) == 0 {
            format!("={asked}")
        } else {
            format!("=SEQUENCE(MAX(1,MIN(9,1+ROUND({asked},0))))")
        }
    };
    let one = |r: &mut Rng, column: usize| match column {
        0..=2 => source(r),
        3 => swing(r, 3),
        4 => swing(r, 4),
        _ => reader(r, column),
    };
    if is_first {
        let mut first = Edit::new();
        for column in 0..9 {
            let text = one(r, column);
            if r.next(9) > 0 {
                first.push((0, 0, lane_column(column), text));
            }
        }
        return first;
    }
    match r.next(8) {
        0 => vec![(0, 1 + r.next(9), lane_column(3 + r.next(2)), r.of(&["", "", "5", "'x"]).to_owned())],
        1 | 2 => {
            let (one, other) = (r.next(3), r.next(3));
            let texts = [source(r), source(r)];
            vec![(0, 0, lane_column(one), texts[0].clone()), (0, 0, lane_column(other), texts[1].clone())]
        }
        3..=5 => {
            let column = r.next(3);
            vec![(0, 0, lane_column(column), source(r))]
        }
        6 => vec![(0, 8, lane_column(r.next(2)), r.next(3).to_string())],
        _ => {
            let column = r.next(9);
            vec![(0, 0, lane_column(column), one(r, column))]
        }
    }
}

pub(crate) fn edit(r: &mut Rng, is_first: bool) -> Edit {
    if r.3 {
        return aimed(r, is_first);
    }
    let mut made = any_edit(r, is_first);
    for typed in &mut made {
        if typed.0 != 9 {
            typed.2 = lane_column(typed.2);
        }
    }
    made
}

pub(crate) fn any_edit(r: &mut Rng, is_first: bool) -> Edit {
    if is_first {
        let mut first: Edit = (0..NAMES.len()).map(|which| (9, which, 0, name(r).3)).collect();
        for _ in 0..6 + r.next(14) {
            let (row, column) = place(r);
            first.push((u32::from(r.next(5) == 0), row, column, typed(r, column)));
        }
        return first;
    }
    let sheet = u32::from(r.next(6) == 0);
    let (row, column) = place(r);
    match r.next(12) {
        0..=2 => vec![(sheet, row, column, r.next(6).to_string())],
        3 | 4 => vec![(sheet, row, column, String::new())],
        5 | 6 => vec![(sheet, row, column, typed(r, column))],
        7 => (0..2 + r.next(3)).map(|step| (sheet, (row + step) % USED_ROWS, column, typed(r, column))).collect(),
        8 => (0..2 + r.next(4)).map(|step| (sheet, (row + step) % USED_ROWS, column, String::new())).collect(),
        9 => vec![(sheet, row, column, String::new()), (sheet, column, row.min(USED_COLUMNS - 1), typed(r, row.min(USED_COLUMNS - 1)))],
        10 => vec![name(r)],
        _ => vec![(sheet, row, column, format!("=SEQUENCE({},{})", 1 + r.next(5), 1 + r.next(2)))],
    }
}

pub(crate) fn enter(store: &mut CellStore, edit: &[Typed]) {
    store.begin_mutation();
    for (sheet, row, column, text) in edit {
        let (sheet, row, column) = (*sheet, *row, *column);
        if sheet == 9 {
            store.set_named_formula(NAMES[row], -1, text);
        } else if text.is_empty() {
            store.clear_cell(sheet, row, column, 0);
        } else if text.starts_with('=') {
            store.set_formula(sheet, row, column, text, 0);
        } else if let Some(text) = text.strip_prefix('\'') {
            store.set_string(sheet, row, column, text, 0);
        } else if text == "TRUE" {
            store.set_bool(sheet, row, column, true, 0);
        } else {
            store.set_number(sheet, row, column, text.parse().unwrap(), 0);
        }
    }
    store.commit_sources();
}

pub(crate) fn empty() -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s", "S"), ("t", "T")] {
        let sheet = store.add_sheet(COLUMNS, ROWS);
        store.set_sheet_name(sheet, id, name);
    }
    store
}

pub(crate) type Shown = BTreeMap<(u32, usize, usize), String>;

pub(crate) fn shown(store: &CellStore) -> Shown {
    let mut all = Shown::new();
    for sheet in 0..2 {
        for row in 0..store.row_count(sheet) {
            for column in 0..store.col_count(sheet) {
                let cell = store.get_cell(sheet, row, column);
                if cell.kind() != 0 {
                    let number = if cell.num() == 0.0 { 0.0 } else { cell.num() };
                    all.insert((sheet, row, column), format!("{}/{number}/{}", cell.kind(), cell.string().unwrap_or_default()));
                }
            }
        }
    }
    all
}

/// The cells of all loops.
pub(crate) fn loops(store: &mut CellStore) -> BTreeSet<(u32, u32, u32)> {
    let list = store.circular_references();
    let mut cells = BTreeSet::new();
    let mut from = 0;
    while from < list.len() {
        let count = list[from] as usize;
        for cell in list[from + 1..from + 1 + count * 3].chunks(3) {
            cells.insert((cell[0], cell[1], cell[2]));
        }
        from += 1 + count * 3;
    }
    cells
}

struct Difference {
    kind: &'static str,
    text: String,
}

/// Compares after the last edit only.
pub(crate) fn difference(story: &[Edit], is_paged: bool) -> Option<Difference> {
    let run = catch_unwind(AssertUnwindSafe(|| {
        let mut kept = empty();
        if is_paged {
            for data in &mut kept.sheets {
                data.cells.convert_to_local_paged().unwrap();
            }
        }
        for edit in story {
            enter(&mut kept, edit);
        }
        compare(&mut kept, story)
    }));
    run.unwrap_or_else(|_| Some(Difference { kind: "STOPPED", text: String::new() }))
}

pub(crate) fn contents(story: &[Edit]) -> Edit {
    let mut all: BTreeMap<(u32, usize, usize), String> = BTreeMap::new();
    for (sheet, row, column, text) in story.iter().flatten() {
        all.insert((*sheet, *row, *column), text.clone());
    }
    let (names, cells): (Edit, Edit) = all
        .into_iter()
        .filter(|(_, text)| !text.is_empty())
        .map(|((sheet, row, column), text)| (sheet, row, column, text))
        .partition(|typed| typed.0 == 9);
    names.into_iter().chain(cells).collect()
}

pub(crate) fn calculate_again(store: &mut CellStore) {
    for data in &mut store.sheets {
        data.formulas.mark_all_dirty();
    }
    store.graph.invalidate();
    store.recompute_all_sheets();
}

pub(crate) fn unlike(is: &Shown, should: &Shown) -> String {
    let places: BTreeSet<_> = is.keys().chain(should.keys()).copied().collect();
    let none = "blank".to_owned();
    let list: Vec<String> = places
        .into_iter()
        .filter(|at| is.get(at) != should.get(at))
        .take(5)
        .map(|at| format!("{}!{}{} is {} and then {}", ["S", "T"][at.0 as usize], letter(at.2), at.1 + 1, is.get(&at).unwrap_or(&none), should.get(&at).unwrap_or(&none)))
        .collect();
    list.join("; ")
}

pub(crate) fn compare(kept: &mut CellStore, story: &[Edit]) -> Option<Difference> {
    let mut fresh = empty();
    let all = contents(story);
    enter(&mut fresh, &all);
    let (is, should) = (shown(kept), shown(&fresh));
    let has_loop = !loops(kept).is_empty() || !loops(&mut fresh).is_empty();
    if !has_loop {
        // Entered one by one, and calculated twice, it is the same.
        for backwards in [false, true] {
            let mut single = empty();
            let names = all.iter().filter(|typed| typed.0 == 9).count();
            enter(&mut single, &all[..names]);
            let mut cells = all[names..].to_vec();
            if backwards {
                cells.reverse();
            }
            for cell in cells {
                enter(&mut single, &[cell]);
            }
            if loops(&mut single).is_empty() && shown(&single) != should {
                return Some(Difference { kind: "the order of typing decides", text: unlike(&shown(&single), &should) });
            }
        }
        calculate_again(&mut fresh);
        if loops(&mut fresh).is_empty() && shown(&fresh) != should {
            return Some(Difference { kind: "a second calculation changes it", text: unlike(&should, &shown(&fresh)) });
        }
    }
    let (loops_kept, loops_fresh) = (loops(kept), loops(&mut fresh));
    if is == should && loops_kept == loops_fresh {
        return None;
    }

    let places: BTreeSet<_> = is.keys().chain(should.keys()).copied().collect();
    let mut wrong: Vec<_> = places.into_iter().filter(|at| is.get(at) != should.get(at)).collect();
    let kind = match (loops_kept.is_empty(), loops_fresh.is_empty()) {
        (true, true) => "an old value, no loop",
        (false, true) => "a loop that isn't there",
        (true, false) => "a loop is not noticed",
        (false, false) => {
            // Cells of a loop, and those that read one, may differ.
            let seeds: Vec<_> = loops_kept
                .union(&loops_fresh)
                .map(|&(sheet, row, column)| {
                    let row = sheetwrite_base::Row::new(row).unwrap();
                    let col = sheetwrite_base::Col::new(column).unwrap();
                    (sheet, sheetwrite_base::CellPos { row, col })
                })
                .collect();
            let mut near: BTreeSet<(u32, usize, usize)> = BTreeSet::new();
            for store in [&mut *kept, &mut fresh] {
                for (sheet, cell) in store.all_dependents(&seeds) {
                    let (row, column) = (cell.row.index() as usize, cell.col.index() as usize);
                    near.insert((sheet, row, column));
                }
            }
            near.extend(loops_kept.union(&loops_fresh).map(|&(s, r, c)| (s, r as usize, c as usize)));
            let filled_by = |store: &CellStore, &(sheet, row, column): &(u32, usize, usize)| {
                let anchor = (store.spill_anchor_row(sheet, row, column), store.spill_anchor_col(sheet, row, column));
                (sheet, anchor.0 as usize, anchor.1 as usize)
            };
            wrong.retain(|cell| !near.contains(cell) && !near.contains(&filled_by(kept, cell)) && !near.contains(&filled_by(&fresh, cell)));
            if wrong.is_empty() {
                "only in or behind a loop"
            } else {
                "beside a loop"
            }
        }
    };
    let list: Vec<String> = wrong
        .iter()
        .take(5)
        .map(|at| {
            let none = "blank".to_owned();
            format!("{}!{}{} is {} should be {}", ["S", "T"][at.0 as usize], letter(at.2), at.1 + 1, is.get(at).unwrap_or(&none), should.get(at).unwrap_or(&none))
        })
        .collect();
    calculate_again(kept);
    let again = if shown(kept) == should { "a full calculation repairs it" } else { "a full calculation does NOT repair it" };
    Some(Difference {
        kind,
        text: format!("{}; loops kept {loops_kept:?} fresh {loops_fresh:?}; {again}", list.join("; ")),
    })
}

pub(crate) fn shrink(mut story: Vec<Edit>, is_paged: bool, kind: &str) -> Vec<Edit> {
    let is_same = |story: &[Edit]| difference(story, is_paged).is_some_and(|found| found.kind == kind);
    let mut is_smaller = true;
    while is_smaller {
        is_smaller = false;
        let mut index = 0;
        while index < story.len() {
            let mut fewer = story.clone();
            fewer.remove(index);
            if is_same(&fewer) {
                story = fewer;
                is_smaller = true;
            } else {
                index += 1;
            }
        }
        for index in 0..story.len() {
            let mut part = 0;
            while part < story[index].len() {
                let mut fewer = story.clone();
                fewer[index].remove(part);
                if is_same(&fewer) {
                    story = fewer;
                    is_smaller = true;
                } else {
                    part += 1;
                }
            }
        }
    }
    story
}

pub(crate) fn told(story: &[Edit]) -> String {
    let edits: Vec<String> = story
        .iter()
        .map(|edit| {
            let cells: Vec<String> = edit
                .iter()
                .map(|(sheet, row, column, text)| match sheet {
                    9 => format!("name {} {text}", NAMES[*row]),
                    _ => format!("{}!{}{} {}", ["S", "T"][*sheet as usize], letter(*column), row + 1, if text.is_empty() { "(clear)" } else { text }),
                })
                .collect();
            cells.join(" | ")
        })
        .collect();
    format!("     {}", edits.join("\n     "))
}

#[test]
pub(crate) fn challenge_edits_leave_no_old_value() {
    let read = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (from, count, steps, most) = (read("CH_FROM", 1), read("CH_COUNT", 2000), read("CH_STEPS", 12), read("CH_MOST", 6));
    let last: Arc<Mutex<String>> = Arc::default();
    let seen = Arc::clone(&last);
    let old = take_hook();
    set_hook(Box::new(move |info| {
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        *seen.lock().unwrap() = place;
    }));
    let mut kinds: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let (mut edits, mut with_loops, mut formulas) = (0_u64, 0_u64, 0_u64);
    let mut slowest = (std::time::Duration::ZERO, 0, 0);
    let mut slowest_story = String::new();
    let mut slowest_sheet = (std::time::Duration::ZERO, 0);
    for seed in from..from + count {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, USED_COLUMNS, seed % 4 != 0, seed % 2 == 0);
        for _ in 0..5 {
            r.next(2);
        }
        mix_lanes(&mut r);
        let is_paged = seed % 3 == 0;
        let begun = std::time::Instant::now();
        let mut story: Vec<Edit> = Vec::new();
        let mut kept = empty();
        if is_paged {
            for data in &mut kept.sheets {
                data.cells.convert_to_local_paged().unwrap();
            }
        }
        for step in 0..steps {
            r.1 = USED_COLUMNS;
            let next = edit(&mut r, step == 0);
            formulas += next.iter().filter(|typed| typed.3.starts_with('=')).count() as u64;
            story.push(next);
            edits += 1;
            let run = catch_unwind(AssertUnwindSafe(|| {
                let start = std::time::Instant::now();
                enter(&mut kept, story.last().unwrap());
                if start.elapsed() > slowest.0 {
                    slowest = (start.elapsed(), seed, step);
                    slowest_story = told(&story);
                }
                let has_loops = !loops(&mut kept).is_empty();
                let is = compare(&mut kept, &story);
                (has_loops, is)
            }));
            let found = match run {
                Ok((has_loops, found)) => {
                    with_loops += u64::from(has_loops);
                    found
                }
                Err(_) => Some(Difference { kind: "STOPPED", text: last.lock().unwrap().clone() }),
            };
            let Some(found) = found else { continue };
            let key = if found.kind == "STOPPED" { format!("STOPPED {}", found.text) } else { found.kind.to_owned() };
            let entry = kinds.entry(key.clone()).or_insert((0, seed));
            entry.0 += 1;
            if entry.0 <= most && found.kind != "only in or behind a loop" {
                let small = shrink(story.clone(), is_paged, found.kind);
                let end = difference(&small, is_paged).map(|found| found.text).unwrap_or_default();
                println!("== {key}, seed {seed} step {step} paged {is_paged}\n   {}\n{}", if end.is_empty() { found.text } else { end }, told(&small));
            }
            break;
        }
        if begun.elapsed() > slowest_sheet.0 {
            slowest_sheet = (begun.elapsed(), seed);
        }
    }
    set_hook(old);
    println!("## slowest edit {slowest:?}, slowest sheet {slowest_sheet:?}\n{}", slowest_story.chars().take(2500).collect::<String>());
    println!("## {count} sheets, {edits} edits compared, {formulas} formulas typed, {with_loops} edits left a loop");
    for (kind, (times, seed)) in &kinds {
        println!("## {times} x {kind}, first in seed {seed}");
    }
}

/// The example of the known fault, as a story: the comparison has to notice it.
#[test]
pub(crate) fn challenge_known_fault_is_noticed() {
    for (name, cells) in [
        ("shrinks", ["=SEQUENCE(7+SUM(INDIRECT(\"C2:C3\"))+SUM(INDIRECT(\"D2:D3\")))", "=SEQUENCE(1+COUNT(A6:A7))", "=SEQUENCE(2,1,0,-4)", "=SEQUENCE(2,1,0,4)"]),
        ("grows", ["=SEQUENCE(3+SUM(INDIRECT(\"C2:C3\"))+SUM(INDIRECT(\"D2:D3\")))", "=SEQUENCE(ROWS(A2:.A14))", "=SEQUENCE(2,1,0,4)", "=SEQUENCE(2,1,0,-2)"]),
    ] {
        let first: Edit = cells.iter().enumerate().map(|(column, text)| (0, 0, column, (*text).to_owned())).collect();
        let found = difference(&[first], false);
        println!("## known fault, {name}: {}", found.map_or("NOT noticed".to_owned(), |found| format!("{}: {}", found.kind, found.text)));
    }
}

/// Small sheets by hand, in each way of typing them, with all their cells.
#[test]
pub(crate) fn challenge_print_small_sheets() {
    let m = |text: &str| format!("=SEQUENCE(MAX(1,MIN(9,{text})))");
    let sheets: Vec<(&str, Vec<(usize, String)>)> = vec![
        ("652", vec![
            (2, "=IF(SEQUENCE(MAX(1,MIN(9,2+SUM(D2:D3)+SUM(INDIRECT(\"D3:D3\"))+COUNT(INDIRECT(\"D2:D3\")))))>2,\"\",1)".into()),
            (0, m("8+N(OFFSET(H1,2,0))+SUM(C2:C3)")),
            (6, m("1+ROUND(COUNTA(C2:C3),0)")),
        ]),
        ("652 without G1", vec![
            (2, "=IF(SEQUENCE(MAX(1,MIN(9,2+SUM(D2:D3)+SUM(INDIRECT(\"D3:D3\"))+COUNT(INDIRECT(\"D2:D3\")))))>2,\"\",1)".into()),
            (0, m("8+N(OFFSET(H1,2,0))+SUM(C2:C3)")),
        ]),
        ("270", vec![(5, m("4+SUM(INDIRECT(\"H3:H3\"))+SUM(E2:E3)+N(OFFSET(E1,1,0))")), (0, m("2+SUM(F2:F3)+N(OFFSET(F1,2,0))")), (6, "=IFERROR(NPV(0.1,F2.:.F3),0)".into())]),
        ("1784", vec![(8, m("6+SUM(OFFSET(H1,1,0,2,1))")), (5, m("6+SUM(I2:I3)+SUM(OFFSET(B1,1,0,2,1))")), (2, "=DEVSQ(I2:I3)".into())]),
        ("two readers", vec![(3, "=SEQUENCE(2+N(OFFSET(H1,2,0)))".into()), (0, "=SEQUENCE(1+SUM(D2:D3))".into()), (6, "=COUNTA(D2:D3)".into())]),
        ("one reader", vec![(3, "=SEQUENCE(2+N(OFFSET(H1,2,0)))".into()), (0, "=SEQUENCE(1+SUM(D2:D3))".into())]),
        ("written only", vec![(3, "=SEQUENCE(2+H3)".into()), (0, "=SEQUENCE(1+SUM(D2:D3))".into()), (6, "=COUNTA(D2:D3)".into())]),
    ];
    for (name, cells) in sheets {
        for paged in [false, true] {
            for how in ["at once", "one by one", "backwards", "at once, again"] {
                let mut store = empty();
                if paged {
                    for data in &mut store.sheets {
                        data.cells.convert_to_local_paged().unwrap();
                    }
                }
                let mut all: Edit = cells.iter().map(|(column, text)| (0, 0, *column, text.clone())).collect();
                all.sort_by_key(|typed| typed.2);
                if how.starts_with("at once") {
                    enter(&mut store, &all);
                } else {
                    if how == "backwards" {
                        all.reverse();
                    }
                    for cell in all {
                        enter(&mut store, &[cell]);
                    }
                }
                if how.ends_with("again") {
                    calculate_again(&mut store);
                }
                let sizes: Vec<String> = cells
                    .iter()
                    .map(|&(column, _)| {
                        let shown: Vec<String> = (0..ROWS)
                            .map(|row| store.get_cell(0, row, column))
                            .take_while(|cell| cell.kind() != 0)
                            .map(|cell| cell.string().unwrap_or_else(|| cell.num().to_string()))
                            .collect();
                        format!("{} {}", letter(column), shown.join(","))
                    })
                    .collect();
                println!("## {name}, pages {paged}, {how}: {}", sizes.join(" | "));
            }
        }
    }
}

/// Two readers of the same cells, which a spill to their right fills in the same calculation.
#[test]
pub(crate) fn challenge_print_pairs() {
    let mut wrong = 0;
    let readers = [
        "SUM(@)", "COUNT(@)", "COUNTA(@)", "MAX(@)", "AVERAGE(@)", "PRODUCT(@)", "MEDIAN(@)", "LARGE(@,1)", "SMALL(@,1)", "PERCENTILE(@,0.5)", "QUARTILE(@,1)", "RANK(2,@)", "MODE(@,@)",
        "STDEV(@)", "SUMSQ(@)", "DEVSQ(@)", "MATCH(2,@,0)", "MATCH(9,@)", "VLOOKUP(2,@,1,FALSE)", "XLOOKUP(2,@,@,-1)", "XMATCH(2,@)", "LOOKUP(9,@)", "COUNTIF(@,2)", "SUMIF(@,\">1\")",
        "COUNTIFS(@,\">1\",@,\"<9\")", "SUMPRODUCT(@,@)", "SUBTOTAL(9,@)", "AGGREGATE(9,6,@)", "COUNTBLANK(@)", "AND(@)", "LEN(CONCAT(@))", "LEN(TEXTJOIN(\",\",TRUE,@))", "SUMXMY2(@,@+1)",
    ];
    for reader in readers {
        for (spill, area) in [("=SEQUENCE(4)", "D2:D4"), ("=SEQUENCE(3+H3)", "D2:D4"), ("=SEQUENCE(4,1,9,-3+H3)", "D2:D3"), ("=IF(SEQUENCE(3+H3)>1,2,\"\")", "D2:D5")] {
            for other in ["", "SUM(@)", "MEDIAN(@)", "MATCH(2,@,0)", "="] {
                let other = if other == "=" { reader } else { other };
                let mut cells = vec![(0, 0, 0, format!("=SEQUENCE(MAX(1,MIN(9,2+N(IFERROR(ROUND({},0),0)))))", reader.replace('@', area))), (0, 0, 3, spill.to_owned())];
                if !other.is_empty() {
                    cells.push((0, 0, 6, format!("=IFERROR({},-9)", other.replace('@', area))));
                }
                let mut together = empty();
                enter(&mut together, &cells);
                let is = shown(&together);
                calculate_again(&mut together);
                let should = shown(&together);
                if is != should {
                    wrong += 1;
                    println!("## pair {reader} and {:14} over {area} of {spill}: {}", if other.is_empty() { "nothing" } else { other }, unlike(&is, &should));
                }
            }
        }
    }
    println!("## pairs: {wrong} wrong");
}
