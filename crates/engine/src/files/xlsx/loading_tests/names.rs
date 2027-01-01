//! The names of a file, and the formulas that read them.

use sheetwrite_document::{ObjectScope, ProblemCode, ShortText};

use super::{formula, load, problems, shown, write_workbook_with, Extras};
use crate::sheet_handle::SheetHandle;

#[test]
fn formulas_use_the_names_of_the_file() {
    let names = "<definedName name=\"Rate\">Sheet2!$A$1</definedName>\
         <definedName name=\"Doubled\">Rate*2</definedName>\
         <definedName name=\"_sheetwrite_marks_1a_1\" hidden=\"1\">Sheet2!$A$1</definedName>\
         <definedName name=\"Own\" localSheetId=\"1\">Sheet1!$A$1</definedName>";
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><f>Rate+1</f></c><c r=\"B1\"><f>Doubled</f></c>\
             <c r=\"C1\"><f>Own</f></c><c r=\"D1\"><f>_sheetwrite_marks_1a_1</f></c></row>",
            "<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"B1\"><f>Own</f></c></row>",
        ],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    let first: Vec<String> = (0..4)
        .map(|column| shown(&store, attached.sheets[0], 0, column))
        .collect();
    assert_eq!(first, ["5", "8", "#NAME?", "#NAME?"]);
    assert_eq!(shown(&store, attached.sheets[1], 0, 1), "5");
}

