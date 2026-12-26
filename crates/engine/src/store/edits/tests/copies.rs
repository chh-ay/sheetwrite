//! Pasted copies, on a real store. The results are Excel's.

use sheetwrite_base::{Area, Axis};
use sheetwrite_document::{
    apply_edits, edits_from_json, from_json, Change, DocumentChanges, EditOptions, EditStatus,
    OnRefusedCell, ProblemCode, SettingsChange, SheetId,
};

use super::{apply, check, codes, open, put, store};
use crate::formula_rewrite::turned_formula;
use crate::store::edits::whole_store::whole_store;
use crate::store::CellStore;

fn copy(source: &str, target: &str, more: &str) -> String {
    format!(r#"[{{"action":"copyCells","source":"Data!{source}","target":"Data!{target}"{more}}}]"#)
}

/// One edit of a list.
fn write(target: &str, values: &str) -> String {
    format!(r#"{{"action":"writeCells","target":"Data!{target}","values":{values}}}"#)
}

/// Every filled cell of the area as `D2:3`, with its formula behind.
fn shown(store: &CellStore, address: &str) -> String {
    let area: Area = from_json(&format!("\"{address}\"")).unwrap();
    let mut cells = Vec::new();
    for row in area.lines(Axis::Row).first()..=area.lines(Axis::Row).last() {
        for column in area.lines(Axis::Column).first()..=area.lines(Axis::Column).last() {
            let place = (
                usize::try_from(row).unwrap(),
                usize::try_from(column).unwrap(),
            );
            let cell = store.get_cell(0, place.0, place.1);
            let letter = char::from(b'A' + u8::try_from(column).unwrap());
            let formula = store.formula_source(0, place.0, place.1);
            if cell.num() != 0.0 {
                let behind = formula.map_or(String::new(), |text| format!(" {text}"));
                cells.push(format!("{letter}{}:{}{behind}", row + 1, cell.num()));
            }
        }
    }
    cells.join("; ")
}

#[test]
fn a_copy_repeats_where_the_target_has_room_for_whole_ones() {
    let block = [write("A1:B1", "[[1,2]]"), write("A2", "3")].join(",");
    let formula = write("B2", r#"{"formula":"=A1+1"}"#);
    let areas = write("A1:D3", "[[11,12,13,14],[21,22,23,24],[31,32,33,34]]");
    let square = format!("[{block},{formula}]");
    let several = format!("[{areas}]");
    let once = "D1:1; E1:2; D2:3; E2:2 =D1+1";
    let below = "D1:1; E1:2; D2:3; E2:2 =D1+1; D3:1; E3:2; D4:3; E4:2 =D3+1";
    let beside = "D1:1; E1:2; F1:1; G1:2; D2:3; E2:2 =D1+1; F2:3; G2:2 =F1+1";

    for (filled, source, target, expected) in [
        (&square, "A1:B2", "D1", once),
        (&square, "A1:B2", "D1:G2", beside),
        (&square, "A1:B2", "D1:D4", below),
        // One direction doesn't fit, so neither repeats.
        (&square, "A1:B2", "D1:F3", once),
        (&square, "A1:B2", "D1:G3", once),
        (&several, "A1:B1,A3:B3", "F1", "F1:11; G1:12; F2:31; G2:32"),
        (
            &several,
            "A1:A3,C1:C3",
            "F1",
            "F1:11; G1:13; F2:21; G2:23; F3:31; G3:33",
        ),
    ] {
        let mut store = store();
        apply(&mut store, filled);
        store.recompute(0);
        let before = whole_store(&store);

        let (result, made) = apply(&mut store, &copy(source, target, ""));
        assert_eq!(codes(&result), [], "{source} to {target}");
        store.recompute(0);
        let written = if source.len() > 5 { "F1:H12" } else { "D1:H12" };
        assert_eq!(shown(&store, written), expected, "{source} to {target}");

        store.make_undo(&made.unwrap().changes.undo).unwrap();
        store.recompute(0);
        assert_eq!(
            whole_store(&store)[1..],
            before[1..],
            "undo {source} to {target}"
        );
    }

    let mut store = store();
    apply(&mut store, &several);
    let refused = apply(&mut store, &copy("A1:B1,C3:D3", "F1", "")).0;
    assert_eq!(codes(&refused)[0].0, ProblemCode::InvalidEdit);
}

/// "Long" stores more rows than "Data", and "Wide" more columns.
#[test]
fn whole_lines_are_copied_whole_whatever_the_sheets_store() {
    let across = |source: &str, target: &str| {
        format!(r#"[{{"action":"copyCells","source":"{source}","target":"{target}"}}]"#)
    };
    let mut store = store();
    let long = store.add_sheet(8, 36);
    store.set_sheet_name(long, "s2", "Long");
    let wide = store.add_sheet(20, 12);
    store.set_sheet_name(wide, "s3", "Wide");
    let dollars = r#"[{"firstIndex":0,"lastIndex":0,"settings":{"format":{"numberFormat":{"code":"$0.00"}}}}]"#;
    let columns = SettingsChange::Columns(from_json(dollars).unwrap());
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), columns)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
    apply(
        &mut store,
        &format!("[{},{}]", write("A1", "1"), write("A12", "2")),
    );
    let nines = r#"[{"action":"writeCells","target":"Long!A:C","values":9}]"#;

    for (target, column) in [("Long!A:A", 0), ("Long!B1", 1)] {
        assert_eq!(codes(&apply(&mut store, nines).0), []);
        assert_eq!(codes(&apply(&mut store, &across("Data!A:A", target)).0), []);
        for row in 0..36 {
            let expected = match row {
                0 => 1.0,
                11 => 2.0,
                _ => 0.0,
            };
            let cell = store.get_cell(long, row, column);
            assert_eq!(
                cell.num().to_bits(),
                f64::to_bits(expected),
                "{target} {row}"
            );
            // Also below the last row that "Data" stores.
            let style = store.styles_as_json(&[cell.style()]);
            assert!(style.contains("$0.00"), "{target} {row}: {style}");
        }
    }

    let nines = r#"[{"action":"writeCells","target":"Wide!1:1","values":9}]"#;
    assert_eq!(codes(&apply(&mut store, nines).0), []);
    let row = across("Data!1:1", "Wide!1:1");
    assert_eq!(codes(&apply(&mut store, &row).0), []);
    for column in 0..20 {
        let expected = if column == 0 { 1.0 } else { 0.0 };
        let value = store.get_cell(wide, 0, column).num();
        assert_eq!(value.to_bits(), f64::to_bits(expected), "Wide {column}");
    }

    // A shorter sheet can't lose the rest without a word.
    for (long, short) in [("Long!C:C", "Data!C:C"), ("Wide!1:1", "Data!1:1")] {
        let refused = apply(&mut store, &across(long, short)).0;
        assert_eq!(codes(&refused)[0].0, ProblemCode::OutsideSheet, "{long}");
    }
}

#[test]
fn a_spill_comes_with_its_formula_or_as_values() {
    let formulas = [
        write("A1", r#"{"formula":"=SEQUENCE(3)"}"#),
        write("B1", r#"{"formula":"=A2*10"}"#),
        write("D1", "9"),
    ];
    for (source, more, expected) in [
        ("A1:A3", r#","parts":["values"]"#, "D1:1; D2:2; D3:3"),
        ("B1", r#","parts":["values"]"#, "D1:20"),
        ("A1:A2", "", "D1:1 =SEQUENCE(3); D2:2; D3:3"),
        ("A2:A3", "", ""),
        ("A2:A3", r#","parts":["values"]"#, "D1:2; D2:3"),
    ] {
        let mut store = store();
        apply(&mut store, &format!("[{}]", formulas.join(",")));
        let result = apply(&mut store, &copy(source, "D1", more)).0;
        assert_eq!(codes(&result), [], "{source}");
        store.recompute(0);
        assert_eq!(shown(&store, "D1:D12"), expected, "{source}{more}");
    }
}

/// The column holds exactly these values, so writing them again changes nothing.
fn assert_holds(store: &mut CellStore, target: &str, values: &str, case: &str) {
    let again = apply(store, &format!("[{}]", write(target, values))).0;
    assert_eq!(codes(&again)[0].0, ProblemCode::NoChange, "{case}");
}

/// Excel's results, one cell onto another.
#[test]
fn an_operation_calculates_with_the_cell_it_meets() {
    let formula = r#"{"formula":"=B1*2"}"#;
    let met_formula = r#"{"formula":"=B1+1"}"#;
    let no_value = r##"{"error":"#N/A"}"##;
    let divided = r##"{"error":"#DIV/0!"}"##;

    for (operation, copied, met, expected) in [
        ("add", "5", "10", "15"),
        ("add", "5", "null", "5"),
        ("add", "null", "null", "null"),
        ("add", r#""7""#, "10", "17"),
        ("subtract", "5", "null", "-5"),
        // As =0.30000000000000004-0.3 does in a cell.
        ("subtract", "0.3", "0.30000000000000004", "0"),
        ("multiply", "null", "10", "0"),
        ("divide", "5", "10", "2"),
        ("divide", "null", "10", divided),
        ("divide", "0", "null", divided),
        // What is no number leaves the cell as it is, and stays when it is met.
        ("add", r#""x""#, "10", "10"),
        ("add", "true", "10", "10"),
        ("add", no_value, "10", "10"),
        ("add", "5", r#""y""#, r#""y""#),
        ("add", "5", "true", "true"),
        ("add", formula, no_value, no_value),
        // Formulas are joined as texts.
        ("add", formula, "10", r#"{"formula":"=10+(E1*2)"}"#),
        ("subtract", formula, "null", r#"{"formula":"=0-(E1*2)"}"#),
        (
            "multiply",
            formula,
            met_formula,
            r#"{"formula":"=(B1+1)*(E1*2)"}"#,
        ),
        (
            "divide",
            r#""7""#,
            met_formula,
            r#"{"formula":"=(B1+1)/7"}"#,
        ),
        ("add", "null", met_formula, r#"{"formula":"=(B1+1)+0"}"#),
        ("add", "true", met_formula, met_formula),
    ] {
        let case = format!("{operation} {copied} to {met}");
        let mut store = store();
        apply(
            &mut store,
            &format!("[{},{}]", write("A1", copied), write("D1", met)),
        );
        store.recompute(0);

        let more = format!(r#","operation":"{operation}""#);
        let (result, made) = apply(&mut store, &copy("A1", "D1", &more));
        assert_ne!(result.status, EditStatus::Refused, "{case}");
        store.recompute(0);
        assert_holds(&mut store, "D1", expected, &case);

        if let Some(edit) = made {
            store.make_undo(&edit.changes.undo).unwrap();
            assert_holds(&mut store, "D1", met, &format!("undo {case}"));
        }
    }

    let only_styles = r#","operation":"add","parts":["styles"]"#;
    let refused = apply(&mut store(), &copy("A1", "D1", only_styles)).0;
    assert_eq!(codes(&refused)[0].0, ProblemCode::InvalidEdit);
}

#[test]
fn a_transposed_copy_turns_its_cells_and_references() {
    // Copied from D1:E3 to H10, as Excel turns them.
    for (formula, from, to, expected) in [
        ("=A1", "D1", "H10", "=H7"),
        ("=$A1", "E1", "H11", "=$A1"),
        ("=A$1", "D2", "I10", "=A$1"),
        ("=SUM(A1:B3)", "E2", "I11", "=SUM(H7:J8)"),
        ("=Sheet2!A1", "D3", "J10", "=Sheet2!H7"),
        ("=A:A", "E3", "J11", "=$H7:$XFD7"),
        ("=A1", "D1", "A1", "=#REF!"),
    ] {
        let cell = |address: &str| {
            let area: Area = from_json(&format!("\"{address}\"")).unwrap();
            area.first()
        };
        let turned = turned_formula(formula, cell(from), cell(to));
        assert_eq!(turned, expected, "{formula}");
    }

    let block = write("A1:C2", "[[1,2,3],[4,5,6]]");
    let formula = write("A3", r#"{"formula":"=B1+1"}"#);
    let turned = r#","transpose":true"#;
    for (source, target, expected) in [
        ("A1:C2", "D1", "D1:1; E1:4; D2:2; E2:5; D3:3; E3:6"),
        (
            "A1:B1",
            "D1:E4",
            "D1:1; E1:1; D2:2; E2:2; D3:1; E3:1; D4:2; E4:2",
        ),
        // Areas below each other lie beside each other.
        ("A1:B1,A2:B2", "D1", "D1:1; E1:4; D2:2; E2:5"),
        // B1 is one column right and two rows up: one row down and two columns left.
        ("A3", "F1", "F1:1 =D2+1"),
    ] {
        let mut store = store();
        apply(&mut store, &format!("[{block},{formula}]"));
        store.recompute(0);
        let (result, made) = apply(&mut store, &copy(source, target, turned));
        assert_eq!(codes(&result), [], "{source} to {target}");
        store.recompute(0);
        assert_eq!(shown(&store, "D1:H12"), expected, "{source} to {target}");
        store.make_undo(&made.unwrap().changes.undo).unwrap();
        store.recompute(0);
        assert_eq!(shown(&store, "D1:H12"), "", "undo {source} to {target}");
    }

    for target in ["A1", "B2", "A2:B4"] {
        let refused = apply(&mut store(), &copy("A1:B2", target, turned)).0;
        assert_eq!(codes(&refused)[0].0, ProblemCode::InvalidEdit, "{target}");
    }
}

#[test]
fn a_skipped_blank_leaves_its_target_alone() {
    let numbers = write("A1:A3", "[[1],[null],[3]]");
    let spill = write("A1", r#"{"formula":"=SEQUENCE(3)"}"#);
    let empty_text = write("A1:A3", r#"[[1],[""],[3]]"#);
    let bold = r#"{"action":"setCellStyle","target":"Data!D2","style":{"font":{"bold":true}}}"#;

    for (filled, source, more, expected, stays_bold) in [
        (&numbers, "A1:A3", "", r#"[[1],["b"],[3]]"#, true),
        (
            &numbers,
            "A1:A3",
            r#","parts":["styles"]"#,
            r#"[["a"],["b"],["c"]]"#,
            true,
        ),
        (
            &numbers,
            "A1:A3",
            r#","operation":"add""#,
            r#"[["a"],["b"],["c"]]"#,
            true,
        ),
        (&empty_text, "A1:A3", "", r#"[[1],[""],[3]]"#, false),
        // Excel doesn't take the rest of a spill for blanks: without its formula, it
        // clears the target.
        (&spill, "A2:A3", "", r#"[[null],[null],["c"]]"#, false),
        (
            &spill,
            "A2:A3",
            r#","parts":["values"]"#,
            r#"[[2],[3],["c"]]"#,
            true,
        ),
    ] {
        let case = format!("{source}{more}");
        let mut store = store();
        let target = write("D1:D3", r#"[["a"],["b"],["c"]]"#);
        apply(&mut store, &format!("[{filled},{target},{bold}]"));
        store.recompute(0);

        let edit = copy(source, "D1", &format!(r#","skipBlanks":true{more}"#));
        let (result, made) = apply(&mut store, &edit);
        assert_ne!(result.status, EditStatus::Refused, "{case}");
        let style = store.styles_as_json(&[store.get_cell(0, 1, 3).style()]);
        assert_eq!(style.contains("bold"), stays_bold, "{case}");
        store.recompute(0);
        assert_holds(&mut store, "D1:D3", expected, &case);

        if let Some(edit) = made {
            store.make_undo(&edit.changes.undo).unwrap();
            assert_holds(&mut store, "D1:D3", r#"[["a"],["b"],["c"]]"#, &case);
        }
    }
}

/// A1 is bold with two decimals and locked, B2 is open.
fn with_formats(protection: Option<&str>) -> CellStore {
    let mut store = store();
    let bold = r#"{"action":"setCellStyle","target":"Data!A1","style":{"font":{"bold":true},"numberFormat":{"code":"0.00"}}}"#;
    let open =
        r#"{"action":"setCellStyle","target":"Data!B2","style":{"protection":{"locked":false}}}"#;
    apply(
        &mut store,
        &format!("[{},{bold},{open}]", write("A1", "1.5")),
    );

    if let Some(json) = protection {
        let protect = SettingsChange::Protection(Some(Box::new(from_json(json).unwrap())));
        let of_sheet = DocumentChanges {
            settings: vec![(SheetId::new("s1").unwrap(), protect)],
            ..DocumentChanges::default()
        };
        store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
    }
    store
}

#[test]
fn a_protected_sheet_can_leave_out_the_formats_and_never_takes_the_lock() {
    let bold = r#"[{"numberFormat":{"code":"0.00"},"font":{"bold":true}"#;
    let unlocked = r#","protection":{"locked":false}}]"#;
    let bold_and_open = format!("{bold}{unlocked}");
    let bold_and_locked = format!("{bold}}}]");
    let only_open = r#"[{"protection":{"locked":false}}]"#;
    let no_formats = Some("{}");
    let formats = Some(r#"{"allowsFormattingCells":true}"#);

    for (protection, parts, value, style, reported) in [
        (None, "", 1.5, bold_and_locked.as_str(), false),
        (
            None,
            r#","parts":["styles"]"#,
            0.0,
            bold_and_locked.as_str(),
            false,
        ),
        (formats, "", 1.5, bold_and_open.as_str(), false),
        (
            formats,
            r#","parts":["styles"]"#,
            0.0,
            bold_and_open.as_str(),
            false,
        ),
        (no_formats, "", 1.5, only_open, true),
        (no_formats, r#","parts":["values"]"#, 1.5, only_open, false),
        (no_formats, r#","parts":["styles"]"#, 0.0, only_open, true),
        (
            None,
            r#","parts":["values","numberFormats"]"#,
            1.5,
            r#"[{"numberFormat":{"code":"0.00"},"protection":{"locked":false}}]"#,
            false,
        ),
    ] {
        let mut store = with_formats(protection);
        let result = apply(&mut store, &copy("A1", "B2", parts)).0;
        let case = format!("{protection:?} {parts}");
        assert_ne!(result.status, EditStatus::Refused, "{case}");
        assert_eq!(!codes(&result).is_empty(), reported, "{case}");

        let cell = store.get_cell(0, 1, 1);
        assert_eq!(cell.num().to_bits(), f64::to_bits(value), "{case}");
        assert_eq!(store.styles_as_json(&[cell.style()]), style, "{case}");
    }

    // Excel pastes formats onto the locked C2, and doesn't fill them over it.
    let only_formats =
        r#"[{"action":"ACTION","source":"Data!A1","target":"Data!TARGET","parts":["styles"]}]"#;
    for (action, target, status) in [
        ("copyCells", "C2", EditStatus::Changed),
        ("fillCells", "B1:C1", EditStatus::Refused),
    ] {
        let mut store = with_formats(formats);
        let edit = only_formats
            .replace("ACTION", action)
            .replace("TARGET", target);
        assert_eq!(apply(&mut store, &edit).0.status, status, "{action}");
    }

    // The locked C2 stays as it is.
    let mut store = with_formats(formats);
    let result = apply(&mut store, &copy("A1", "B2:C2", "")).0;
    assert_eq!(result.status, EditStatus::Refused);
    assert_eq!(store.get_cell(0, 1, 1).num().to_bits(), 0.0f64.to_bits());

    let options = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    let list = edits_from_json(&copy("A1", "B2:C2", "")).unwrap();
    let (result, _) = open(&mut store, |workbook| apply_edits(list, workbook, &options));
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(store.get_cell(0, 1, 1).num().to_bits(), 1.5f64.to_bits());
    let locked = store.get_cell(0, 1, 2).style();
    assert_eq!(store.styles_as_json(&[locked]), "[{}]");
}

#[test]
fn a_copy_without_borders_keeps_those_of_the_target() {
    let line =
        |edge: &str| format!(r##"{{"{edge}":{{"style":"thin","color":{{"rgb":"#ff0000"}}}}}}"##);
    let styled = |cell: &str, style: &str| {
        format!(r#"{{"action":"setCellStyle","target":"Data!{cell}","style":{style}}}"#)
    };
    let mut store = store();
    let source = format!(r#"{{"font":{{"bold":true}},"borders":{}}}"#, line("top"));
    let target = format!(
        r#"{{"font":{{"italic":true}},"borders":{}}}"#,
        line("bottom")
    );
    let edits = format!("[{},{}]", styled("A1", &source), styled("B1", &target));
    assert_eq!(codes(&apply(&mut store, &edits).0), []);

    let edit = copy("A1", "B1", r#","parts":["stylesWithoutBorders"]"#);
    assert_eq!(codes(&apply(&mut store, &edit).0), []);
    let shown = store.styles_as_json(&[store.get_cell(0, 0, 1).style()]);
    assert!(
        shown.contains(r#""bold":true"#) && !shown.contains("italic"),
        "{shown}"
    );
    assert!(
        shown.contains(r#""bottom""#) && !shown.contains(r#""top""#),
        "{shown}"
    );
}

#[test]
fn cells_from_outside_get_their_styles_from_a_list() {
    let mut store = store();
    let bold = r#"[{"action":"setCellStyle","target":"Data!A2","style":{"font":{"bold":true}}}]"#;
    apply(&mut store, bold);
    let (bold, style_count) = (store.get_cell(0, 1, 0).style(), store.styles.count());
    let edit = r#"[{"action":"writeCells","target":"Data!A1","values":[["Total",120],[null,95]],
        "styles":[{"font":{"italic":true}},{"numberFormat":{"code":"0.00"}}],
        "cellStyles":[[0,1],[null,1]]}]"#;

    // Nobody sees a number that a check would leave behind, but the list would grow.
    assert_eq!(codes(&check(&mut store, edit)), []);
    assert_eq!(store.styles.count(), style_count);

    let (result, made) = apply(&mut store, edit);
    assert_eq!(codes(&result), []);
    let style_at = |store: &CellStore, row, column| {
        store.styles_as_json(&[store.get_cell(0, row, column).style()])
    };
    assert_eq!(style_at(&store, 0, 0), r#"[{"font":{"italic":true}}]"#);
    assert_eq!(store.get_cell(0, 1, 0).style(), bold);
    for row in 0..2 {
        assert_eq!(
            style_at(&store, row, 1),
            r#"[{"numberFormat":{"code":"0.00"}}]"#
        );
    }
    assert_eq!(apply(&mut store, edit).0.status, EditStatus::Unchanged);

    store.make_undo(&made.unwrap().changes.undo).unwrap();
    assert_eq!(store.get_cell(0, 0, 0).style(), 0);
    assert_eq!(store.get_cell(0, 1, 0).style(), bold);

    let only_styles = r#"[{"action":"writeCells","target":"Data!A2",
        "styles":[{"numberFormat":{"code":"0.00"}}],"cellStyles":[[0]]}]"#;
    assert_eq!(codes(&apply(&mut store, only_styles).0), []);
    assert_eq!(
        style_at(&store, 1, 0),
        r#"[{"numberFormat":{"code":"0.00"}}]"#
    );
}

#[test]
fn a_style_of_null_shows_the_format_of_the_column_again() {
    let dollars = r#"[{"firstIndex":0,"lastIndex":1,"settings":{"format":{"numberFormat":{"code":"$0.00"}}}}]"#;
    let only_open = r#"[{"numberFormat":{"code":"$0.00"},"protection":{"locked":false}}]"#;

    // A1 is bold, and B2 is open.
    for (protection, address, row, column, expected) in [
        (None, "A1", 0, 0, None),
        (None, "B2", 1, 1, None),
        (Some(r#"{"allowsFormattingCells":true}"#), "A1", 0, 0, None),
        // As with every paste, a protected sheet leaves the cell as open as it is.
        (
            Some(r#"{"allowsFormattingCells":true}"#),
            "B2",
            1,
            1,
            Some(only_open),
        ),
    ] {
        let case = format!("{address} {protection:?}");
        let mut store = with_formats(protection);
        let columns = DocumentChanges {
            settings: vec![(
                SheetId::new("s1").unwrap(),
                SettingsChange::Columns(from_json(dollars).unwrap()),
            )],
            ..DocumentChanges::default()
        };
        store.make_confirmed(&[Change::Document(columns)]).unwrap();
        let own = store.get_cell(0, row, column).style();
        assert_ne!(own, 0, "{case}");

        let edit = format!(
            r#"[{{"action":"writeCells","target":"Data!{address}","styles":[null],"cellStyles":[[0]]}}]"#
        );
        let (result, made) = apply(&mut store, &edit);
        assert_eq!(codes(&result), [], "{case}");
        let after = store.get_cell(0, row, column).style();
        match expected {
            None => assert_eq!(after, 0, "{case}"),
            Some(style) => assert_eq!(store.styles_as_json(&[after]), style, "{case}"),
        }

        let again = apply(&mut store, &edit).0;
        assert_eq!(again.status, EditStatus::Unchanged, "{case}");
        store.make_undo(&made.unwrap().changes.undo).unwrap();
        assert_eq!(store.get_cell(0, row, column).style(), own, "undo {case}");
    }
}

#[test]
fn values_alone_go_into_merged_cells_only_from_merged_ones() {
    let content = r#","parts":["values"]"#;
    let across = r#","parts":["values"],"transpose":true"#;
    for (merged, source, target, more, is_refused) in [
        ("D1:D2", "A1:A2", "D1", content, true),
        ("D2:D3", "A1:A2", "D1:D4", content, true),
        ("D1:E1", "A1:A2", "D1", across, true),
        ("D1:D2", "A1", "D1", content, true),
        ("D1:D3", "A1:A2", "D1", content, true),
        ("D1:D2", "A1:A2", "D1", r#","parts":["content"]"#, false),
        ("D1:D2", "A1:A2", "D1", r#","parts":["styles"]"#, false),
        ("D3:D4", "A1:A2", "D1", content, false),
    ] {
        let case = format!("{source} to {target}{more}, {merged} merged");
        let mut store = store();
        let merge = format!(r#"{{"id":"m1","area":"{merged}"}}"#);
        put(&mut store, &[("merge", &merge)]);
        apply(&mut store, &format!("[{}]", write("A1:A2", "[[1],[2]]")));

        let result = apply(&mut store, &copy(source, target, more)).0;
        assert_eq!(result.status == EditStatus::Refused, is_refused, "{case}");
        if is_refused {
            assert_eq!(codes(&result)[0].0, ProblemCode::SplitsMerge, "{case}");
        }

        if source == "A1:A2" {
            put(&mut store, &[("merge", r#"{"id":"m2","area":"A1:A2"}"#)]);
            let from_merged = apply(&mut store, &copy(source, target, more)).0;
            let is_other_size = merged == "D1:D3";
            let refused = from_merged.status == EditStatus::Refused;
            assert_eq!(refused, is_other_size, "merged {case}");
        }
    }
}

#[test]
fn a_copy_names_the_objects_that_stay_behind() {
    let mut store = store();
    put(&mut store, &[("merge", r#"{"id":"m1","area":"A1:B1"}"#)]);
    let named = |store: &mut CellStore, source: &str, more: &str| {
        let result = apply(store, &copy(source, "D5", more)).0;
        let problems = result.problems.as_slice().iter();
        let left_out = problems.filter(|problem| problem.code == ProblemCode::EditNotSupported);
        left_out
            .map(|problem| problem.message.clone())
            .collect::<Vec<_>>()
    };

    let merged = "The merged cells of Data!A1:A2 aren't copied.";
    assert_eq!(named(&mut store, "A1:A2", ""), [merged]);
    assert!(named(&mut store, "A2:A3", "").is_empty());
    assert!(named(&mut store, "A1:A2", r#","parts":["content"]"#).is_empty());

    // A table and a drawing stay behind only where all of them would have come along.
    let table = r#"{"id":"t1","name":"Sales","area":"A5:B7","columns":[{"id":"a","name":"a"},{"id":"b","name":"b"}]}"#;
    let corner = |cell: &str| format!(r#"{{"cell":"{cell}","xOffsetInEmu":0,"yOffsetInEmu":1}}"#);
    let slicer = format!(
        r#"{{"id":"s1","name":"Region","anchor":{{"span":{{"from":{},"to":{}}}}},"connections":[]}}"#,
        corner("A9"),
        corner("B11")
    );
    put(&mut store, &[("table", table), ("slicer", &slicer)]);
    for (source, expected) in [
        ("A5:B7", vec!["The tables of Data!A5:B7 aren't copied."]),
        ("A6:B7", vec![]),
        ("A9:B12", vec!["The slicers of Data!A9:B12 aren't copied."]),
        ("A9:B10", vec![]),
    ] {
        assert_eq!(named(&mut store, source, ""), expected);
    }
}
