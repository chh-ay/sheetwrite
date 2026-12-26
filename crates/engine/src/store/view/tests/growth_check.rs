//! Not for the commit: how the time of a view grows with links, formats, merges and columns.
//! Copy to `store/view/tests/` with `mod growth_check;` in `tests.rs`, and run it in release mode.

use std::time::Instant;

use super::*;

fn sheet(rows: u32, columns: u32) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(columns as usize, rows as usize);
    store.set_sheet_name(sheet, "s1", "Data");
    store
}

fn put(store: &mut CellStore, kind: &str, objects: impl Iterator<Item = String>) {
    let changes: Vec<_> = objects
        .map(|json| format!(r#"{{"type":"{kind}","sheetId":"s1","put":{json}}}"#))
        .collect();
    let answer = store.change_objects(&format!("[{}]", changes.join(",")));
    assert!(
        !answer.contains("\"code\""),
        "{}",
        &answer[..300.min(answer.len())]
    );
}

fn best_of(store: &CellStore, asked: &ViewedPart) -> (f64, usize, usize) {
    let locales = NumberLocales::default();
    let mut best = f64::INFINITY;
    let mut size = (0, 0);
    for _ in 0..5 {
        let mut memory = ViewMemory::default();
        let start = Instant::now();
        let views = store
            .view(std::slice::from_ref(asked), &locales, &mut memory)
            .unwrap();
        best = best.min(start.elapsed().as_secs_f64() * 1e3);
        size = (views[0].looks.len(), views[0].merges.len());
    }
    (best, size.0, size.1)
}

fn lines(count: u32) -> Vec<u32> {
    (0..count).collect()
}

#[test]
fn growth() {
    let report = |name: &str, n: u32, store: &CellStore, asked: ViewedPart| {
        let (milliseconds, looks, merges) = best_of(store, &asked);
        println!("{name:<28} n {n:>6}  {milliseconds:>8.2} ms  looks {looks}  merges {merges}");
    };

    for n in [2_500, 5_000, 10_000] {
        let mut store = sheet(n, 26);
        put(
            &mut store,
            "link",
            (0..n).map(|row| {
                format!(r#"{{"id":"l{row}","areas":["A{0}"],"target":{{"web":"https://example.com"}}}}"#, row + 1)
            }),
        );
        report("a link in each row", n, &store, part(&lines(n), &lines(26)));
    }
    for n in [2_500, 5_000, 10_000] {
        let mut store = sheet(2 * n, 4);
        put(
            &mut store,
            "merge",
            (0..n).map(|at| {
                format!(
                    r#"{{"id":"m{at}","area":"A{}:B{}"}}"#,
                    2 * at + 1,
                    2 * at + 2
                )
            }),
        );
        report("merges inside", n, &store, part(&lines(2 * n), &lines(4)));
        let odd: Vec<u32> = (0..n).map(|at| 2 * at + 1).collect();
        report(
            "merges that begin outside",
            n,
            &store,
            part(&odd, &lines(4)),
        );
    }
    for n in [5_000, 10_000, 20_000] {
        let mut store = sheet(n, 2);
        for row in 0..n {
            let style = format!(r#"{{"numberFormat":{{"code":"0.0\"{row}\""}}}}"#);
            let id = store.styles.add(from_json(&style).unwrap()).number();
            store.set_number(0, row as usize, 0, 1.0, id);
        }
        report(
            "a format in each row",
            n,
            &store,
            part(&lines(n), &lines(2)),
        );
    }
    for n in [4_096, 8_192, 16_384] {
        let mut store = sheet(16, n);
        let columns: Vec<_> = (0..n)
            .map(|at| {
                format!(
                    r#"{{"firstIndex":{at},"lastIndex":{at},"settings":{{"format":{{"numberFormat":{{"code":"0.0\"{at}\""}}}}}}}}"#
                )
            })
            .collect();
        report("columns all alike", n, &store, part(&lines(16), &lines(n)));
        set_columns(&mut store, &format!("[{}]", columns.join(",")));
        report(
            "a format in each column",
            n,
            &store,
            part(&lines(16), &lines(n)),
        );
    }
}
