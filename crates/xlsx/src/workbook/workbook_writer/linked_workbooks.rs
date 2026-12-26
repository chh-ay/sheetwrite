use std::io::Write;

use sheetwrite_base::place::Area;
use sheetwrite_base::value::CellError;

use super::relationship;
use crate::error::Result;
use crate::package::relationships::Target;
use crate::package::{NewPart, PackageWriter};
use crate::problem::subjects::LINKED_WORKBOOKS;
use crate::sheet::{write_value, WrittenValue};
use crate::workbook::linked_workbooks::LinkedCell;
use crate::workbook::linked_workbooks::LinkedSheet;
use crate::workbook::linked_workbooks::LinkedValue;
use crate::workbook::linked_workbooks::LinkedWorkbook;
use crate::xml::spreadsheet::spreadsheet_part;
use crate::xml::writer::Element;

pub(super) fn write_linked_workbook<W: Write>(
    mut part: NewPart<W>,
    linked: &LinkedWorkbook,
) -> Result<PackageWriter<W>> {
    let target = Target::External(linked.address.clone());
    let id = part.relate(&relationship("externalLinkPath"), target)?;

    let mut xml = String::new();
    let mut root = spreadsheet_part(&mut xml, LINKED_WORKBOOKS.word).content();
    let mut book = root
        .child("externalBook")
        .attribute("r:id", id.as_str())
        .content();
    if !linked.sheets.is_empty() {
        let mut names = book.child("sheetNames").content();
        for sheet in &linked.sheets {
            names
                .child("sheetName")
                .attribute("val", sheet.name.as_str());
        }
    }
    if !linked.names.is_empty() {
        let mut names = book.child("definedNames").content();
        for defined in &linked.names {
            let formula = format!("={}", defined.formula);
            names
                .child("definedName")
                .attribute("name", defined.name.as_str())
                .attribute("refersTo", formula.as_str())
                .optional_attribute("sheetId", defined.sheet);
        }
    }
    if !linked.sheets.is_empty() {
        let mut sheets = book.child("sheetDataSet").content();
        for (index, sheet) in linked.sheets.iter().enumerate() {
            let data = sheets.child("sheetData").attribute("sheetId", index);
            let error = sheet.is_unread.then_some(true);
            write_rows(
                &mut data.optional_attribute("refreshError", error).content(),
                sheet,
            );
        }
    }

    book.end();
    root.end();
    part.write(xml.as_bytes())?;
    part.finish()
}

fn write_rows(data: &mut Element<'_>, sheet: &LinkedSheet) {
    let mut cells: Vec<&LinkedCell> = sheet.cells.iter().collect();
    cells.sort_by_key(|cell| cell.at);

    for cells_of_row in cells.chunk_by(|one, next| one.at.row == next.at.row) {
        let row = cells_of_row[0].at.row.index() + 1;
        let mut written_row = data.child("row").attribute("r", row).content();
        for LinkedCell { at, value } in cells_of_row {
            let (value_type, written) = match value {
                // Excel has neither infinity nor NaN.
                LinkedValue::Number(number) if !number.is_finite() => {
                    (Some("e"), WrittenValue::Error(CellError::Num))
                }
                LinkedValue::Number(number) => (None, WrittenValue::Number(*number)),
                LinkedValue::Bool(is_true) => (Some("b"), WrittenValue::Bool(*is_true)),
                LinkedValue::Text(text) => (Some("str"), WrittenValue::ResultText(text)),
                LinkedValue::Error(error) => (Some("e"), WrittenValue::Error(*error)),
            };
            let cell = written_row.child("cell");
            let mut content = cell
                .attribute("r", Area::new(*at, *at))
                .optional_attribute("t", value_type)
                .content();
            write_value(content.cell_content(), "", written);
        }
    }
}
