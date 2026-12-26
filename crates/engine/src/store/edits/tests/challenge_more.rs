//! Throwaway: targeted attacks on #2401, and two people at once.

use super::challenge::{again, differences, edit, env, seen, sheets, Rng};
use super::{apply, check, put};
use crate::store::object_formulas::ObjectFormulas;
use crate::store::CellStore;
use sheetwrite_document::{Change, PassedEdit};

/// Some read their own row, some all rows above, some say the row's number.
const LOCKS: [&str; 15] = [
    r#"=$A71=\"\""#,
    r#"=$A71<>\"\""#,
    r#"=B70=\"\""#,
    r#"=$A70<>\"\""#,
    r#"=$A70=\"\""#,
    "=ROW()>75",
    "=MOD(ROW(),2)=0",
    r#"=AND($A70=\"\",$B$1>3)"#,
    "=COUNTBLANK($A$1:$A70)>60",
    r#"=A70=\"\""#,
    "=COUNTBLANK($A70:$H70)=8",
    "=COUNTBLANK($A$1:A70)>200",
    "=COUNTIF($A$1:$A$300,$A70)>2",
    "=COUNTA($A$60:$A$90)>1",
    "=$C$2>3",
];

pub(super) fn with_objects(store: &mut CellStore, seed: u64) {
    // To see whether it's locked, the edits before are calculated.
    let last = r#"{"id":"r9","areas":["BA1:BA3"],"label":"Last","lockedWhen":"=$BA1=\"\""}"#;
    put(store, &[("protectedRange", last)]);
    // Names and a table that end past the stored cells, or lie there whole.
    let is_set = store.set_named_range("Far", -1, 0, 4, 0, 85, 3)
        && store.set_named_range("Column", -1, 0, 0, 2, 1_048_575, 2)
        && store.set_named_range("Corner", -1, 1, 60, 5, 63, 40);
    assert!(is_set);
    if seed % 5 != 0 {
        let deals = r#"{"id":"t2","name":"Deals","area":"M30:N44","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
        put(store, &[("table", deals)]);
    }
    if seed % 4 == 0 {
        return;
    }
    put(
        store,
        &[
            ("merge", r#"{"id":"m1","area":"H11:I14"}"#),
            ("merge", r#"{"id":"m2","area":"C75:D78"}"#),
            (
                "protectedRange",
                r#"{"id":"r1","areas":["G9:G400"],"label":"Locked","lockedWhen":"=$A9>4"}"#,
            ),
            (
                "conditionalFormat",
                r#"{"id":"f","areas":["A2:C300"],"priority":1,"condition":{"formula":"=A2>3"}}"#,
            ),
            ("note", r#"{"id":"n1","cell":"H12","text":"last"}"#),
            ("note", r#"{"id":"n2","cell":"A200","text":"far"}"#),
        ],
    );
    if seed % 4 == 3 {
        let whole = r#"{"id":"r2","areas":["B40:B45","L3:M8","P90:Q95"],"label":"Closed"}"#;
        let lock = LOCKS[seed as usize / 4 % LOCKS.len()];
        let rows = format!(
            r#"{{"id":"r3","areas":["A70:F95","J2:K1048576"],"label":"Rows","lockedWhen":"{lock}"}}"#
        );
        put(store, &[("protectedRange", whole), ("protectedRange", &rows)]);
    }
    if seed % 4 == 2 {
        put(
            store,
            &[(
                "table",
                r#"{"id":"t1","name":"Sales","area":"E7:F20","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#,
            )],
        );
    }
}

/// The same answers on a small sheet and on one that stores all rows, up to Excel's last cells.
#[test]
fn challenge_locks_to_the_last_row() {
    let more = [
        r#"=$A73=\"\""#, r#"=$A73<>\"\""#, r#"=L70=\"\""#, r#"=$A$1048576=\"\""#, "=COUNTBLANK($A70:$A72)=3", "=COUNTA($A70:$A79)=0",
        "=SUM(A70:C72)=0", "=ISERROR($A71)", "=ISERROR($A79)",
    ];
    let (mut wrong, mut asked) = (0, 0);
    for lock in LOCKS.iter().chain(&more) {
        // Such a lock is asked for each row, which is known to be slow.
        let grows = lock.contains("$A$1:$A70") || lock.contains("$A$1:A70");
        for area in ["70:1048576", "J70:K1048576", "A70:F95"] {
            for edit in [
                w("J1048576", "1"), w("J1048575", "1"), w("K1048567", "1"), w("A1048576", "1"), w("J71", "1"), w("J90", "1"),
                w("B91", "1"), w("XFD80", "1"), w("XFC80", "1"),
                r#"{"action":"clearCells","target":"Data!J1048570:K1048576"}"#.to_owned(),
                r#"{"action":"setCellStyle","target":"Data!J1048574:J1048576","style":{"font":{"bold":true}}}"#.to_owned(),
                r#"{"action":"insertCells","target":"Data!80:80"}"#.to_owned(),
                r#"{"action":"deleteCells","target":"Data!88:89"}"#.to_owned(),
            ] {
                if grows && !edit.contains("writeCells") {
                    continue;
                }
                let mut stores = Vec::new();
                for (rows, columns) in [(12, 8), (90, 30), (1_048_576, 4)] {
                    let mut store = sheets(rows, columns);
                    let range = format!(r#"{{"id":"r3","areas":["{area}"],"label":"Rows","lockedWhen":"{lock}"}}"#);
                    put(&mut store, &[("protectedRange", &range)]);
                    stores.push(store);
                }
                let told: Vec<_> = stores
                    .iter_mut()
                    .map(|s| {
                        let answer = apply(s, &format!("[{edit}]")).0;
                        let codes: std::collections::BTreeSet<_> =
                            answer.problems.as_slice().iter().map(|p| format!("{:?}: {}", p.code, p.message)).collect();
                        (format!("{:?}", answer.status), codes)
                    })
                    .collect();
                asked += 1;
                if told.iter().any(|one| one.0 != told[0].0) {
                    wrong += 1;
                    if wrong < 5 || !edit.contains("XF") {
                        println!("== lock {lock} on {area}, {edit}: 12x8, 90x30, all rows: {told:?}");
                    }
                }
            }
        }
    }
    println!("## last rows: {asked} questions, {wrong} answered differently");
}

#[test]
fn challenge_two_people() {
    let (from, count, steps) = (env("CH_FROM", 1), env("CH_COUNT", 40), env("CH_STEPS", 25));
    let mut kinds: std::collections::BTreeMap<String, (usize, u64)> = Default::default();
    let mut rounds = 0;
    for seed in from..from + count {
        let seed = seed as u64;
        let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
        for _ in 0..5 {
            r.next(2);
        }
        let mut a = sheets(12, 8);
        let mut b = sheets(90, 3);
        if seed % 3 == 0 {
            super::challenge::in_pages(&mut b);
        }
        let mut l = sheets(1500, 60);
        for s in [&mut a, &mut b, &mut l] {
            with_objects(s, seed);
        }
        let mut story: Vec<String> = Vec::new();
        'story: for _ in 0..steps {
            let mut sent: Vec<Vec<Change>> = Vec::new();
            let (ea, eb) = (
                format!("[{}]", edit(&mut r)),
                format!("[{}]", edit(&mut r)),
            );
            for (store, e) in [(&mut a, &ea), (&mut b, &eb)] {
                let before = seen(store);
                let Some(made) = apply(store, e).1 else {
                    sent.push(Vec::new());
                    continue;
                };
                let redo = store.make_undo(&made.changes.undo).unwrap();
                let after = seen(store);
                if after != before {
                    // Known: undo doesn't give a name its area back.
                    let without_names = |list: &[String]| -> Vec<String> {
                        list.iter().filter(|x| !["Far", "Column", "Corner"].iter().any(|n| x.contains(n))).cloned().collect()
                    };
                    let kind = if without_names(&after) == without_names(&before) { "undo leaves a name changed" } else { "undo doesn't restore" };
                    let entry = kinds.entry(kind.into()).or_insert((0, seed));
                    entry.0 += 1;
                    if entry.0 <= 3 && kind == "undo doesn't restore" {
                        println!("== {kind} seed {seed} {e}\n{}", differences(&before, &after));
                    }
                    break 'story;
                }
                // Not ported to the new undo yet: this test proves nothing here and isn't run.
                let _ = redo;
                sent.push(Vec::new());
            }
            story.push(format!("{ea} | {eb}"));
            let theirs = sent.pop().unwrap();
            let first = sent.pop().unwrap();
            let formulas = ObjectFormulas { tabs: &a.tabs };
            let Ok(passed) = PassedEdit::new(&theirs, first.clone(), &formulas) else {
                continue;
            };
            rounds += 1;
            for (n, list) in [&first, &passed.left].into_iter().enumerate() {
                if list.is_empty() {
                    continue;
                }
                let answers = [
                    a.make_confirmed(list),
                    b.make_confirmed(list),
                    l.make_confirmed(list),
                ]
                .map(|m| m.map(|_| ()).map_err(|e| format!("{e:?}")));
                let states = [seen(&a), seen(&b), seen(&l)];
                let people = answers[0] != answers[1] || states[0] != states[1];
                let large = answers[0] != answers[2] || states[0] != states[2];
                if people || large {
                    let k = if people {
                        "two people differ"
                    } else {
                        "both differ from the large one"
                    };
                    let e = kinds.entry(k.into()).or_insert((0, seed));
                    e.0 += 1;
                    if e.0 <= 3 {
                        let m = story.len().saturating_sub(5);
                        println!(
                            "== {k} seed {seed} change {n}\n   {}\n   {answers:?}\n   a-b {}\n   a-large {}",
                            story[m..].join("\n   "),
                            differences(&states[0], &states[1]),
                            differences(&states[0], &states[2])
                        );
                    }
                    break 'story;
                }
            }
        }
        let kept = seen(&a);
        again(&mut a);
        if kept != seen(&a) {
            let e = kinds
                .entry("stale at the end".into())
                .or_insert((0, seed));
            e.0 += 1;
            if e.0 <= 3 {
                println!(
                    "== stale at the end, seed {seed} {}",
                    differences(&kept, &seen(&a))
                );
            }
        }
    }
    println!("## two people: {count} stories, {rounds} rounds, {kinds:?}");
}

fn n(store: &CellStore, at: &str) -> String {
    let letters = at
        .chars()
        .take_while(|c| c.is_alphabetic())
        .fold(0usize, |s, c| s * 26 + (c as usize - 64));
    let row: usize = at
        .trim_start_matches(char::is_alphabetic)
        .parse()
        .unwrap();
    let c = store.get_cell(0, row - 1, letters - 1);
    format!("{} {:?}", c.num(), c.string())
}
fn w(at: &str, v: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!{at}","values":[[{v}]]}}"#)
}
fn f(at: &str, v: &str) -> String {
    w(at, &format!("{{\"formula\":\"{v}\"}}"))
}
fn go(store: &mut CellStore, edits: &[String]) -> String {
    let (res, _) = apply(store, &format!("[{}]", edits.join(",")));
    let hints: Vec<_> = res
        .problems
        .as_slice()
        .iter()
        .map(|p| format!("{:?}: {}", p.code, p.message))
        .collect();
    format!("{:?} {hints:?}", res.status)
}
fn sz(s: &CellStore) -> (usize, usize) {
    (s.row_count(0), s.col_count(0))
}
fn is_paged(s: &CellStore) -> bool {
    s.sheets[crate::sheet_handle::SheetHandle::from_raw(0)]
        .cells
        .is_paged()
}

#[test]
fn challenge_target_lookup_while_growing() {
    let mut s = sheets(12, 8);
    let mut fill: Vec<String> = (1..=10)
        .flat_map(|i| {
            [
                w(&format!("D{i}"), &i.to_string()),
                w(&format!("E{i}"), &(i * 10).to_string()),
            ]
        })
        .collect();
    fill.push(f("B1", "=SEQUENCE(400,1,VLOOKUP(3,$D$1:$E$10,2,FALSE))"));
    fill.push(f("F1", "=VLOOKUP(B1/10,$D$1:$E$10,2,FALSE)"));
    fill.push(f("G1", "=VLOOKUP(B21/10,$D$1:$E$10,2,FALSE)"));
    fill.push(f("H1", "=XLOOKUP(B11/10,$D$1:$D$10,$E$1:$E$10)"));
    fill.push(f("H2", "=MATCH(B1,$E$1:$E$10,0)"));
    println!("## {}", go(&mut s, &fill));
    let show = |s: &CellStore| ["B1", "B400", "F1", "G1", "H1", "H2"].map(|x| n(s, x));
    println!("## lookup {:?} size {:?}", show(&s), sz(&s));
    let kept = seen(&s);
    again(&mut s);
    println!("## lookup fresh {:?} equal {}", show(&s), kept == seen(&s));
}

#[test]
fn challenge_target_refusals() {
    let base = |store: &mut CellStore| {
        go(store, &[w("A1", "1"), f("A2", "=SEQUENCE(1,3)")]);
        let lock = r#"{"id":"r1","areas":["G9:G400"],"label":"Locked","lockedWhen":"=TRUE"}"#;
        put(store, &[("protectedRange", lock)]);
    };
    let split = r#"{"action":"clearCells","target":"Data!B2"}"#.to_owned();
    let insert = r#"{"action":"insertCells","target":"Data!900000:900001"}"#.to_owned();
    for (name, list) in [
        ("far, then a locked cell", vec![w("A500", "1"), w("G9", "1")]),
        ("far, then a part of a spill", vec![w("A500", "1"), split]),
        ("a locked far cell", vec![w("G300", "1")]),
        ("last cell, then locked", vec![w("A1048576", "1"), w("G9", "1")]),
        ("XFD1048576", vec![w("XFD1048576", "1")]),
        (
            "A900000, then XFD1048576",
            vec![w("A900000", "1"), w("XFD1048576", "1")],
        ),
        ("insert at 900000, then locked", vec![insert, w("G9", "1")]),
        (
            "with a formula, then locked",
            vec![w("A500", "1"), f("B500", "=A500+1"), w("G9", "1")],
        ),
    ] {
        let mut s = sheets(12, 8);
        base(&mut s);
        let (before, cells) = (sz(&s), seen(&s));
        let checked = check(&mut s, &format!("[{}]", list.join(","))).status;
        let after_check = sz(&s);
        let answer = go(&mut s, &list);
        println!(
            "## refused: {name}: {before:?}, after check {after_check:?} ({checked:?}), after apply {:?}, pages {}, same cells {}, {answer}",
            sz(&s),
            is_paged(&s),
            cells == seen(&s)
        );
    }
    let mut s = sheets(12, 8);
    base(&mut s);
    let checked = check(&mut s, &format!("[{}]", w("A1048576", "1"))).status;
    println!(
        "## only a check of A1048576: {checked:?} {:?} pages {}",
        sz(&s),
        is_paged(&s)
    );
    let mut s = sheets(12, 8);
    base(&mut s);
    let made = apply(&mut s, &format!("[{}]", w("A5000", "1"))).1.unwrap();
    s.make_undo(&made.changes.undo).unwrap();
    println!("## write of A5000 undone: {:?}", sz(&s));
    let whole = r#"{"action":"writeCells","target":"Data!C:C","values":7}"#.to_owned();
    println!(
        "## then 7 in C:C: {}, C5000 {}",
        go(&mut s, &[whole.clone()]),
        n(&s, "C5000")
    );
    let mut s = sheets(12, 8);
    check(&mut s, &format!("[{}]", w("A1048576", "1")));
    let t = std::time::Instant::now();
    let answer = go(&mut s, &[whole]);
    println!(
        "## only a check of A1048576, then 7 in C:C: {answer} {:?} C1000000 {} stored {}",
        t.elapsed(),
        n(&s, "C1000000"),
        s.stored_cells_at_most()
    );
}

fn time(what: &str, s: &mut CellStore, list: &[String]) {
    let t = std::time::Instant::now();
    let a = go(s, list);
    let e = t.elapsed();
    println!(
        "## last: {what}: {} {e:?} {:?} stored {}",
        a.chars().take(230).collect::<String>(),
        sz(s),
        s.stored_cells_at_most()
    );
}
fn cells(action: &str, target: &str, shift: &str) -> String {
    let shift = if shift.is_empty() {
        String::new()
    } else {
        format!(r#","shift":"{shift}""#)
    };
    format!(r#"{{"action":"{action}Cells","target":"Data!{target}"{shift}}}"#)
}

#[test]
fn challenge_target_last_cells() {
    let mut s = sheets(12, 8);
    let list = [
        w("A1", "1"),
        f("C1", "=SUM(A:A)"),
        f("D1", "=COUNTBLANK(A:A)"),
        f("E1", "=ROWS(A:A)"),
        f("F1", "=A1048576+1"),
        f("G1", "=OFFSET(A1,1048575,0)"),
        f("H1", "=MATCH(5,A:A,0)"),
        f("C2", "=INDIRECT(\\\"A1048576\\\")"),
        f("D2", "=LOOKUP(9E9,A:A)"),
        f("E2", "=COUNTIF(A:A,\\\"\\\")"),
    ];
    time("A1 and formulas", &mut s, &list);
    let show = |s: &CellStore| {
        ["C1", "D1", "E1", "F1", "G1", "H1", "C2", "D2", "E2"].map(|x| n(s, x))
    };
    println!("## {:?}", show(&s));
    time("A1048576=5", &mut s, &[w("A1048576", "5")]);
    println!("## {:?}", show(&s));
    let kept = show(&s);
    again(&mut s);
    println!("## fresh equal {}", kept == show(&s));
    time("insert row 1", &mut s, &[cells("insert", "1:1", "")]);
    time("insert A1 down", &mut s, &[cells("insert", "A1", "down")]);
    time("insert B1 down", &mut s, &[cells("insert", "B1", "down")]);
    time("a small edit after", &mut s, &[w("B7", "5")]);
    time("XFD1", &mut s, &[w("XFD1", "5")]);
    time("XFD1048576", &mut s, &[w("XFD1048576", "5")]);
    time("delete row 5", &mut s, &[cells("delete", "5:5", "")]);
    println!("## A1048575 {} {:?}", n(&s, "A1048575"), show(&s));
    time("insert row 3", &mut s, &[cells("insert", "3:3", "")]);
    println!("## A1048576 {} {:?}", n(&s, "A1048576"), show(&s));

    let mut wide = sheets(12, 8);
    time("XFD1 first", &mut wide, &[w("XFD1", "5"), w("A1", "1")]);
    time("wide: A300000", &mut wide, &[w("A300000", "5")]);
    for (action, target, shift) in [
        ("insert", "300000:300000", ""),
        ("delete", "300000:300000", ""),
        ("delete", "A300000", "up"),
        ("clear", "A300000", ""),
        ("clear", "A1:XFD1048576", ""),
        ("clear", "A:XFD", ""),
    ] {
        let what = format!("wide: {action} {target}");
        time(&what, &mut wide, &[cells(action, target, shift)]);
    }

    let mut e = sheets(12, 8);
    let past = [f("A1048575", "=SEQUENCE(3)"), f("XFC1", "=SEQUENCE(1,3)")];
    time("two spills past the end", &mut e, &past);
    let mut e = sheets(12, 8);
    time("a spill past the end", &mut e, &past[..1]);
    println!("## {}", n(&e, "A1048575"));
    let mut e = sheets(12, 8);
    time("up to the end", &mut e, &[f("A1048574", "=SEQUENCE(3)")]);
    println!("## {} {}", n(&e, "A1048574"), n(&e, "A1048576"));
    let mut e = sheets(12, 8);
    let list = [
        w("A1", "3"),
        w("A9", "4"),
        f("C1", "=A:A*2"),
        f("D1", "=SUM(C:C)"),
        f("E1", "=COUNT(C1#)"),
        f("F1", "=VLOOKUP(6,C1#,1,FALSE)"),
    ];
    time("whole column", &mut e, &list);
    let show = |e: &CellStore| ["C1", "C9", "C10", "C1048576", "D1", "E1", "F1"].map(|x| n(e, x));
    println!("## {:?}", show(&e));
    time("an edit beside it", &mut e, &[w("A10", "1")]);
    println!("## {:?}", show(&e));
}

#[test]
fn challenge_target_hidden_rows_and_host() {
    for (rows, name) in [(12, "small"), (1500, "large")] {
        let mut s = sheets(rows, 8);
        let is_set = s.set_row_visibility(0, &[499, 599], None);
        println!("## {name}: hide 500 to 600 {is_set}");
        let formulas = [f("C1", "=SUBTOTAL(109,A1:A900)"), f("C2", "=AGGREGATE(9,5,A:A)")];
        go(&mut s, &formulas);
        go(&mut s, &[w("A550", "5"), w("A650", "7")]);
        println!("## {name}: {} {}", n(&s, "C1"), n(&s, "C2"));

        let mut s = sheets(rows, 8);
        let is_set = s.set_row_visibility(0, &[], Some(vec![0, 1, 700]));
        println!("## {name}: filter keeps 0, 1, 700 {is_set}");
        let mut s = sheets(rows, 8);
        go(&mut s, &[w("A1", "5"), f("C1", "=SUBTOTAL(9,A1:A900)")]);
        let is_set = s.set_row_visibility(0, &[], Some(vec![0]));
        go(&mut s, &[w("A650", "7")]);
        println!("## {name}: filter keeps row 1 {is_set}, then row 650: {}", n(&s, "C1"));
    }

    // Today's grid: it adds rows, then writes single cells.
    let mut s = sheets(12, 8);
    let list = [
        f("C1", "=SUM(A:A)"),
        f("C2", "=INDEX(A:A,4000)"),
        f("C3", "=A4000"),
        f("C4", "=SUM(A4000:A5000)"),
        f("C5", "=OFFSET(A1,3999,0)"),
        f("C6", "=SUBTOTAL(9,A1:A5000)"),
        f("D1", "=COUNTBLANK(A:A)"),
    ];
    go(&mut s, &list);
    println!("## resize {} {:?}", s.resize_rows(0, 5000), sz(&s));
    s.set_number(0, 3999, 0, 7.0, 0);
    s.commit_sources();
    let shown = ["C1", "C2", "C3", "C4", "C5", "C6", "D1"].map(|x| n(&s, x));
    println!("## host {shown:?}");
}
