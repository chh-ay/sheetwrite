//! Texts from another program, on a real store. What they become is recorded in Excel, except
//! that a formula needs the app's word.

use sheetwrite_base::{Area, CellError};
use sheetwrite_document::{
    apply_edits, blocks_from_bytes, edits_from_json, edits_with_blocks, from_json, BlockParts,
    BlockSize, CellBlockBuilder, CellInput, CellOffset, Change, DocumentChanges, EditOptions,
    EditResult, EditStatus, NewIds, OnRefusedCell, Opening, ProblemCode, ProblemSeverity,
    SettingsChange, SheetArea, SheetId,
};

use super::locks::protect;
use super::{apply, apply_list, codes, open, put, store};
use crate::store::CellStore;

const ACCOUNTING: &str = r#"_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)"#;

/// What `$5` brings.
const DOLLARS: &str = "$#,##0_);[Red]($#,##0)";
const DATE: &str = "m/d/yyyy";

pub(super) fn paste(values: &str, more: &str) -> String {
    format!(
        r#"[{{"action":"writeCells","target":"Data!A1","values":{values},"parseTexts":true{more}}}]"#
    )
}

pub(super) fn with_format(code: &str) -> String {
    format!(r#","styles":{{"own":{{"numberFormat":{{"code":"{code}"}}}}}},"cellStyles":[["own"]]"#)
}

pub(super) fn type_text(text: &str) -> String {
    format!(r#"[{{"action":"enterText","target":"Data!A1","text":"{text}"}}]"#)
}

pub(super) fn give_format(store: &mut CellStore, cell: &str, style: &str) {
    let edit = format!(r#"[{{"action":"setCellStyle","target":"Data!{cell}","style":{style}}}]"#);
    assert_eq!(apply(store, &edit).0.status, EditStatus::Changed);
}

pub(super) fn content(store: &CellStore, address: &str) -> CellInput<'static> {
    let area: Area = from_json(&format!("\"{address}\"")).unwrap();
    let sheet_id = SheetId::new("s1").unwrap();
    let block = store.typed_content(&SheetArea { sheet_id, area }).unwrap();
    let cell = block
        .content()
        .unwrap()
        .cell(CellOffset { row: 0, column: 0 });
    match CellInput::from_block(cell.unwrap()).unwrap() {
        CellInput::Blank => CellInput::Blank,
        CellInput::Number(number) => CellInput::Number(number),
        CellInput::Bool(is_true) => CellInput::Bool(is_true),
        CellInput::Error(error) => CellInput::Error(error),
        CellInput::Text(text) => CellInput::Text(text.into_owned().into()),
        CellInput::Formula(text) => CellInput::Formula(text.into_owned().into()),
    }
}

/// Of A1, empty for General.
pub(super) fn format_code(store: &CellStore) -> String {
    let style = store.styles_as_json(&[store.get_cell(0, 0, 0).style()]);
    let code = style.split_once(r#""code":""#).map(|(_, rest)| rest);
    let end = code.and_then(|rest| rest.split_once(r#""}"#));
    end.map_or(String::new(), |(own, _)| own.to_owned())
}

fn text(own: &'static str) -> CellInput<'static> {
    CellInput::Text(own.into())
}

fn set_languages(store: &mut CellStore) {
    let columns = r#"[
        {"firstIndex":1,"lastIndex":1,"settings":{"numberLocale":"de-DE"}},
        {"firstIndex":2,"lastIndex":2,"settings":{"numberLocale":"it-IT"}}
    ]"#;
    let settings = SettingsChange::Columns(from_json(columns).unwrap());
    let of_sheet = DocumentChanges {
        settings: vec![(SheetId::new("s1").unwrap(), settings)],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(of_sheet)]).unwrap();
}

#[test]
fn a_pasted_text_is_read_for_a_general_cell() {
    let number = CellInput::Number;
    for (given, expected, code) in [
        (r#""007""#, number(7.0), ""),
        (r#""15%""#, number(0.15), "0%"),
        (r#""1/15/2026""#, number(46_037.0), "m/d/yyyy"),
        (r#""1/15/2026 ""#, number(46_037.0), "m/d/yyyy"),
        (r#""true""#, CellInput::Bool(true), ""),
        (r##""#N/A""##, CellInput::Error(CellError::Na), ""),
        // Behind a blank, only a number is read.
        (r#""  12  ""#, number(12.0), ""),
        (r#"" 15%""#, number(0.15), "0%"),
        (r#"" 1/15/2026""#, text(" 1/15/2026"), ""),
        (r#"" 10:30""#, text(" 10:30"), ""),
        (r#"" TRUE""#, text(" TRUE"), ""),
        (r##"" #N/A""##, text(" #N/A"), ""),
        // No text becomes a formula, and an apostrophe stays.
        (r#""=SUM(B1)""#, text("=SUM(B1)"), ""),
        (r#""+B1""#, text("+B1"), ""),
        (r#""'0123""#, text("'0123"), ""),
        // An accounting zero says nothing without its format.
        (r#"" $-   ""#, text(" $-   "), ""),
        (r#""""#, CellInput::Blank, ""),
        (r#""  ""#, text("  "), ""),
        // What the app has read itself.
        (r#"{"text":"007"}"#, text("007"), ""),
        ("7.5", number(7.5), ""),
        (r#"{"formula":"=B1"}"#, CellInput::Formula("=B1".into()), ""),
    ] {
        let mut store = store();
        apply(&mut store, &paste(&format!("[[{given}]]"), ""));
        assert_eq!(content(&store, "A1"), expected, "{given}");
        assert_eq!(format_code(&store), code, "{given}");
    }
}

#[test]
fn a_format_that_comes_along_decides_how_a_text_is_read() {
    let date = CellInput::Number(46_037.0);
    for (code, given, expected, shown_in) in [
        ("# ?/?", "1/2", CellInput::Number(0.5), "# ?/?"),
        ("# ?/?", " 1/2", CellInput::Number(0.5), "# ?/?"),
        ("# ?/?", " 1 1/2", CellInput::Number(1.5), "# ?/?"),
        // Recorded only when typed into such a cell.
        ("0.00", "1/2", CellInput::Number(0.5), "0.00"),
        ("m/d/yyyy", " 1/15/2026", date.clone(), "m/d/yyyy"),
        ("@", "1/15/2026", text("1/15/2026"), "@"),
        // A date isn't shown as 46037, although General came along. Otherwise General says
        // nothing about the text, so a blank in front counts.
        ("General", "1/15/2026", date, "m/d/yyyy"),
        ("General", " 1/2", text(" 1/2"), "General"),
        ("General", " 10:30", text(" 10:30"), "General"),
        (ACCOUNTING, " $-   ", CellInput::Number(0.0), ACCOUNTING),
        (
            ACCOUNTING,
            " $1,234.50 ",
            CellInput::Number(1234.5),
            ACCOUNTING,
        ),
        (ACCOUNTING, "-", text("-"), ACCOUNTING),
    ] {
        let mut store = store();
        let edit = paste(&format!(r#"[["{given}"]]"#), &with_format(code));
        apply(&mut store, &edit);
        assert_eq!(content(&store, "A1"), expected, "{given:?} in {code}");
        assert_eq!(format_code(&store), shown_in, "{given:?} in {code}");
    }

    // Where none comes along, the cell's own says only whether it is a text cell.
    let mut store = store();
    for (code, given, expected) in [
        ("@", "1/15/2026", text("1/15/2026")),
        ("0.00", "15%", CellInput::Number(0.15)),
        (ACCOUNTING, " $-   ", text(" $-   ")),
    ] {
        give_format(
            &mut store,
            "A1",
            &format!(r#"{{"numberFormat":{{"code":"{code}"}}}}"#),
        );
        apply(&mut store, &paste(&format!(r#"[["{given}"]]"#), ""));
        assert_eq!(content(&store, "A1"), expected, "{given:?} on {code}");
        assert_eq!(format_code(&store), code, "{given:?} on {code}");
    }
}

/// Recorded in Excel. Pasted, `1/2` is the 2nd of January also there.
#[test]
fn a_cell_for_fractions_reads_them_when_typed_and_gives_way_to_a_date() {
    let as_text = |text: &str| paste(&format!(r#"[["{text}"]]"#), "");
    for (edit, number, code) in [
        (type_text("1/2"), Some(0.5), "# ?/?"),
        (type_text("3/4"), Some(0.75), "# ?/?"),
        (type_text("1 1/2"), Some(1.5), "# ?/?"),
        (type_text("13/2"), Some(6.5), "# ?/?"),
        (type_text("1/2/2026"), Some(46_024.0), "m/d/yyyy"),
        // The day is in the clock's year.
        (as_text("1/2"), None, "d-mmm"),
        (as_text("0 1/2"), Some(0.5), "# ?/?"),
    ] {
        let mut store = store();
        give_format(&mut store, "A1", r##"{"numberFormat":{"code":"# ?/?"}}"##);
        apply(&mut store, &edit);
        let CellInput::Number(found) = content(&store, "A1") else {
            panic!("{edit}");
        };
        assert!(
            number.is_none_or(|expected| expected == found),
            "{edit}: {found}"
        );
        assert_eq!(format_code(&store), code, "{edit}");
    }
}

/// What an edit makes of A1 when it has a number format, and the format afterwards.
fn in_a_cell_with(own: &str, edit: &str) -> (CellInput<'static>, String) {
    let mut store = store();
    let style = format!(r#"{{"numberFormat":{{"code":"{own}"}}}}"#);
    give_format(&mut store, "A1", &style);
    apply(&mut store, edit);
    (content(&store, "A1"), format_code(&store))
}

/// Recorded in Excel, typed and pasted alike.
#[test]
fn a_text_of_another_kind_replaces_a_format_but_not_one_of_plain_numbers_or_amounts() {
    for (own, text, number, code) in [
        ("0%", "15%", 0.15, "0%"),
        ("0%", "$5", 5.0, DOLLARS),
        ("0.00", "5", 5.0, "0.00"),
        ("0.00", "15%", 0.15, "0.00"),
        ("0.00", "$5", 5.0, "0.00"),
        ("0.00", "1/15/2026", 46_037.0, "0.00"),
        ("#,##0", "15%", 0.15, "#,##0"),
        ("#,##0", "$5", 5.0, "#,##0"),
        ("#,##0", "1/15/2026", 46_037.0, "#,##0"),
        ("$#,##0.00", "15%", 0.15, "$#,##0.00"),
        ("$#,##0.00", "$5", 5.0, "$#,##0.00"),
        ("$#,##0.00", "1/15/2026", 46_037.0, "$#,##0.00"),
        (ACCOUNTING, "5", 5.0, ACCOUNTING),
        (ACCOUNTING, "15%", 0.15, "0%"),
        (ACCOUNTING, "$5", 5.0, DOLLARS),
        (ACCOUNTING, "1/15/2026", 46_037.0, DATE),
        (DATE, "5", 5.0, DATE),
        (DATE, "15%", 0.15, "0%"),
        (DATE, "$5", 5.0, DOLLARS),
        (DATE, "1/15/2026", 46_037.0, DATE),
        (DATE, "10:30", 0.4375, "h:mm"),
        ("h:mm", "15%", 0.15, "0%"),
        ("h:mm", "1/15/2026", 46_037.0, DATE),
        ("h:mm", "10:30", 0.4375, "h:mm"),
        ("# ?/?", "15%", 0.15, "0%"),
        ("# ?/?", "$5", 5.0, DOLLARS),
        ("0.00E+00", "15%", 0.15, "0%"),
        ("0.00E+00", "1/15/2026", 46_037.0, DATE),
    ] {
        for edit in [paste(&format!(r#"[["{text}"]]"#), ""), type_text(text)] {
            let expected = (CellInput::Number(number), code.to_owned());
            assert_eq!(in_a_cell_with(own, &edit), expected, "{edit} in {own}");
        }
    }
}

/// Not recorded in Excel: as before, only General takes these formats.
#[test]
fn a_grouped_or_scientific_number_leaves_a_date_cell_its_format() {
    for (text, number, in_general) in [("1,234", 1234.0, "#,##0"), ("1E3", 1000.0, "0.00E+00")] {
        for edit in [paste(&format!(r#"[["{text}"]]"#), ""), type_text(text)] {
            for (own, code) in [(DATE, DATE), ("General", in_general)] {
                let expected = (CellInput::Number(number), code.to_owned());
                assert_eq!(in_a_cell_with(own, &edit), expected, "{edit} in {own}");
            }
        }
    }
}

/// Recorded in Excel. Over a percent cell, the editor adds the sign to a digit.
#[test]
fn a_fraction_and_a_percentage_are_read_by_the_cell_only_when_typed() {
    let is_this_year =
        |input: &CellInput<'_>| matches!(input, CellInput::Number(day) if *day > 40_000.0);
    for (own, pasted, typed) in [
        ("0.00", "0.00", "0.00"),
        ("$#,##0.00", "$#,##0.00", "$#,##0.00"),
        (ACCOUNTING, "d-mmm", "# ?/?"),
    ] {
        let (input, code) = in_a_cell_with(own, &paste(r#"[["1/2"]]"#, ""));
        assert!(is_this_year(&input), "{input:?} in {own}");
        assert_eq!(code, pasted, "pasted into {own}");

        let expected = (CellInput::Number(0.5), typed.to_owned());
        assert_eq!(in_a_cell_with(own, &type_text("1/2")), expected, "{own}");
    }
    for edit in [paste(r#"[["1/2"]]"#, ""), type_text("1/2")] {
        // A time cell isn't recorded; it reads a date, as before.
        for (own, code) in [(DATE, DATE), ("h:mm", "d-mmm")] {
            let (input, found) = in_a_cell_with(own, &edit);
            assert!(is_this_year(&input), "{input:?} in {own}");
            assert_eq!(found, code, "{own}");
        }
    }

    let (input, code) = in_a_cell_with("0%", &paste(r#"[["1/2"]]"#, ""));
    assert!(is_this_year(&input), "{input:?}");
    assert_eq!(code, "d-mmm");
    for (edit, expected, code) in [
        (paste(r#"[["5"]]"#, ""), CellInput::Number(5.0), "0%"),
        (type_text("5%"), CellInput::Number(0.05), "0%"),
        (type_text("1/2%"), CellInput::Number(0.005), "0%"),
        (type_text("1/15/2026%"), text("1/15/2026%"), "0%"),
        (
            paste(r#"[["1/15/2026"]]"#, ""),
            CellInput::Number(46_037.0),
            DATE,
        ),
    ] {
        assert_eq!(
            in_a_cell_with("0%", &edit),
            (expected, code.to_owned()),
            "{edit}"
        );
    }
}

#[test]
fn a_packed_block_is_read_like_rows() {
    let packed = || {
        let size = BlockSize::new(1, 2).unwrap();
        let mut block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
        for (column, own) in [(0, "007"), (1, "1/2")] {
            let source = text(own).source(&mut block).unwrap();
            block
                .set_content(CellOffset { row: 0, column }, source)
                .unwrap();
        }
        blocks_from_bytes([block.finish().to_bytes()]).unwrap()
    };

    let mut store = store();
    let as_it_is = paste(r#"{"block":0}"#, "").replace(r#","parseTexts":true"#, "");
    apply_list(&mut store, edits_with_blocks(&as_it_is, packed()).unwrap());
    assert_eq!(content(&store, "A1"), text("007"));
    assert_eq!(content(&store, "B1"), text("1/2"));

    let read = paste(r#"{"block":0}"#, "");
    apply_list(&mut store, edits_with_blocks(&read, packed()).unwrap());
    assert_eq!(content(&store, "A1"), CellInput::Number(7.0));
    // The day is in the clock's year.
    let date = content(&store, "B1");
    assert!(
        matches!(date, CellInput::Number(day) if day > 40_000.0),
        "{date:?}"
    );
}

/// The formats stay out, and the texts are still read for them.
#[test]
fn a_protected_sheet_takes_the_values_without_the_formats() {
    for (code, given, expected, shown_in) in [
        ("# ?/?", "1/2", 0.5, ""),
        ("General", "1/15/2026", 46_037.0, "m/d/yyyy"),
    ] {
        let mut store = store();
        give_format(&mut store, "A1", r#"{"protection":{"locked":false}}"#);
        protect(&mut store, "{}");

        let edit = paste(&format!(r#"[["{given}"]]"#), &with_format(code));
        let result = apply(&mut store, &edit).0;
        assert_eq!(result.status, EditStatus::Changed, "{given}");
        assert_eq!(codes(&result).len(), 1, "says that the format stayed out");
        assert_eq!(
            content(&store, "A1"),
            CellInput::Number(expected),
            "{given}"
        );
        assert_eq!(format_code(&store), shown_in, "{given}");
    }
}

/// The date's format comes, and the bold that came along doesn't.
#[test]
fn a_protected_sheet_takes_only_the_format_that_a_text_brings() {
    let mut store = store();
    give_format(&mut store, "A1", r#"{"protection":{"locked":false}}"#);
    protect(&mut store, "{}");

    let bold = r#","styles":{"own":{"font":{"bold":true}}},"cellStyles":[["own"]]"#;
    apply(&mut store, &paste(r#"[["1/15/2026"]]"#, bold));
    assert_eq!(content(&store, "A1"), CellInput::Number(46_037.0));
    assert_eq!(format_code(&store), DATE);
    let style = store.styles_as_json(&[store.get_cell(0, 0, 0).style()]);
    assert!(!style.contains("bold"), "{style}");
}

#[test]
fn a_text_beside_a_skipped_cell_brings_its_format() {
    let mut store = store();
    put(
        &mut store,
        &[("protectedRange", r#"{"id":"r1","areas":["B1"]}"#)],
    );
    let list = edits_from_json(&paste(r#"[["1/15/2026","5"]]"#, "")).unwrap();
    let options = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    let (result, _) = open(&mut store, &NewIds::new(Opening::new(1)), |workbook| {
        apply_edits(list, workbook, &options)
    });
    assert_eq!(result.status, EditStatus::Changed);
    assert_eq!(content(&store, "A1"), CellInput::Number(46_037.0));
    assert_eq!(format_code(&store), DATE);
    assert_eq!(content(&store, "B1"), CellInput::Blank);
}

/// The places of the note about lost digits. Empty without one.
fn digits_lost(result: &EditResult) -> Vec<String> {
    let mut notes = result.problems.iter();
    let Some(note) = notes.find(|problem| problem.code == ProblemCode::LostDigits) else {
        return Vec::new();
    };
    assert_eq!(note.severity, ProblemSeverity::Warning);
    assert_eq!(result.status, EditStatus::Changed);
    let first = note.location.as_ref().map(ToString::to_string);
    let places = note.places.as_ref().map_or_else(
        || first.iter().cloned().collect(),
        |all| {
            all.as_slice()
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        },
    );
    assert_eq!(places.first(), first.as_ref());
    assert_eq!(places.len(), usize::try_from(note.count).unwrap());
    places
}

#[test]
fn a_text_with_more_digits_than_a_number_holds_is_named() {
    for (given, is_named) in [
        ("123456789012345", false),
        ("1234567890123456", true),
        ("12345678901234567", true),
        // Nothing is lost where the last digits were 0.
        ("4111111111111110", false),
        ("12345678901234500", false),
        ("1234567890123456.7", true),
        ("123456789012345.67", false),
        ("0.30000000000000004", false),
        ("-4111111111111111", true),
        ("4,111,111,111,111,111", true),
        ("$4,111,111,111,111,111", true),
        ("4111111111111111%", true),
        ("0000000000000000007", false),
        ("0041111111111111", false),
        ("123456789012345E5", false),
        ("1E+20", false),
        ("41111111111111111x", false),
        ("=4111111111111111", false),
    ] {
        let in_a1: &[&str] = if is_named { &["Data!A1"] } else { &[] };
        for edit in [type_text(given), paste(&format!(r#"[["{given}"]]"#), "")] {
            let (result, _) = apply(&mut store(), &edit);
            assert_eq!(digits_lost(&result), in_a1, "{edit}");

            // A text cell keeps them all.
            let mut with_text = store();
            give_format(&mut with_text, "A1", r#"{"numberFormat":{"code":"@"}}"#);
            let (result, _) = apply(&mut with_text, &edit);
            assert!(digits_lost(&result).is_empty(), "{edit}");
        }
    }

    // A number of the app is what it is.
    let (result, _) = apply(&mut store(), &paste("[[4111111111111111]]", ""));
    assert!(digits_lost(&result).is_empty());
}

#[test]
fn lost_digits_are_named_as_areas_of_the_cells_that_were_written() {
    const CARD: &str = r#""4111111111111111""#;
    let block = format!(r#"[[{CARD},"1"],[{CARD},{CARD}],["5",{CARD}]]"#);
    let (result, _) = apply(&mut store(), &paste(&block, ""));
    assert_eq!(digits_lost(&result), ["Data!A1:A2", "Data!B2:B3"]);

    let mut store = store();
    put(
        &mut store,
        &[("protectedRange", r#"{"id":"r1","areas":["B1"]}"#)],
    );
    let both = paste(&format!("[[{CARD},{CARD}]]"), "");
    let (refused, _) = apply(&mut store, &both);
    assert_eq!(refused.status, EditStatus::Refused);
    assert!(digits_lost(&refused).is_empty());

    let list = edits_from_json(&both).unwrap();
    let options = EditOptions {
        on_refused_cell: OnRefusedCell::Skip,
        ..EditOptions::default()
    };
    let (result, _) = open(&mut store, &NewIds::new(Opening::new(1)), |workbook| {
        apply_edits(list, workbook, &options)
    });
    assert_eq!(digits_lost(&result), ["Data!A1"]);

    // B2 is in both areas.
    let crossing = type_text("4111111111111111").replace("Data!A1", "Data!B1:B4,A2:C2");
    let (result, _) = apply(&mut self::store(), &crossing);
    assert_eq!(digits_lost(&result), ["Data!A2", "Data!B1:B4", "Data!C2"]);

    // The cells of an earlier edit in the list aren't named again.
    let list = format!(
        r#"[{{"action":"writeCells","target":"Data!A1:A2","values":[[1],[2]]}},
            {{"action":"enterText","target":"Data!A2","text":{CARD}}}]"#
    );
    let (result, _) = apply(&mut store, &list);
    assert_eq!(digits_lost(&result), ["Data!A2"]);
}

#[test]
fn a_pasted_formula_runs_only_where_the_app_allows_it() {
    for (given, expected) in [
        (r#""=B1+1""#, CellInput::Formula("=B1+1".into())),
        // One broken line must not stop the others.
        (r#""=B1+""#, text("=B1+")),
        (r#""=""#, text("=")),
        (r#"" =B1""#, text(" =B1")),
        (r#"{"text":"=B1"}"#, text("=B1")),
    ] {
        let mut store = store();
        let edit = paste(&format!("[[{given}]]"), "");
        let runs = edit.replace(
            r#""parseTexts":true"#,
            r#""parseTexts":{"runFormulas":true}"#,
        );
        apply(&mut store, &runs);
        assert_eq!(content(&store, "A1"), expected, "{given}");

        give_format(&mut store, "A1", r#"{"numberFormat":{"code":"@"}}"#);
        apply(&mut store, &runs);
        let is_formula = matches!(content(&store, "A1"), CellInput::Formula(_));
        assert!(!is_formula, "{given} in a text cell");
    }
}

/// B is German, whose signs the engine knows, and C is Italian.
#[test]
fn each_text_is_read_in_the_language_of_its_column() {
    let mut store = store();
    set_languages(&mut store);
    let (_, made) = apply(
        &mut store,
        &paste(r#"[["1,234","1,5"],["x","1/15/2026"]]"#, ""),
    );
    assert_eq!(content(&store, "A1"), CellInput::Number(1234.0));
    assert_eq!(content(&store, "B1"), CellInput::Number(1.5));
    assert_eq!(content(&store, "A2"), text("x"));
    assert_eq!(content(&store, "B2"), text("1/15/2026"));

    store.make_undo(&made.unwrap().changes.undo).unwrap();
    for cell in ["A1", "B1", "A2", "B2"] {
        assert_eq!(content(&store, cell), CellInput::Blank, "undo of {cell}");
    }
    assert_eq!(format_code(&store), "", "undo of the format");

    let (refused, made) = apply(&mut store, &paste(r#"[["1","2","3"]]"#, ""));
    assert!(made.is_none());
    assert_eq!(refused.status, EditStatus::Refused);
    let message = &refused.problems.first().unwrap().message;
    assert!(message.contains("\"it-IT\""), "{message}");
}
