//! Throwaway: attacks on #2401.

use super::{apply, check, codes};
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

pub(super) struct Rng(pub u64);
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

pub(super) fn col(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break s;
        }
        c = c / 26 - 1;
    }
}

pub(super) fn sheets(rows: usize, columns: usize) -> CellStore {
    let mut store = CellStore::new();
    let a = store.add_sheet(columns, rows);
    store.set_sheet_name(a, "s1", "Data");
    let b = store.add_sheet(columns, rows);
    store.set_sheet_name(b, "s2", "Other");
    store
}

pub(super) fn in_pages(store: &mut CellStore) {
    for data in &mut store.sheets {
        data.cells.convert_to_local_paged().unwrap();
    }
}

/// What somebody sees, without how the sheets are stored.
pub(super) fn seen(store: &CellStore) -> Vec<String> {
    whole_store(store)
        .into_iter()
        .filter(|l| {
            l.contains(" spilled from ") || l.starts_with("objects") || l.starts_with("table")
        })
        .flat_map(|l| {
            if l.starts_with("objects") {
                l.split("{\"type\":").map(|o| format!("object {o}")).collect()
            } else {
                vec![l]
            }
        })
        .collect()
}

pub(super) fn again(store: &mut CellStore) {
    for data in &mut store.sheets {
        data.formulas.mark_all_dirty();
    }
    store.graph.invalidate();
    store.recompute_all_sheets();
}