#[test]
fn a_name_stays_hidden_and_keeps_its_comment() {
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>4</v></c></row>"],
        &Extras {
            names: "<definedName name=\"Rate\" hidden=\"1\" comment=\"From the bank\">\
                    Sheet1!$A$1</definedName>\
                    <definedName name=\"Twice\" comment=\"Both\">Rate*2</definedName>\
                    <definedName name=\"Plain\">Sheet1!$A$1</definedName>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);

    assert_eq!(problems(&attached), []);
    let document = store.document();
    let notes = ["Rate", "Twice", "Plain"].map(|name| {
        let defined = document.own_name(&ObjectScope::Workbook, name).unwrap();
        let comment = defined.comment.as_ref().map(ShortText::as_str);
        (comment, defined.is_hidden)
    });
    assert_eq!(
        notes,
        [
            (Some("From the bank"), true),
            (Some("Both"), false),
            (None, false)
        ]
    );
}

/// An older Excel takes one value of a name for several cells: the one in the formula's row or
/// column. Excel shows that as `@`.
#[test]
fn an_old_formula_takes_one_value_of_a_name_for_several_cells() {
    let names = "<definedName name=\"Prices\">Sheet1!$A$1:$A$3</definedName>\
         <definedName name=\"Across\">Sheet1!$A$1:$C$1</definedName>\
         <definedName name=\"Block\">Sheet1!$A$1:$B$2</definedName>\
         <definedName name=\"Same\">Prices</definedName>\
         <definedName name=\"Moved\">OFFSET(Sheet1!$A$1,0,0,3,1)</definedName>\
         <definedName name=\"Rate\">Sheet1!$C$1</definedName>\
         <definedName name=\"Own\">Sheet1!$C$1</definedName>\
         <definedName name=\"Own\" localSheetId=\"1\">Sheet1!$A$1:$A$3</definedName>";
    let cases = [
        ("Prices", "=@Prices", "2"),
        ("prices*2", "=@prices*2", "4"),
        ("IF(A1=1,Prices,0)", "=@IF(A1=1,Prices,0)", "2"),
        ("SUM(Prices*2)", "=SUM(@Prices*2)", "4"),
        ("SUM(Prices)", "=SUM(Prices)", "6"),
        ("SUMPRODUCT(Prices*2)", "=SUMPRODUCT(Prices*2)", "12"),
        ("Block", "=@Block", "#VALUE!"),
        ("Same", "=@Same", "2"),
        ("Moved+1", "=@Moved+1", "3"),
        ("Sheet1!Prices", "=@Sheet1!Prices", "2"),
        ("Sheet2!Own", "=@Sheet2!Own", "2"),
        ("Own", "=Own", "7"),
        ("Rate*2", "=Rate*2", "14"),
        ("SUM(@Prices)", "=SUM(@Prices)", "2"),
    ];
    let row: String = cases
        .iter()
        .map(|(written, _, _)| format!("<c><f>{written}</f></c>"))
        .collect();
    let file = write_workbook_with(
        &[
            &format!(
                "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><v>5</v></c>\
                 <c r=\"C1\"><v>7</v></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"D2\"/>{row}</row>\
                 <row r=\"3\"><c r=\"A3\"><v>3</v></c></row>\
                 <row r=\"9\"><c r=\"A9\"><f>Prices</f></c><c r=\"B9\"><f>Across</f></c></row>"
            ),
            "<row r=\"3\"><c r=\"B3\"><f>Own</f></c></row>",
        ],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    let sheet = attached.sheets[0];
    for (column, (written, text, value)) in (4..).zip(cases) {
        assert_eq!(formula(&store, sheet, 1, column).as_deref(), Some(text));
        assert_eq!(shown(&store, sheet, 1, column), value, "{written}");
    }
    assert_eq!(shown(&store, sheet, 8, 0), "#VALUE!");
    assert_eq!(shown(&store, sheet, 8, 1), "5");
    assert_eq!(shown(&store, attached.sheets[1], 2, 1), "3");
}

#[test]
fn a_shared_formula_takes_one_value_of_a_name_in_every_cell() {
    let file = write_workbook_with(
        &[
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\"><f t=\"shared\" si=\"0\" ref=\"B1:B2\">Prices+A1</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f t=\"shared\" si=\"0\"/></c></row>",
        ],
        &Extras {
            names: "<definedName name=\"Prices\">Sheet1!$A$1:$A$2</definedName>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(formula(&store, sheet, 1, 1).as_deref(), Some("=@Prices+A2"));
    assert_eq!(shown(&store, sheet, 0, 1), "2");
    assert_eq!(shown(&store, sheet, 1, 1), "4");
}

#[test]
fn an_array_formula_keeps_every_value_of_a_name() {
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\" cm=\"1\"><f t=\"array\" ref=\"B1:B2\">Prices</f></c>\
             <c r=\"C1\"><f t=\"array\" ref=\"C1\">SUM(Prices*2)</f></c></row>\
             <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>"],
        &Extras {
            names: "<definedName name=\"Prices\">Sheet1!$A$1:$A$2</definedName>",
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    assert_eq!(formula(&store, sheet, 0, 1).as_deref(), Some("=Prices"));
    assert_eq!(shown(&store, sheet, 1, 1), "2");
    assert_eq!(shown(&store, sheet, 0, 2), "6");
}

/// Binding each name on its own goes through all others every time: minutes for these.
#[test]
fn many_names_load_in_one_pass() {
    let names: String = (1..=20_000)
        .map(|row| format!("<definedName name=\"N_{row}\">Sheet1!$A$1*{row}</definedName>"))
        .collect();
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\"><f>N_20000</f></c></row>"],
        &Extras {
            names: &names,
            ..Extras::default()
        },
    );

    let (store, attached) = load(file);
    assert_eq!(problems(&attached), []);
    assert_eq!(shown(&store, attached.sheets[0], 0, 1), "40000");
}

#[test]
fn reports_only_the_names_that_are_lost() {
    let names = "<definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Sheet1!$A$1:$A$900\
         </definedName><definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"0\" hidden=\"1\">\
         Sheet1!$A$1</definedName><definedName name=\"_xlnm.Criteria\" localSheetId=\"0\">\
         Sheet1!$A$1</definedName>";
    let file = write_workbook_with(
        &["<row r=\"1\"><c r=\"A1\"><v>4</v></c><c r=\"B1\"><v>5</v></c></row>"],
        &Extras {
            names,
            ..Extras::default()
        },
    );

    let (mut store, attached) = load(file);
    assert_eq!(
        problems(&attached),
        [(
            ProblemCode::NameNotLoaded,
            "The name _xlnm.Criteria can't be used here.".to_owned()
        )]
    );
    let sheet = attached.sheets[0];
    store.set_formula(sheet, 0, 1, "=ROWS(Print_Area)", 0);
    store.recompute(sheet);
    assert_eq!(store.get_cell(sheet, 0, 1).num(), 900.0);
    assert_eq!(
        store.sheets[SheetHandle::from_raw(sheet)].cells.row_count(),
        1
    );
}
