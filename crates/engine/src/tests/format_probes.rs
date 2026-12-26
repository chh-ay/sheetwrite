//! Probes of a reader for conditional formats: each rule beside the formula that Excel defines
//! it by, on odd values.

use super::*;

const ODD: [&str; 46] = [
    "1", "'1", "'1.0", "'01", "'1e0", "0.5", "'50%", "'$1", "'1,000", "1000", "45292", "'1/1/2024",
    "'2024-01-01", "=TRUE", "'TRUE", "'true", "=1=2", "'a", "'A", "'a ", "' a", "'a*", "'a?", "'a~*",
    "'*", "'?", "'~", "'~~", "'<5", "'>0", "'=a", "'=1", "'=", "'<>", "'<>a", "=\"\"", "", "=1/0",
    "'#DIV/0!", "'é", "'É", "'ß", "'ss", "0.30000000000000004", "0.3", "-0",
];

fn odd_store() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(4, ODD.len());
    let rows: Vec<Vec<&str>> = ODD.iter().map(|value| vec![*value]).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    write_cells(&mut store, sheet, &rows);
    store.recompute(sheet);
    (store, sheet)
}

/// Where the format shows, and where the formula in column B is TRUE.
fn compare(store: &mut CellStore, sheet: u32, condition: &str, formula: &dyn Fn(usize) -> String) -> usize {
    let range = format!("A1:A{}", ODD.len());
    put_formats(store, sheet, &[(&range, &format!(r#""condition":{condition}"#))]);
    for row in 0..ODD.len() {
        store.set_formula(sheet, row, 1, &formula(row + 1), 0);
    }
    store.recompute(sheet);
    let marks = decode_window(store.get_window(sheet, 0, ODD.len(), &[0])).cond_matches;
    let mut wrong = 0;
    for (row, mark) in marks.iter().enumerate() {
        let expected = shown(store, sheet, row, 1) == "TRUE";
        if (*mark == 1) != expected {
            wrong += 1;
            println!("   DIFFERS {condition} on {:?}: format {}, formula {} = {}", ODD[row], *mark == 1, formula(row + 1), shown(store, sheet, row, 1));
        }
    }
    wrong
}

fn quoted(text: &str) -> String {
    text.replace('"', "\"\"")
}

#[test]
fn f1_duplicates_beside_countif() {
    let (mut store, sheet) = odd_store();
    let last = ODD.len();
    let mut wrong = 0;
    for (is, test) in [("duplicate", ">1"), ("unique", "=1")] {
        wrong += compare(&mut store, sheet, &format!(r#"{{"is":"{is}"}}"#), &|row| {
            format!("=AND(NOT(ISBLANK(A{row})),NOT(ISERROR(A{row})),IFERROR(COUNTIF($A$1:$A${last},A{row}){test},FALSE))")
        });
    }
    println!("duplicates: {wrong} differ of {}", 2 * last);
}

#[test]
fn f2_contains_beside_search() {
    let (mut store, sheet) = odd_store();
    let (mut wrong, mut asked) = (0, 0);
    let texts = ["1", "a", "A", "*", "?", "~", "~*", "~~", "a*", "*a", "%", "", " ", "e", "É", "ss", "TRUE", "/", "0.3", "a?*", "?a", "\\\"", "<"];
    for text in texts {
        let raw = text.replace("\\\"", "\"");
        for (case, function) in [(false, "SEARCH"), (true, "FIND")] {
            for (test, wrap) in [("contains", ""), ("notContains", "NOT")] {
                asked += ODD.len();
                wrong += compare(&mut store, sheet, &format!(r#"{{"text":{{"test":"{test}","text":"{text}","matchCase":{case}}}}}"#), &|row| {
                    let found = format!("ISNUMBER({function}(\"{}\",A{row}))", quoted(&raw));
                    if wrap.is_empty() { format!("={found}") } else { format!("=NOT({found})") }
                });
            }
        }
    }
    println!("contains: {wrong} differ of {asked}");
}

#[test]
fn f3_cell_values_beside_operators() {
    let (mut store, sheet) = odd_store();
    let (mut wrong, mut asked) = (0, 0);
    let constants = [("1", "1"), ("0", "0"), ("-1", "-1"), ("0.3", "0.3"), ("\"=\\\"a\\\"\"", "\"a\""), ("\"=\\\"\\\"\"", "\"\""), ("\"=\\\"1\\\"\"", "\"1\""), ("\"=TRUE\"", "TRUE"), ("\"=FALSE\"", "FALSE"), ("\"=\\\"ß\\\"\"", "\"ß\""), ("\"=-1\"", "-1"), ("\"=1/0\"", "1/0"), ("\"=$A$1\"", "$A$1"), ("\"=$C$1\"", "$C$1"), ("\"=1,5\"", "1,5")];
    for (json, written) in constants {
        for (name, operator) in [("equal", "="), ("notEqual", "<>"), ("less", "<"), ("lessOrEqual", "<="), ("greater", ">"), ("greaterOrEqual", ">=")] {
            asked += ODD.len();
            wrong += compare(&mut store, sheet, &format!(r#"{{"cellValue":{{"{name}":{json}}}}}"#), &|row| format!("=IFERROR(A{row}{operator}{written},FALSE)"));
        }
        for (other_json, other) in [("0", "0"), ("\"=\\\"z\\\"\"", "\"z\"")] {
            for (name, not) in [("between", false), ("notBetween", true)] {
                asked += ODD.len();
                wrong += compare(&mut store, sheet, &format!(r#"{{"cellValue":{{"{name}":{{"min":{json},"max":{other_json}}}}}}}"#), &|row| {
                    let inside = format!("OR(AND(A{row}>={written},A{row}<={other}),AND(A{row}>={other},A{row}<={written}))");
                    if not { format!("=IFERROR(NOT({inside}),FALSE)") } else { format!("=IFERROR({inside},FALSE)") }
                });
            }
        }
    }
    println!("cell values: {wrong} differ of {asked}");
}

#[test]
fn f4_what_a_formula_names_comes_later() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 4);
    for row in 0..4 {
        store.set_number(sheet, row, 0, row as f64, 0);
    }
    put_formats(&mut store, sheet, &[
        ("A1:A4", r#""condition":{"formula":"=A1>Limit"}"#),
        ("A1:A4", r#""condition":{"formula":"=A1>Other!$A$1"}"#),
        ("A1:A4", r#""condition":{"cellValue":{"greater":"=Limit"}}"#),
    ]);
    let read = |store: &CellStore| decode_window(store.get_window(sheet, 0, 4, &[0])).cond_matches;
    println!("before: {:?}", read(&store));
    store.set_named_formula("Limit", -1, "=1");
    println!("Limit is 1: {:?}", read(&store));
    store.set_named_formula("Limit", -1, "=2");
    println!("Limit is 2: {:?}", read(&store));
    let other = store.add_sheet(1, 1);
    store.set_sheet_name(other, "s9", "Other");
    store.set_number(other, 0, 0, 2.0, 0);
    store.recompute(sheet);
    println!("Other!A1 is 2: {:?}", read(&store));
}

#[test]
fn f5_growth_of_duplicates() {
    for count in [1_000_usize, 2_000, 4_000] {
        for kind in ["plain", "patterns", "operators"] {
            let mut store = CellStore::new();
            let sheet = store.add_sheet(1, count);
            for row in 0..count {
                let text = match kind {
                    "plain" => format!("text {row}"),
                    "patterns" => format!("*{row}*"),
                    _ => format!("<{row}"),
                };
                store.set_string(sheet, row, 0, &text, 0);
            }
            put_formats(&mut store, sheet, &[(&format!("A1:A{count}"), r#""condition":{"is":"duplicate"}"#)]);
            let start = std::time::Instant::now();
            let _ = store.get_window(sheet, 0, 100, &[0]);
            let first = start.elapsed();
            let start = std::time::Instant::now();
            let _ = store.get_window(sheet, 0, 100, &[0]);
            println!("{kind} {count}: 100 rows shown {first:?}, again {:?}", start.elapsed());
        }
    }
}
