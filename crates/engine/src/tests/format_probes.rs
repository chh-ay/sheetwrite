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

fn colored(store: &mut CellStore, sheet: u32, rows: usize, areas: &str, state: &str) -> Vec<usize> {
    put_formats(store, sheet, &[(areas, &format!(r#""condition":{{"is":"{state}"}}"#))]);
    let marks = decode_window(store.get_window(sheet, 0, rows, &[0])).cond_matches;
    (1..).zip(marks).filter_map(|(row, mark)| (mark != 0).then_some(row)).collect()
}

/// Texts that look like a logical value or an error, without the value itself beside them.
#[test]
fn f6_texts_that_look_like_something_else() {
    for cells in [
        &["'TRUE"][..],
        &["'TRUE", "'TRUE"],
        &["'TRUE", "'true", "x"],
        &["=TRUE", "=TRUE", "'TRUE"],
        &["=TRUE", "'TRUE", "'TRUE"],
        &["'#N/A"],
        &["'#N/A", "'#N/A"],
        &["=NA()", "=NA()", "'#N/A"],
        &["'~*", "x"],
        &["'~*", "'~*"],
        &["'a~", "'a~"],
        &["'=", "'="],
        &["'5", "5"],
        &["' 5", "5"],
        &["'1/1/2020", "43831"],
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, cells.len());
        for (row, &cell) in cells.iter().enumerate() {
            if let Some(text) = cell.strip_prefix('\'') {
                store.set_string(sheet, row, 0, text, 0);
            } else if cell.starts_with('=') {
                store.set_formula(sheet, row, 0, cell, 0);
            } else if let Ok(number) = cell.parse() {
                store.set_number(sheet, row, 0, number, 0);
            } else {
                store.set_string(sheet, row, 0, cell, 0);
            }
        }
        store.recompute(sheet);
        let area = if cells.len() == 1 { "A1".to_owned() } else { format!("A1:A{}", cells.len()) };
        let duplicates = colored(&mut store, sheet, cells.len(), &area, "duplicate");
        let unique = colored(&mut store, sheet, cells.len(), &area, "unique");
        let neither: Vec<_> = (1..=cells.len()).filter(|row| !duplicates.contains(row) && !unique.contains(row)).collect();
        println!("== {cells:?}: duplicate {duplicates:?}, unique {unique:?}, NEITHER {neither:?}");
    }
}

/// Blank cells in another area, past the stored rows, and changes after the first drawing.
#[test]
fn f7_blank_cells_and_changes() {
    let new_store = || {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 3);
        store.set_formula(sheet, 0, 0, "=\"\"", 0);
        store.set_string(sheet, 1, 0, "x", 0);
        store.set_string(sheet, 2, 0, "y", 0);
        store.recompute(sheet);
        (store, sheet)
    };
    for areas in ["A1:A3", "A1:A4", "A:A", "A1:C3"] {
        let (mut store, sheet) = new_store();
        let duplicates = colored(&mut store, sheet, 3, areas, "duplicate");
        println!("== {areas}: duplicate {duplicates:?}");
    }
    let (mut store, sheet) = new_store();
    put_formats(&mut store, sheet, &[("A1:A3", r#""condition":{"is":"duplicate"}"#)]);
    let read = |store: &CellStore| decode_window(store.get_window(sheet, 0, 3, &[0])).cond_matches;
    println!("before {:?}", read(&store));
    store.set_string(sheet, 2, 0, "x", 0);
    println!("y becomes x {:?}", read(&store));
    store.set_formula(sheet, 2, 0, "=1/0", 0);
    store.recompute(sheet);
    println!("an error {:?}", read(&store));
    store.set_formula(sheet, 1, 0, "=1/0", 0);
    store.recompute(sheet);
    println!("two errors {:?}", read(&store));
    store.clear_cell(sheet, 2, 0, 0);
    store.recompute(sheet);
    println!("a blank one beside the empty text {:?}", read(&store));
}

/// Rules that no test of the crate holds, with the answer written by hand.
#[test]
fn f9_rules_without_a_test() {
    let new_store = || {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 5);
        store.set_sheet_name(sheet, "s1", "Data");
        for (row, number) in [1.0, 2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
            store.set_number(sheet, row, 0, number, 0);
        }
        (store, sheet)
    };
    let read = |store: &CellStore, sheet: u32| decode_window(store.get_window(sheet, 0, 5, &[0])).cond_matches;

    // The mean is 3.
    for (condition, expected) in [
        (r#"{"average":{}}"#, [0, 0, 0, 1, 1]),
        (r#"{"average":{"below":true}}"#, [1, 1, 0, 0, 0]),
        (r#"{"average":{"orEqual":true}}"#, [0, 0, 1, 1, 1]),
        (r#"{"average":{"below":true,"orEqual":true}}"#, [1, 1, 1, 0, 0]),
        (r#"{"average":{"deviations":1}}"#, [0, 0, 0, 0, 1]),
        (r#"{"average":{"below":true,"deviations":1}}"#, [1, 0, 0, 0, 0]),
    ] {
        let (mut store, sheet) = new_store();
        let answer = store.change_objects(&format!(
            r#"[{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"c1","areas":["A1:A5"],"priority":1,"style":{{}},"condition":{condition}}}}}]"#
        ));
        let marks = if answer.contains("\"code\"") { None } else { Some(read(&store, sheet)) };
        println!("== {condition}: {marks:?}, by hand {expected:?} {}", if marks.is_none() { answer.as_str() } else { "" });
    }

    // The ids go the other way than the priorities, and the first one stops the rest.
    let (mut store, sheet) = new_store();
    let rule = |id: &str, priority: u32, stops: &str, above: u32| {
        format!(r#"{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"{id}","areas":["A1:A5"],"priority":{priority}{stops},"style":{{}},"condition":{{"cellValue":{{"greater":{above}}}}}}}}}"#)
    };
    let answer = store.change_objects(&format!("[{},{}]", rule("a", 2, "", 0), rule("b", 1, r#","stop":true"#, 3)));
    println!("== priority: {:?}, by hand [2, 2, 2, 1, 1] {}", read(&store, sheet), if answer.contains("\"code\"") { answer.as_str() } else { "" });

    // The same place in memory may hold another rule after each change.
    let (mut store, sheet) = new_store();
    let mut wrong = 0;
    for round in 0..200 {
        let (condition, expected) = [
            (r#"{"top":{"count":1}}"#, [0, 0, 0, 0, 1]),
            (r#"{"top":{"count":2,"least":true}}"#, [1, 1, 0, 0, 0]),
            (r#"{"average":{}}"#, [0, 0, 0, 1, 1]),
        ][round % 3];
        put_formats(&mut store, sheet, &[("A1:A5", &format!(r#""condition":{condition}"#))]);
        let marks: Vec<_> = read(&store, sheet).iter().map(|mark| u64::from(*mark != 0)).collect();
        wrong += usize::from(marks != expected);
    }
    println!("== 200 changed rules: {wrong} wrong");
}

/// The range is loaded, but a formula in it waits for a cell that isn't.
#[test]
fn f10_a_formula_that_is_still_loading() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, 8, 4, 1 << 20, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    store.begin_page_load();
    store.set_string(sheet, 0, 0, "a", 0);
    store.set_string(sheet, 1, 0, "b", 0);
    store.commit_sources();
    store.set_formula(sheet, 2, 0, "=B8", 0);
    store.recompute(sheet);
    println!("== while A3 waits for B8: unique {:?}, A3 shows {}", colored(&mut store, sheet, 3, "A1:A3", "unique"), shown(&store, sheet, 2, 0));
    store.begin_page_load();
    store.set_string(sheet, 7, 1, "a", 0);
    store.commit_sources();
    store.recompute(sheet);
    println!("   B8 is a: unique {:?}, A3 shows {}", colored(&mut store, sheet, 3, "A1:A3", "unique"), shown(&store, sheet, 2, 0));
}

/// Around and far past the styles that are found by looking through them.
#[test]
fn f11_many_styles_in_one_window() {
    for count in [14_usize, 15, 16, 17, 40, 300] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, count);
        let style = |row: usize, column: usize| u32::try_from((row * 7 + column * 3) % count + 1).unwrap();
        for row in 0..count {
            for column in 0..3 {
                store.set_number(sheet, row, column, 1.0, style(row, column));
            }
        }
        let rows: Vec<u32> = (0..count).map(|row| u32::try_from(row).unwrap()).collect();
        for window in [store.get_window(sheet, 0, count, &[0, 1, 2]), store.get_window_rows(sheet, &rows, &[0, 1, 2])] {
            let decoded = decode_window(window);
            let mut expected: Vec<_> = (0..count).flat_map(|row| (0..3).map(move |column| (row, column))).map(|(row, column)| style(row, column)).collect();
            let mut found: Vec<_> = decoded.style_index.iter().map(|&place| decoded.style_dict[place as usize]).collect();
            let same_order = found == expected;
            expected.sort_unstable();
            found.sort_unstable();
            let mut all = decoded.style_dict.clone();
            all.sort_unstable();
            all.dedup();
            println!("== {count} styles: same cells {same_order}, same counts {}, {} entries, {} different", found == expected, decoded.style_dict.len(), all.len());
        }
    }
}

/// A sheet of which only the first rows are loaded.
#[test]
fn f8_cells_that_are_not_loaded() {
    for state in ["duplicate", "unique"] {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(1, 8, 4, 1 << 20, DEFAULT_MAX_PAGED_DIRTY_CELLS);
        store.begin_page_load();
        for (row, text) in ["a", "b", "c", "d"].iter().enumerate() {
            store.set_string(sheet, row, 0, text, 0);
        }
        store.commit_sources();
        println!("== {state}, four of eight rows loaded: {:?}", colored(&mut store, sheet, 4, "A1:A8", state));
        store.begin_page_load();
        for (row, text) in ["a", "b", "x", "y"].iter().enumerate() {
            store.set_string(sheet, row + 4, 0, text, 0);
        }
        store.commit_sources();
        let marks = decode_window(store.get_window(sheet, 0, 4, &[0])).cond_matches;
        println!("   all loaded: {marks:?}");
    }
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
