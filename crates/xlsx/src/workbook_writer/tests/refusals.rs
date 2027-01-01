//! Workbooks with which this crate's reader or Excel couldn't open the file.

use std::io::Write;

use sheetwrite_base::{Area, CellError};

use super::{cell, formula, hidden, plain_sheet, write, write_sheet, write_with_tables};
use crate::address::parse_area;
use crate::{
    DefinedName, FileTable, LinkedName, LinkedWorkbook, NewSheet, NewWorkbook, RowHeight,
    RowSettings, Visibility, WrittenCell, WrittenFormula, WrittenValue,
};

/// An output that must stay empty.
struct Untouched;

impl Write for Untouched {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        panic!("a refused workbook was started")
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn reason(workbook: NewWorkbook) -> String {
    workbook.write_to(Untouched).unwrap_err().to_string()
}

fn table(name: &str, area: &str) -> FileTable {
    super::table(&format!(r#""name":"{name}","area":"{area}""#), &["a", "b"])
}

fn one_sheet() -> NewWorkbook {
    NewWorkbook {
        sheets: vec![plain_sheet()],
        ..NewWorkbook::default()
    }
}

#[test]
fn sheets_need_names_of_their_own_and_one_to_show() {
    let named = |name: &str| NewSheet {
        name: name.to_owned(),
        ..NewSheet::default()
    };
    let with = |sheets: &[NewSheet]| {
        reason(NewWorkbook {
            sheets: sheets.to_vec(),
            ..NewWorkbook::default()
        })
    };

    assert_eq!(with(&[]), "A workbook needs a sheet that isn't hidden.");
    let hidden = NewSheet {
        visibility: Visibility::Hidden,
        ..plain_sheet()
    };
    assert_eq!(
        with(&[hidden]),
        "A workbook needs a sheet that isn't hidden."
    );

    assert_eq!(
        with(&[named("Data"), named("DATA")]),
        "A sheet has a name that Excel refuses or that another sheet has (the sheet \"DATA\")."
    );
    let too_long = "x".repeat(32);
    for name in ["", "a/b", "'a", &too_long] {
        assert!(with(&[named(name)]).contains(&format!("(the sheet \"{name}\")")));
    }
}

#[test]
fn row_settings_that_no_program_could_read_are_refused_by_their_row() {
    let height = |points| {
        Some(RowHeight {
            points,
            is_custom: true,
        })
    };
    let settings = hidden(2, 4);

    for run in [
        RowSettings {
            height: height(-1.0),
            ..settings
        },
        RowSettings {
            height: height(f64::NAN),
            ..settings
        },
        RowSettings {
            outline_level: 8,
            ..settings
        },
        RowSettings {
            style: Some(1),
            ..settings
        },
    ] {
        let sheet = NewSheet {
            rows: vec![run],
            ..plain_sheet()
        };

        assert_eq!(
            reason(NewWorkbook {
                sheets: vec![sheet],
                ..NewWorkbook::default()
            }),
            "The settings of a row are impossible (the row 3 of the sheet Data)."
        );
    }
}

#[test]
fn names_need_a_formula_and_a_sheet_that_exists() {
    let named = |name: &str, sheet, text: &str| DefinedName {
        name: name.to_owned(),
        sheet,
        formula: text.to_owned(),
        is_hidden: false,
        comment: None,
    };

    for names in [
        &[named("Rate", Some(7), "5")][..],
        &[named("Rate", None, "")],
        &[named("RATE", None, "5"), named("Rate", None, "6")],
    ] {
        let message = reason(NewWorkbook {
            names: names.to_vec(),
            ..one_sheet()
        });
        assert_eq!(
            message,
            "A name has no formula or belongs to a sheet that doesn't exist (the name \"Rate\")."
        );
    }
}

#[test]
fn tables_need_names_columns_and_cells_of_their_own() {
    let on_missing_sheet = FileTable {
        sheet: 1,
        ..table("T", "A1:B3")
    };
    let rate = DefinedName {
        name: "t".to_owned(),
        sheet: None,
        formula: "5".to_owned(),
        is_hidden: false,
        comment: None,
    };

    for (tables, names) in [
        (&[table("t", "D1:E3"), table("T", "A1:B3")][..], &[][..]),
        (&[table("T", "A1:B3")], &[rate]),
        (&[table("T", "A1:C3")], &[]),
        (&[table("T", "A1:B1")], &[]),
        (&[table("One", "B3:C5"), table("T", "A1:B3")], &[]),
        (&[on_missing_sheet], &[]),
    ] {
        let last = tables.last().unwrap();
        let message = reason(NewWorkbook {
            names: names.to_vec(),
            tables: tables.to_vec(),
            ..one_sheet()
        });
        assert_eq!(
            message,
            format!(
                "A table is incomplete, its columns don't fit, or its name is taken (the table \"{}\").",
                last.table.name.as_str()
            ),
        );
    }
}

#[test]
fn a_table_is_not_written_without_what_it_has() {
    let filtered = FileTable {
        is_filtered: true,
        ..table("T", "A1:B3")
    };
    let with = |setting: &str| {
        super::table(
            &format!(r#""name":"T","area":"A1:B3",{setting}"#),
            &["a", "b"],
        )
    };

    for (unwritten, what) in [
        (filtered, "filter"),
        (with(r#""filter":{"columns":[]}"#), "filter"),
        (
            with(r#""sortKeys":[{"columnId":"xlsx-table-1-column-1","by":{"value":{}}}]"#),
            "sorting",
        ),
        (with(r#""style":{"name":"TableStyleMedium2"}"#), "style"),
    ] {
        let message = reason(NewWorkbook {
            tables: vec![unwritten],
            ..one_sheet()
        });
        assert_eq!(
            message,
            format!(
                "A table has something that can't be written yet (the {what} of the table \"T\")."
            )
        );
    }
}

/// Formulas refer to a link by its place, so none can be left out.
#[test]
fn a_link_that_cannot_be_written_is_refused() {
    let book = LinkedWorkbook {
        address: "a.xlsx".to_owned(),
        sheets: Vec::new(),
        names: Vec::new(),
    };
    let with_lost_name = LinkedWorkbook {
        names: vec![LinkedName {
            name: "Total".to_owned(),
            sheet: Some(0),
            formula: "1".to_owned(),
        }],
        ..book.clone()
    };

    for second in [None, Some(with_lost_name)] {
        let message = reason(NewWorkbook {
            linked_workbooks: vec![Some(book.clone()), second],
            ..one_sheet()
        });
        assert_eq!(
            message,
            "A link to another workbook is incomplete (the link [2])."
        );
    }
}

#[test]
fn cells_that_no_program_could_read_are_refused_by_their_address() {
    let area = |text: &str| parse_area(text.as_bytes()).unwrap();
    let one = WrittenValue::Number(1.0);
    let with = |kind| WrittenCell {
        formula: Some(kind),
        ..cell("B2", one)
    };

    for (written, fault) in [
        (cell("B2", WrittenValue::SharedText(0)), "refers to a text"),
        (
            WrittenCell {
                style: 1,
                ..cell("B2", one)
            },
            "has a format",
        ),
        (formula("B2", "", one), "formula"),
        (with(WrittenFormula::Xml("<f>1</f>")), "formula"),
        (with(WrittenFormula::SharedUse { index: 0 }), "formula"),
        (
            with(WrittenFormula::Array {
                area: area("B1:B2"),
                text: "1",
            }),
            "formula",
        ),
        (
            with(WrittenFormula::Spilling {
                area: area("A2:B2"),
                text: "1",
            }),
            "formula",
        ),
        (
            with(WrittenFormula::SharedFirst {
                index: 0,
                area: area("C2:C3"),
                text: "1",
            }),
            "formula",
        ),
    ] {
        let message = write_sheet(&plain_sheet(), &[written])
            .unwrap_err()
            .to_string();
        assert!(message.contains(fault), "{message}");
        assert!(message.ends_with("(the cell Data!B2)."), "{message}");
    }
}

#[test]
fn every_sheet_is_written_once() {
    let cells: &[WrittenCell<'_>] = &[cell("A1", WrittenValue::Error(CellError::Na))];
    assert!(write(one_sheet(), &[cells]).is_ok());

    let missing = write(one_sheet(), &[]).unwrap_err().to_string();
    assert!(
        missing.ends_with("(the sheet Data wasn't written)."),
        "{missing}"
    );
    assert!(write(one_sheet(), &[cells, cells]).is_err());
}

#[test]
fn a_formula_inside_the_area_of_another_is_refused() {
    let one = WrittenValue::Number(1.0);
    let array = WrittenCell {
        formula: Some(WrittenFormula::Array {
            area: parse_area(b"A1:B2").unwrap(),
            text: "{1,2;3,4}",
        }),
        ..cell("A1", one)
    };

    assert!(write_sheet(&plain_sheet(), &[array, cell("B2", one)]).is_ok());
    assert!(write_sheet(&plain_sheet(), &[array, formula("B3", "1", one)]).is_ok());
    let message = write_sheet(&plain_sheet(), &[array, formula("B2", "1", one)])
        .unwrap_err()
        .to_string();
    assert!(message.ends_with("(the cell Data!B2)."), "{message}");
}

/// So many equal characters compress as well as a ZIP bomb.
#[test]
fn a_long_text_opens_again_and_a_longer_one_is_refused() {
    let longest = "\u{e9}".repeat(32_767);
    let file = write_sheet(
        &plain_sheet(),
        &[cell("A1", WrittenValue::TypedText(&longest))],
    )
    .unwrap();
    super::open(file);

    let too_long = format!("{longest}a");
    for value in [
        WrittenValue::TypedText(&too_long),
        WrittenValue::ResultText(&too_long),
    ] {
        let message = write_sheet(&plain_sheet(), &[cell("A1", value)])
            .unwrap_err()
            .to_string();
        assert!(
            message.ends_with("Excel's limit (the cell Data!A1)."),
            "{message}"
        );
    }
}

/// Excel refuses the whole workbook for one such formula. One cell is allowed.
#[test]
fn a_formula_that_fills_cells_of_a_table_is_refused() {
    let area = |text: &str| parse_area(text.as_bytes()).unwrap();
    let filling = |filled: Area| {
        let formula = Some(WrittenFormula::Spilling {
            area: filled,
            text: "_xlfn.SEQUENCE(1,2)",
        });
        WrittenCell {
            formula,
            ..WrittenCell::new(filled.first(), WrittenValue::Number(1.0))
        }
    };
    let without_header = super::table(
        r#""name":"T","area":"B2:C4","hideHeader":true"#,
        &["a", "b"],
    );
    let write_filled = |place| {
        let tables = std::slice::from_ref(&without_header);
        write_with_tables(tables, &plain_sheet(), &[filling(area(place))])
    };

    for allowed in ["B2", "D2:E2", "B5:C5", "A1:F1"] {
        assert!(write_filled(allowed).is_ok(), "{allowed}");
    }
    for refused in ["B2:C2", "C3:D3", "A4:B4", "B1:B2"] {
        let message = write_filled(refused).unwrap_err().to_string();
        assert!(
            message.contains("fills several cells of a table"),
            "{message}"
        );
    }
}
