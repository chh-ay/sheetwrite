//! What the window view returns: cell styles and conditional format matches.

use super::*;
use crate::convert::usize_from_u32;

#[test]
fn skipped_and_unloaded_window_cells_have_no_style() {
    let styled_id = 7;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 1);
    store.set_number(sheet, 0, 0, 1.0, styled_id);
    let windows = [
        store.get_window(sheet, 0, 1, &[0, 1]),
        store.get_window_rows(sheet, &[0, 9], &[0, 1]),
    ];
    for window in windows {
        let decoded = decode_window(window);
        let styles: Vec<u32> = decoded
            .style_index
            .iter()
            .map(|&slot| decoded.style_dict[usize_from_u32(slot)])
            .collect();
        assert_eq!(styles[0], styled_id);
        assert!(styles[1..].iter().all(|&style| style == 0));
    }

    let paged = store.add_paged_sheet(2, 1, 4, 1_000_000, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    store.set_number(paged, 0, 0, 1.0, styled_id);
    for window in [
        store.get_window(paged, 0, 1, &[0, 1]),
        store.get_window_rows(paged, &[0], &[0, 1]),
    ] {
        let decoded = decode_window(window);
        assert_eq!(
            decoded.style_dict[usize_from_u32(decoded.style_index[0])],
            styled_id
        );
        assert_eq!(
            decoded.style_dict[usize_from_u32(decoded.style_index[1])],
            0
        );
        assert_eq!(
            decoded.strings[usize::try_from(decoded.string_index[1]).unwrap()],
            "#GETTING_DATA"
        );
    }
}

#[test]
fn typed_error_constants_keep_their_kind_and_formula_errors_read_as_text() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 2);
    let loading = u32::try_from(FormulaError::GettingData.slot()).unwrap();
    assert!(store.set_error(sheet, 0, 0, loading, 0));
    store.set_formula(sheet, 1, 0, "=1/0", 0);
    store.recompute(sheet);
    let decoded = decode_window(store.get_window(sheet, 0, 2, &[0]));
    // A typed `#GETTING_DATA` paints its text; only a value still loading paints a bar.
    assert_eq!(decoded.kinds, vec![KIND_ERROR, KIND_STRING]);
    let shown: Vec<&str> = decoded
        .string_index
        .iter()
        .map(|&local| decoded.strings[usize::try_from(local).unwrap()].as_str())
        .collect();
    assert_eq!(shown, ["#GETTING_DATA", "#DIV/0!"]);
}