pub(super) fn differences(a: &[String], b: &[String]) -> String {
    let only = |x: &[String], y: &[String]| {
        let y: std::collections::HashSet<_> = y.iter().collect();
        x.iter()
            .filter(|l| !y.contains(l))
            .take(6)
            .map(|l| l.chars().take(260).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n      ")
    };
    format!("   first: {}\n   second: {}", only(a, b), only(b, a))
}

fn row(r: &mut Rng) -> usize {
    match r.next(8) {
        0..=3 => r.next(12),
        4 => 10 + r.next(5),
        5 => 70 + r.next(12),
        6 => 12 + r.next(60),
        _ => 100 + r.next(250),
    }
}
fn column(r: &mut Rng) -> usize {
    match r.next(6) {
        0..=3 => r.next(6),
        4 => 6 + r.next(4),
        _ => 10 + r.next(20),
    }
}

fn formula(r: &mut Rng) -> String {
    let n = [3, 13, 20, 77, 90, 160][r.next(6)];
    let w = [2, 5, 9, 12, 30][r.next(5)];
    let (c, d) = (r.next(6), r.next(6));
    let (c, d) = (col(c.min(d)), col(c.max(d)));
    let at = format!("{}{}", col(column(r)), row(r) + 1);
    let s = r.of(&["", "", "", "Other!", "Data!"]);
    let k = r.next(9) + 1;
    let name = r.of(&["Far", "Column", "Corner", "Deals", "Deals[a]", "Deals[[#All],[b]]", "Deals[#Headers]"]);
    match r.next(38) {
        30 => format!("=SUM({name})"),
        31 => format!("=ROWS({name})*100+COLUMNS({name})"),
        32 => format!("=COUNTBLANK({name})"),
        33 => format!("=INDEX({name},{k},1)"),
        34 => format!("=VLOOKUP({k},{name},1,FALSE)"),
        35 => format!("=SUM(OFFSET({name},1,0))"),
        36 => format!("=INDEX({name},0,1)"),
        37 => format!("=SUMPRODUCT(--({name}=\\\"\\\"))"),
        0 => format!("=SUM({s}{c}:{c})"),
        1 => format!("=COUNTBLANK({s}{c}:{c})"),
        2 => format!("=ROWS({s}{c}:{c})+COUNTA({s}{c}:{c})"),
        3 => format!("=SUM({s}{c}1:{d}{n})"),
        4 => format!("={s}{at}+1"),
        5 => format!("=OFFSET({s}{c}1,{n},0)"),
        6 => format!("=INDIRECT(\\\"{s}{at}\\\")"),
        7 => format!("=SUM(OFFSET({s}{c}1,0,0,{n},2))"),
        8 => format!("=SUM(INDIRECT(\\\"{s}{c}1:{d}{n}\\\"))"),
        9 => format!("=VLOOKUP({k},{s}$B$1:$E$10,2,FALSE)"),
        10 => format!("=MATCH({k},{s}{c}:{c},0)"),
        11 => format!("=SEQUENCE({n})"),
        12 => format!("=SEQUENCE(1,{w})"),
        13 => format!("=SEQUENCE({n},{w})"),
        14 => format!("={s}{c}1:{c}{n}*2"),
        15 => format!("=COUNTIF({s}{c}:{c},\\\">{k}\\\")"),
        16 => format!("=SUMIF({s}{c}:{c},\\\">{k}\\\",{s}{d}:{d})"),
        17 => format!("=SUBTOTAL(109,{s}{c}1:{c}{n})"),
        18 => format!("=XLOOKUP({k},{s}{c}:{c},{s}{d}:{d},\\\"none\\\")"),
        19 => format!("=SUM({c}1#)"),
        20 => format!("=LOOKUP(9E9,{s}{c}:{c})"),
        21 => format!("=TRANSPOSE({s}{c}1:{c}{w})"),
        22 => format!("=UNIQUE({s}{c}1:{c}{n})"),
        23 => format!("=FILTER({s}{c}1:{c}{n},{s}{c}1:{c}{n}>{k},\\\"no\\\")"),
        24 => format!("=INDEX({s}{c}:{c},{n})"),
        25 => format!("=SEQUENCE({n},1,VLOOKUP({k},{s}$B$1:$E$10,3,FALSE))"),
        26 => format!("=SUMPRODUCT(--({s}{c}1:{c}{n}=\\\"\\\"))"),
        27 => format!("=COUNTIFS({s}{c}1:{c}{n},\\\"\\\")"),
        28 => format!("=MATCH({k},{s}$1:$1,0)+HLOOKUP({k},{s}$1:$9,2,FALSE)"),
        _ => format!("=COUNT({s}1:{n})+COLUMNS({s}1:1)"),
    }
}

fn value(r: &mut Rng) -> String {
    match r.next(10) {
        0..=3 => (r.next(9) + 1).to_string(),
        4 => "\"text\"".into(),
        5 => "null".into(),
        6 => "true".into(),
        _ => format!("{{\"formula\":\"{}\"}}", formula(r)),
    }
}

pub(super) fn edit(r: &mut Rng) -> String {
    let sheet = r.of(&["Data", "Data", "Data", "Other"]);
    let (y, x) = (row(r), column(r));
    let at = format!("{sheet}!{}{}", col(x), y + 1);
    let (h, w) = (r.next(6), r.next(3));
    let area = format!("{at}:{}{}", col(x + w), y + h + 1);
    match r.next(33) {
        26..=29 => {
            // Also whole columns and rows, and targets that repeat the source.
            let to = (row(r), column(r));
            let other = r.of(&[sheet, sheet, "Data", "Other"]);
            let (source, target) = match r.next(6) {
                0 => (format!("{sheet}!{}:{}", col(x), col(x + w)), format!("{other}!{}:{}", col(to.1), col(to.1 + w))),
                1 => (format!("{sheet}!{}:{}", y + 1, y + h + 1), format!("{other}!{}:{}", to.0 + 1, to.0 + h + 1)),
                2 => (area, format!("{other}!{}{}:{}{}", col(to.1), to.0 + 1, col(to.1 + 2 * w + 1), to.0 + 2 * (h + 1))),
                _ => (area, format!("{other}!{}{}", col(to.1), to.0 + 1)),
            };
            let parts = r.of(&["", "", "", r#","parts":["values"]"#, r#","parts":["content"]"#, r#","parts":["styles"]"#]);
            format!(r#"{{"action":"copyCells","source":"{source}","target":"{target}"{parts}}}"#)
        }
        30..=32 => {
            let more = r.next(40) + 1;
            let target = if r.next(2) == 0 {
                format!("{at}:{}{}", col(x + w), y + h + 1 + more)
            } else {
                format!("{at}:{}{}", col(x + w + more), y + h + 1)
            };
            format!(r#"{{"action":"fillCells","source":"{area}","target":"{target}"}}"#)
        }
        0..=8 => format!(r#"{{"action":"writeCells","target":"{at}","values":[[{}]]}}"#, value(r)),
        9..=11 => {
            let rows: Vec<String> = (0..=h)
                .map(|_| {
                    let v: Vec<_> = (0..=w).map(|_| value(r)).collect();
                    format!("[{}]", v.join(","))
                })
                .collect();
            format!(
                r#"{{"action":"writeCells","target":"{at}","values":[{}]}}"#,
                rows.join(",")
            )
        }
        12 | 13 => format!(r#"{{"action":"clearCells","target":"{area}"}}"#),
        14 => format!(
            r#"{{"action":"setCellStyle","target":"{area}","style":{{"font":{{"bold":true}}}}}}"#
        ),
        15 => format!(
            r#"{{"action":"insertCells","target":"{sheet}!{}:{}"}}"#,
            y + 1,
            y + h + 1
        ),
        16 => format!(
            r#"{{"action":"insertCells","target":"{sheet}!{}:{}"}}"#,
            col(x),
            col(x + w)
        ),
        17 => format!(
            r#"{{"action":"insertCells","target":"{area}","shift":"{}"}}"#,
            r.of(&["down", "right"])
        ),
        18 => format!(
            r#"{{"action":"deleteCells","target":"{sheet}!{}:{}"}}"#,
            y + 1,
            y + h + 1
        ),
        19 => format!(
            r#"{{"action":"deleteCells","target":"{sheet}!{}:{}"}}"#,
            col(x),
            col(x + w)
        ),
        20 => format!(
            r#"{{"action":"deleteCells","target":"{area}","shift":"{}"}}"#,
            r.of(&["up", "left"])
        ),
        21 | 22 => {
            let to = format!("{sheet}!{}{}", col(column(r)), row(r) + 1);
            format!(r#"{{"action":"moveCells","source":"{area}","startCell":"{to}"}}"#)
        }
        23 => {
            let to = row(r) + 1;
            format!(
                r#"{{"action":"moveCells","source":"{sheet}!{}:{}","startCell":"{sheet}!A{to}","destinationMode":"insert"}}"#,
                y + 1,
                y + h + 1
            )
        }
        24 => format!(
            r#"{{"action":"sortRows","target":"{area}","keys":[{{"column":"{}","by":{{"value":{{"isCaseSensitive":false}}}},"isDescending":true}}]}}"#,
            col(x)
        ),
        _ => format!(r#"{{"action":"enterText","target":"{at}","text":"{}"}}"#, r.next(99)),
    }
}

pub(super) fn env(name: &str, or: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or)
}

/// The same story on a sheet that grows and on one that was large from the start.
#[test]
fn challenge_small_and_large_are_equal() {
    let (from, count, steps) = (env("CH_FROM", 1), env("CH_COUNT", 40), env("CH_STEPS", 40));
    let mut kinds: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut note = |kind: &str, seed: u64, text: String| {
        let e = kinds.entry(kind.to_owned()).or_insert((0, seed));
        e.0 += 1;
        if e.0 <= 3 {
            println!("== {kind} seed {seed}\n{text}");
        }
    };
    let (mut made_count, mut refused, mut grown, mut names_lost) = (0, 0, 0, 0);
    for seed in from..from + count {
        let seed = seed as u64;
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let (rows, columns) = [(12, 8), (1, 1), (77, 8), (12, 30), (300, 2)][seed as usize % 5];
        let mut small = sheets(rows, columns);
        if seed % 7 == 3 {
            in_pages(&mut small);
        }
        let mut large = sheets(1500, 60);
        super::challenge_more::with_objects(&mut small, seed);
        super::challenge_more::with_objects(&mut large, seed);
        let mut story: Vec<String> = Vec::new();
        for step in 0..steps {
            let parts = if r.next(5) == 0 { 2 } else { 1 };
            let mut list: Vec<_> = (0..parts).map(|_| edit(&mut r)).collect();
            if r.next(6) == 0 {
                list.push(r#"{"action":"writeCells","target":"Data!BA1","values":1}"#.into());
            }
            let text = format!("[{}]", list.join(","));
            story.push(text.clone());
            let tell = |story: &[String]| {
                let n = story.len().saturating_sub(8);
                format!("   step {step}: ...{}", story[n..].join("\n      "))
            };

            let before = seen(&small);
            let size = |s: &CellStore| (s.row_count(0), s.col_count(0), s.row_count(1), s.col_count(1));
            let size_before = size(&small);
            let (res_s, made_s) = apply(&mut small, &text);
            let (res_l, made_l) = apply(&mut large, &text);
            // A lock can be named with more or fewer of its columns, so only its first cell counts.
            let status = |x: &sheetwrite_document::EditResult| {
                let mut found = codes(x);
                for (code, place) in &mut found {
                    if *code == sheetwrite_document::ProblemCode::Locked {
                        *place = place.split(':').next().unwrap_or_default().to_owned();
                    }
                }
                // Known: places are named by the stored size, so only the codes count.
                let codes: std::collections::BTreeSet<String> = found
                    .iter()
                    .filter(|(code, _)| *code != sheetwrite_document::ProblemCode::NoChange)
                    .map(|(code, _)| format!("{code:?}"))
                    .collect();
                (format!("{:?}", x.status), codes)
            };
            if status(&res_s) != status(&res_l) {
                note(
                    "answer differs",
                    seed,
                    format!("{}\n   small {:?}\n   large {:?}", tell(&story), status(&res_s), status(&res_l)),
                );
                break;
            }
            if made_s.is_some() {
                made_count += 1;
            } else {
                refused += 1;
                if size(&small) != size_before {
                    note(
                        "a refused edit left a larger sheet",
                        seed,
                        format!("{}\n   {:?} to {:?} {:?}", tell(&story), size_before, size(&small), status(&res_s)),
                    );
                }
                if seen(&small) != before {
                    note("a refused edit changed something", seed, format!("{}\n{}", tell(&story), differences(&before, &seen(&small))));
                    break;
                }
            }
            if size(&small) != size_before {
                grown += 1;
            }
            let (s, l) = (seen(&small), seen(&large));
            if s != l {
                note("small and large differ", seed, format!("{}\n{}", tell(&story), differences(&s, &l)));
                break;
            }
            if r.next(3) == 0 {
                if let (Some(a), Some(b)) = (made_s, made_l) {
                    let redo_a = small.make_undo(&a.changes.undo);
                    let redo_b = large.make_undo(&b.changes.undo);
                    let (Ok(redo_a), Ok(redo_b)) = (redo_a, redo_b) else {
                        note("an undo was refused", seed, tell(&story));
                        break;
                    };
                    let undone = seen(&small);
                    // Known: undo doesn't give a name its area back.
                    let of_names = |list: &[String]| -> Vec<String> {
                        list.iter().filter(|x| !["Far", "Column", "Corner"].iter().any(|n| x.contains(n))).cloned().collect()
                    };
                    if undone != before && of_names(&undone) == of_names(&before) {
                        story.push("undo, a name stays changed".into());
                        names_lost += 1;
                    } else if undone != before {
                        again(&mut small);
                        let fresh = seen(&small);
                        note(
                            "undo doesn't restore",
                            seed,
                            format!(
                                "rows {rows} columns {columns}\nWHOLE {}\n{}\n   fresh differs from before: {}\n   fresh differs from undone: {}",
                                story.join("\nWHOLE "),
                                differences(&before, &undone),
                                differences(&before, &fresh),
                                differences(&undone, &fresh)
                            ),
                        );
                        break;
                    }
                    if undone != seen(&large) {
                        note("differ after undo", seed, format!("{}\n{}", tell(&story), differences(&undone, &seen(&large))));
                        break;
                    }
                    if r.next(2) == 0 {
                        if small.make_undo(&redo_a.undo).is_err() || large.make_undo(&redo_b.undo).is_err() {
                            note("a redo was refused", seed, tell(&story));
                            break;
                        }
                        let redone = seen(&small);
                        if redone != s || redone != seen(&large) {
                            note("redo differs", seed, format!("{}\n{}", tell(&story), differences(&s, &redone)));
                            break;
                        }
                        story.push("undo, redo".into());
                    } else {
                        story.push("undo".into());
                    }
                }
            }
            if r.next(4) == 0 || step + 1 == steps {
                let kept = seen(&small);
                again(&mut small);
                again(&mut large);
                let fresh = seen(&small);
                if kept != fresh {
                    let same_in_large = seen(&large) == fresh;
                    note("a full calculation gives something else", seed, format!("{}\n{}\n   large agrees with fresh: {same_in_large}", tell(&story), differences(&kept, &fresh)));
                    break;
                }
                story.push("calculated again".into());
            }
        }
    }
    println!("## {count} stories: {made_count} edits made, {refused} not, {grown} grew the sheet, {names_lost} undos left a name changed");
    for (kind, (n, seed)) in &kinds {
        println!("## {n} x {kind}, first in seed {seed}");
    }
    let _ = check;
}