#[test]
fn conditional_format_window_masks_cover_predicates_bounds_and_row_order() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 3);
    store.set_number(sheet, 0, 0, 5.0, 0);
    store.set_number(sheet, 1, 0, 10.0, 0);
    store.set_number(sheet, 2, 0, 20.0, 0);
    store.set_string(sheet, 0, 1, "Tokyo", 0);
    store.set_string(sheet, 1, 1, "Kyoto", 0);
    store.set_string(sheet, 2, 1, "TOKYO", 0);
    put_formats(
        &mut store,
        sheet,
        &[
            ("A1:A3", r#""condition":{"cellValue":{"greater":7}}"#),
            (
                "B1:B3",
                r#""condition":{"text":{"test":"contains","text":"tokyo"}}"#,
            ),
            ("A1:A3", r#""condition":{"cellValue":{"less":10}}"#),
            ("A1:A3", r#""condition":{"cellValue":{"equal":10}}"#),
            (
                "B1:B3",
                r#""condition":{"cellValue":{"equal":"=\"Tokyo\""}}"#,
            ),
            (
                "B1:B3",
                r#""condition":{"text":{"test":"contains","text":"TOK","matchCase":true}}"#,
            ),
        ],
    );

    let contiguous = decode_window(store.get_window(sheet, 0, 3, &[0, 1]));
    assert_eq!(contiguous.cond_matches, vec![4, 18, 9, 0, 1, 50]);

    let reordered = decode_window(store.get_window_rows(sheet, &[2, 0, 1], &[1, 0]));
    assert_eq!(reordered.cond_matches, vec![50, 1, 18, 4, 0, 9]);
}

#[test]
fn conditional_range_rules_read_their_whole_range_and_pass_32_rules() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 6);
    for (row, value) in [3.0, 1.0, 4.0, 1.0, 5.0, 9.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    // The scale goes from the lowest number through the median to the highest. With the
    // rules greater than 0, the window has 40.
    let median = r##"{"percentile":50}"##;
    let point = |at: &str| format!(r##"{{"at":{at},"color":"#F8696B"}}"##);
    let points = [r#"{"end":"min"}"#, median, r#"{"end":"max"}"#].map(point);
    let scale = format!(r#""condition":{{"colorScale":[{}]}}"#, points.join(","));
    let mut formats = vec![
        ("A1:A6", r#""condition":{"top":{"count":2}}"#),
        (
            "A1:A6",
            r#""condition":{"top":{"count":50,"percent":true,"least":true}}"#,
        ),
        ("A1:A6", r#""condition":{"average":{}}"#),
        ("A1:A6", r#""condition":{"is":"duplicate"}"#),
        ("A1:A6", r#""condition":{"is":"unique"}"#),
        ("A1:A6", scale.as_str()),
    ];
    formats.resize(40, ("A1:A6", r#""condition":{"cellValue":{"greater":0}}"#));
    put_formats(&mut store, sheet, &formats);

    // The window shows only the last three rows: 1, 5 and 9.
    let mut view = store.get_window(sheet, 3, 6, &[0]);
    assert_eq!(view.take_conditional_values(), vec![1.0, 3.5, 9.0]);
    let greater_than_zero = ((1u64 << 40) - 1) & !0b11_1111;
    assert_eq!(
        decode_window(view).cond_matches,
        vec![
            0b10_1010 | greater_than_zero,
            0b11_0101 | greater_than_zero,
            0b11_0101 | greater_than_zero,
        ]
    );

    // Reading the window again reads the range once more only after an edit:
    // A1 goes from 3 to 20, outside the window, and the scale follows it.
    store.set_number(sheet, 0, 0, 20.0, 0);
    let mut view = store.get_window(sheet, 3, 6, &[0]);
    assert_eq!(view.take_conditional_values(), vec![1.0, 4.5, 20.0]);
}

#[test]
fn conditional_rules_over_several_areas_read_them_together_and_anchor_at_the_first() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 6);
    for (row, value) in [1.0, 2.0, 50.0, 60.0, 8.0, 9.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    // Both rules cover A5:A6 and then A1:A2, as an `sqref` of "A5:A6 A1:A2"
    // lists them. The top 2 come from both areas, not from A3:A4 between
    // them. The formula is written for A5, the first area's top-left, so
    // each cell reads itself, in A1:A2 above the first area too.
    put_formats(
        &mut store,
        sheet,
        &[
            ("A5:A6,A1:A2", r#""condition":{"top":{"count":2}}"#),
            ("A5:A6,A1:A2", r#""condition":{"formula":"=A5>1"}"#),
        ],
    );

    let window = decode_window(store.get_window(sheet, 0, 6, &[0]));
    assert_eq!(window.cond_matches, vec![0, 0b10, 0, 0, 0b11, 0b11]);
}

#[test]
fn conditional_formula_rules_shift_relative_refs_stop_and_follow_dependency_edits() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(3, 3);
    for (row, value) in [1.0, 4.0, 6.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    store.set_number(sheet, 0, 1, 3.0, 0);
    put_formats(
        &mut store,
        sheet,
        &[
            ("C1:C3", r#""condition":{"formula":"=A1>$B$1"},"stop":true"#),
            ("C1:C3", r#""condition":{"formula":"=TRUE"}"#),
        ],
    );

    let initial = decode_window(store.get_window(sheet, 0, 3, &[2]));
    assert_eq!(initial.cond_matches, vec![2, 1, 1]);

    store.set_number(sheet, 1, 0, 2.0, 0);
    store.recompute(sheet);
    let changed_dependency = decode_window(store.get_window(sheet, 0, 3, &[2]));
    assert_eq!(changed_dependency.cond_matches, vec![2, 2, 1]);
}

#[test]
fn conditional_formula_rules_as_long_as_excel_allows_hold_in_any_script() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 1);
    let padded = |units: usize| {
        let formula = "=LEN(A1&\"\u{8a9e}\")=1".to_owned();
        let spaces = " ".repeat(units - formula.encode_utf16().count());
        formula + &spaces
    };

    let format = |formula: String| {
        let in_json = formula.replace('"', "\\\"");
        format!(r#""condition":{{"formula":"{in_json}"}}"#)
    };

    put_formats(&mut store, sheet, &[("A1", &format(padded(8_192)))]);
    let window = decode_window(store.get_window(sheet, 0, 1, &[0]));
    assert_eq!(window.cond_matches, vec![1]);

    let too_long = format!(
        r#"[{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"c001","areas":["A1"],"priority":1,"style":{{}},{}}}}}]"#,
        format(padded(8_193))
    );
    assert!(store.change_objects(&too_long).contains("\"code\""));
}

#[test]
fn conditional_formula_rules_read_computed_references_once() {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(2, 4);
    for (row, value) in [0.0, 1.0, 2.0, 3.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, value, 0);
    }
    // Each rule holds in every row only if OFFSET's and INDIRECT's results
    // are read where they point, and each range end moves by its own `$`.
    put_formats(
        &mut store,
        sheet,
        &[
            (
                "B1:B4",
                r#""condition":{"formula":"=OFFSET(A1,0,0)=ROW()-1"}"#,
            ),
            (
                "B1:B4",
                r#""condition":{"formula":"=INDIRECT(\"A\"&ROW())=ROW()-1"}"#,
            ),
            (
                "B1:B4",
                r#""condition":{"formula":"=SUM($A$1:A1)=(ROW()-1)*ROW()/2"}"#,
            ),
        ],
    );

    let window = decode_window(store.get_window(sheet, 0, 4, &[1]));
    assert_eq!(window.cond_matches, vec![7, 7, 7, 7]);
}

#[test]
fn conditional_formula_rules_give_ref_errors_past_the_last_row() {
    let last_row = calc::SHEET_ROWS - 1;
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, usize_from_u32(last_row) + 1);
    put_formats(
        &mut store,
        sheet,
        &[(
            "A1048575:A1048576",
            r#""condition":{"formula":"=ISERROR(A1048576)"}"#,
        )],
    );

    // The second row moves A1048576 past the sheet: #REF!, as when the
    // formula is written in that row.
    let window = decode_window(store.get_window(
        sheet,
        usize_from_u32(last_row) - 1,
        usize_from_u32(last_row) + 1,
        &[0],
    ));
    assert_eq!(window.cond_matches, vec![0, 1]);
}

/// `session-cell-value-rules`: in which cells Excel shows the format.
#[test]
fn conditions_hold_where_excel_shows_their_format() {
    for (condition, expected) in [
        (r#"{"cellValue":{"greater":4}}"#, "1011101101"),
        (r#"{"cellValue":{"less":10}}"#, "1100010000"),
        (r#"{"cellValue":{"equal":"=\"NORTH\""}}"#, "0011000000"),
        (r#"{"cellValue":{"notEqual":"=\"NORTH\""}}"#, "1100111101"),
        (r#"{"cellValue":{"notEqual":5}}"#, "0111111101"),
        (r#"{"cellValue":{"equal":0}}"#, "0000010000"),
        (r#"{"cellValue":{"equal":"=\"\""}}"#, "0000011000"),
        (
            r#"{"cellValue":{"between":{"min":9,"max":0}}}"#,
            "1100010000",
        ),
        (
            r#"{"cellValue":{"notBetween":{"min":0,"max":9}}}"#,
            "0011101101",
        ),
        (r#"{"cellValue":{"greater":"=\"M\""}}"#, "0011000100"),
        (r#"{"cellValue":{"equal":"=TRUE"}}"#, "0000000100"),
        (r#"{"text":{"test":"contains","text":"ORT"}}"#, "0011000000"),
        (r#"{"text":{"test":"contains","text":"IV"}}"#, "0000000000"),
        (
            r#"{"text":{"test":"notContains","text":"IV"}}"#,
            "1111111111",
        ),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 10);
        store.set_number(sheet, 0, 0, 5.0, 0);
        store.set_number(sheet, 1, 0, 4.0, 0);
        store.set_string(sheet, 2, 0, "North", 0);
        store.set_string(sheet, 3, 0, "north", 0);
        store.set_string(sheet, 4, 0, "5", 0);
        store.set_formula(sheet, 6, 0, "=\"\"", 0);
        store.set_bool(sheet, 7, 0, true, 0);
        store.set_formula(sheet, 8, 0, "=1/0", 0);
        store.set_string(sheet, 9, 0, "  ", 0);
        store.recompute(sheet);

        assert_eq!(marks(&mut store, sheet, condition), expected, "{condition}");
    }
}

/// `session-text-rules` and `session-text-rules-2`: a number, a date, a logical value and an
/// error, then texts.
#[test]
fn a_text_is_searched_in_the_value_of_a_cell_as_excel_does() {
    for (text, expected) in [
        ("2", "1100000000"),
        ("1.25", "0100000000"),
        ("3", "0000000000"),
        ("46", "0010000000"),
        ("-", "0000000000"),
        ("ru", "0001000000"),
        ("div", "0000000000"),
        ("a*b", "0000010000"),
        ("a?b", "0000010000"),
        ("É", "0000001000"),
        ("e", "0001000100"),
        ("SS", "0000000001"),
        ("ẞ", "0000000010"),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 10);
        store.set_number(sheet, 0, 0, 12.0, 0);
        store.set_number(sheet, 1, 0, 1.25, 0);
        store.set_number(sheet, 2, 0, 46065.0, 0);
        store.set_bool(sheet, 3, 0, true, 0);
        store.set_formula(sheet, 4, 0, "=1/0", 0);
        store.set_string(sheet, 5, 0, "axb", 0);
        store.set_string(sheet, 6, 0, "é", 0);
        store.set_string(sheet, 7, 0, "e\u{301}", 0);
        store.set_string(sheet, 8, 0, "ß", 0);
        store.set_string(sheet, 9, 0, "ss", 0);
        store.recompute(sheet);

        let condition = format!(r#"{{"text":{{"test":"contains","text":"{text}"}}}}"#);
        assert_eq!(marks(&mut store, sheet, &condition), expected, "{text}");
    }
}

/// `session-text-rules` and `session-text-rules-2`: marked where COUNTIF is above 1.
#[test]
fn duplicate_values_are_counted_as_countif_counts_them() {
    let number = Value::Number;
    let text = |written: &str| Value::Text(written.into());
    for (values, expected) in [
        (
            vec![number(5.0), text("5"), text("05"), number(7.0)],
            "1110",
        ),
        (vec![number(5.0), text("05"), number(7.0)], "110"),
        (vec![text("5"), text("05"), number(7.0)], "110"),
        (vec![text("a~*b"), text("a*b")], "01"),
        (vec![text("a~*b"), text("a*b"), text("axb")], "010"),
        (vec![text("*"), text("x"), text("other")], "100"),
        (vec![Value::Bool(true), text("TRUE"), number(1.0)], "000"),
        (vec![Value::Blank, Value::Blank, number(1.0)], "000"),
        (vec![text("North"), text("north")], "11"),
        (vec![text("ß"), text("ss")], "11"),
        (vec![text("é"), text("e\u{301}")], "11"),
        (vec![text("e"), text("é")], "00"),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 10);
        for (row, value) in (0..).zip(&values) {
            match value {
                Value::Number(number) => store.set_number(sheet, row, 0, *number, 0),
                Value::Text(written) => store.set_string(sheet, row, 0, written, 0),
                Value::Bool(flag) => store.set_bool(sheet, row, 0, *flag, 0),
                Value::Blank | Value::Error(_) => {}
            }
        }

        let marked = marks(&mut store, sheet, r#"{"is":"duplicate"}"#);
        assert_eq!(&marked[..values.len()], expected, "{values:?}");
    }
}

fn marks(store: &mut CellStore, sheet: u32, condition: &str) -> String {
    put_formats(
        store,
        sheet,
        &[("A1:A10", &format!(r#""condition":{condition}"#))],
    );
    let window = decode_window(store.get_window(sheet, 0, 10, &[0]));
    window.cond_matches.iter().map(u64::to_string).collect()
}

/// `session-conditional-text-rules` and `session-duplicate-texts`: the rows that Excel colors.
/// The ones in neither list are blank, or a text that matches nothing, not even itself.
#[test]
fn duplicate_and_unique_values_are_those_that_excel_colors() {
    const MIXED: [&str; 37] = [
        "5", "'5", "a", "A", "abc", "ABC", "a*c", "a?c", "*", "?", "~", "=\"\"", "", "", " ",
        "\u{a0}", "=TRUE", "'TRUE", "=NA()", "=1/0", "ß", "ss", "é", "e\u{301}", ">5", "<>",
        "46065", "'2026", "0", "0.5", "'0.5", "'5%", "0.05", "2", "2", "=NA()", "axc",
    ];
    let cases: [(&[&str], &[usize], &[usize]); 16] = [
        (
            &MIXED,
            &[
                1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 19, 21, 22, 23, 24, 30, 31, 32, 33, 34, 35, 36,
            ],
            &[11, 15, 16, 17, 18, 20, 25, 26, 27, 28, 29, 37],
        ),
        (&["=\"\"", "", "", "x", "1"], &[1], &[4, 5]),
        (&["=\"\"", "x", "x", "1"], &[2, 3], &[1, 4]),
        (&["=\"\"", "=\"\"", "x", "1"], &[1, 2], &[3, 4]),
        (&["", "", "1"], &[], &[3]),
        (&["'TRUE", "other"], &[], &[1, 2]),
        (&["'TRUE", "'TRUE", "other"], &[1, 2], &[3]),
        (&["'TRUE", "=TRUE", "=TRUE", "other"], &[2, 3], &[1, 4]),
        (&["'TRUE", "'TRUE", "=TRUE", "other"], &[1, 2], &[3, 4]),
        (&["'#N/A", "other"], &[], &[1, 2]),
        (&["'#N/A", "'#N/A", "other"], &[1, 2], &[3]),
        (&["'#N/A", "=NA()", "=NA()", "other"], &[2, 3], &[1, 4]),
        (&["~*", "~*", "other"], &[], &[3]),
        (&["~*", "*", "other"], &[2], &[1, 3]),
        (&["'1", "1", "other"], &[1, 2], &[3]),
        (
            &[
                "a*", "ab", "abc", "*", "**", "?", "x", ">1", "2", "3", "'=2", "~*", "<>",
            ],
            &[1, 4, 5, 6],
            &[2, 3, 7, 8, 9, 10, 11, 12, 13],
        ),
    ];

    for (cells, duplicates, unique) in cases {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, cells.len());
        for (row, &cell) in cells.iter().enumerate() {
            if let Some(text) = cell.strip_prefix('\'') {
                store.set_string(sheet, row, 0, text, 0);
            } else if cell.starts_with('=') {
                store.set_formula(sheet, row, 0, cell, 0);
            } else if let Ok(number) = cell.parse() {
                store.set_number(sheet, row, 0, number, 0);
            } else if !cell.is_empty() {
                store.set_string(sheet, row, 0, cell, 0);
            }
        }
        store.recompute(sheet);

        for (state, expected) in [("duplicate", duplicates), ("unique", unique)] {
            put_formats(
                &mut store,
                sheet,
                &[(
                    &format!("A1:A{}", cells.len()),
                    &format!(r#""condition":{{"is":"{state}"}}"#),
                )],
            );
            let window = decode_window(store.get_window(sheet, 0, cells.len(), &[0]));
            let matches = window.cond_matches.iter().zip(1..);
            let colored: Vec<usize> = matches
                .filter_map(|(holds, row)| (*holds != 0).then_some(row))
                .collect();
            assert_eq!(colored, expected, "{state} in {cells:?}");
        }
    }
}

/// A cell that isn't loaded is never blank, and it can hold the double of a value.
#[test]
fn a_value_is_unique_only_once_its_whole_range_is_loaded() {
    for (state, half_loaded, loaded) in [
        ("duplicate", [1, 1, 0, 0], [1, 1, 1, 0]),
        ("unique", [0, 0, 0, 0], [0, 0, 0, 1]),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_paged_sheet(1, 8, 4, 1 << 20, DEFAULT_MAX_PAGED_DIRTY_CELLS);
        put_formats(
            &mut store,
            sheet,
            &[("A1:A8", &format!(r#""condition":{{"is":"{state}"}}"#))],
        );
        let mut load = |first: usize, texts: [&str; 4]| {
            store.begin_page_load();
            for (row, text) in (first..).zip(texts) {
                store.set_string(sheet, row, 0, text, 0);
            }
            store.commit_sources();
            decode_window(store.get_window(sheet, 0, 4, &[0])).cond_matches
        };

        assert_eq!(load(0, ["a", "a", "b", ""]), half_loaded, "{state}");
        assert_eq!(load(4, ["b", "x", "y", "z"]), loaded, "{state}");
    }
}

/// The range itself is loaded, but not the cell that its formula reads.
#[test]
fn a_value_is_not_unique_beside_a_formula_that_still_loads() {
    let mut store = CellStore::new();
    let sheet = store.add_paged_sheet(2, 8, 4, 1 << 20, DEFAULT_MAX_PAGED_DIRTY_CELLS);
    store.begin_page_load();
    store.set_string(sheet, 0, 0, "a", 0);
    store.set_string(sheet, 1, 0, "b", 0);
    store.commit_sources();
    store.set_formula(sheet, 2, 0, "=B8", 0);
    store.recompute(sheet);
    put_formats(
        &mut store,
        sheet,
        &[("A1:A3", r#""condition":{"is":"unique"}"#)],
    );
    let colored =
        |store: &CellStore| decode_window(store.get_window(sheet, 0, 3, &[0])).cond_matches;
    assert_eq!(colored(&store), [0, 0, 0]);

    store.begin_page_load();
    store.set_string(sheet, 7, 1, "a", 0);
    store.commit_sources();
    store.recompute(sheet);

    assert_eq!(colored(&store), [0, 1, 0]);
}

/// On the numbers 1 to 5. Their average is 3.
#[test]
fn an_average_counts_as_its_rule_says() {
    for (average, expected) in [
        ("{}", "00011"),
        (r#"{"below":true}"#, "11000"),
        (r#"{"orEqual":true}"#, "00111"),
        (r#"{"below":true,"orEqual":true}"#, "11100"),
        (r#"{"deviations":1}"#, "00001"),
        (r#"{"below":true,"deviations":1}"#, "10000"),
    ] {
        let (mut store, sheet) = one_to_five();
        let marked = marks(&mut store, sheet, &format!(r#"{{"average":{average}}}"#));
        assert_eq!(&marked[..5], expected, "{average}");
    }
}

/// The same place in memory can hold another rule after each change.
#[test]
fn a_changed_rule_reads_its_range_again() {
    let (mut store, sheet) = one_to_five();
    let conditions = [
        (r#"{"top":{"count":1}}"#, "00001"),
        (r#"{"top":{"count":2,"least":true}}"#, "11000"),
        (r#"{"average":{}}"#, "00011"),
    ];
    for (condition, expected) in conditions.into_iter().cycle().take(60) {
        let marked = marks(&mut store, sheet, condition);
        assert_eq!(&marked[..5], expected, "{condition}");
    }
}

/// Their ids go the other way, and the first one stops the other.
#[test]
fn rules_are_applied_by_priority() {
    let (mut store, sheet) = one_to_five();
    store.set_sheet_name(sheet, "s1", "Data");
    let rule = |id: &str, fields: &str, above: u32| {
        format!(
            r#"{{"type":"conditionalFormat","sheetId":"s1","put":{{"id":"{id}","areas":["A1:A5"],{fields},"style":{{}},"condition":{{"cellValue":{{"greater":{above}}}}}}}}}"#
        )
    };

    let last = rule("a", r#""priority":2"#, 0);
    let first = rule("b", r#""priority":1,"stop":true"#, 3);
    store.change_objects(&format!("[{last},{first}]"));

    let window = decode_window(store.get_window(sheet, 0, 5, &[0]));
    assert_eq!(window.cond_matches, [2, 2, 2, 1, 1]);
}

fn one_to_five() -> (CellStore, u32) {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(1, 10);
    for (row, number) in [1.0, 2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
        store.set_number(sheet, row, 0, number, 0);
    }
    (store, sheet)
}

/// Each condition that is tested as the formula that Excel defines it by, on a number, a text,
/// a blank cell, spaces, an error and a date.
#[test]
fn conditions_hold_where_their_formula_does_in_excel() {
    for (condition, expected) in [
        (
            r#"{"text":{"test":"beginsWith","text":"no"}}"#,
            [0, 1, 0, 0, 0, 0],
        ),
        (
            r#"{"text":{"test":"beginsWith","text":"no","matchCase":true}}"#,
            [0, 0, 0, 0, 0, 0],
        ),
        (
            r#"{"text":{"test":"endsWith","text":"th"}}"#,
            [0, 1, 0, 0, 0, 0],
        ),
        (r#"{"is":"blank"}"#, [0, 0, 1, 1, 0, 0]),
        (r#"{"is":"notBlank"}"#, [1, 1, 0, 0, 1, 1]),
        (r#"{"is":"error"}"#, [0, 0, 0, 0, 1, 0]),
        (r#"{"is":"notError"}"#, [1, 1, 1, 1, 0, 1]),
        (r#"{"date":"today"}"#, [0, 0, 0, 0, 0, 1]),
        (r#"{"date":"yesterday"}"#, [0, 0, 0, 0, 0, 0]),
        (r#"{"date":"thisMonth"}"#, [0, 0, 0, 0, 0, 1]),
    ] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 6);
        store.set_number(sheet, 0, 0, 5.0, 0);
        store.set_string(sheet, 1, 0, "North", 0);
        store.set_string(sheet, 3, 0, "  ", 0);
        store.set_formula(sheet, 4, 0, "=1/0", 0);
        store.set_formula(sheet, 5, 0, "=TODAY()+0.5", 0);
        store.recompute(sheet);
        put_formats(
            &mut store,
            sheet,
            &[("A1:A6", &format!(r#""condition":{condition}"#))],
        );

        let window = decode_window(store.get_window(sheet, 0, 6, &[0]));
        assert_eq!(window.cond_matches, expected, "{condition}");
    }
}
