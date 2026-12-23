use std::io::Write;

use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::{Area, CellError, Row};

use super::{relationship, root};
use crate::error::Result;
use crate::linked_workbooks::{LinkedCell, LinkedSheet, LinkedValue, LinkedWorkbook};
use crate::package::relationships::Target;
use crate::package::{NewPart, PackageWriter};
use crate::sheet::{write_value, WrittenValue};
use crate::xml::text::push_escaped;

pub(super) fn write_linked_workbook<W: Write>(
    mut part: NewPart<W>,
    linked: &LinkedWorkbook,
) -> Result<PackageWriter<W>> {
    let target = Target::External(linked.address.clone());
    let id = part.relate(&relationship("externalLinkPath"), target)?;

    let mut xml = root("externalLink");
    xml.push_str(&format!("<externalBook r:id=\"{id}\">"));
    if !linked.sheets.is_empty() {
        xml.push_str("<sheetNames>");
        for sheet in &linked.sheets {
            xml.push_str("<sheetName val=\"");
            push_escaped(&mut xml, &sheet.name);
            xml.push_str("\"/>");
        }

        xml.push_str("</sheetNames>");
    }
    push_names(&mut xml, linked);
    if !linked.sheets.is_empty() {
        xml.push_str("<sheetDataSet>");
        for (index, sheet) in linked.sheets.iter().enumerate() {
            let mark = if sheet.is_unread {
                " refreshError=\"1\""
            } else {
                ""
            };
            xml.push_str(&format!("<sheetData sheetId=\"{index}\"{mark}>"));
            push_cells(&mut xml, sheet);
            xml.push_str("</sheetData>");
        }
        xml.push_str("</sheetDataSet>");
    }

    xml.push_str("</externalBook></externalLink>");
    part.write(xml.as_bytes())?;
    part.finish()
}

fn push_names(xml: &mut String, linked: &LinkedWorkbook) {
    if linked.names.is_empty() {
        return;
    }

    xml.push_str("<definedNames>");
    for defined in &linked.names {
        xml.push_str("<definedName name=\"");
        push_escaped(xml, &defined.name);
        xml.push_str("\" refersTo=\"=");
        push_escaped(xml, &defined.formula);
        xml.push('"');
        if let Some(sheet) = defined.sheet {
            xml.push_str(&format!(" sheetId=\"{sheet}\""));
        }
        xml.push_str("/>");
    }
    xml.push_str("</definedNames>");
}

fn push_cells(xml: &mut String, sheet: &LinkedSheet) {
    let mut cells: Vec<&LinkedCell> = sheet.cells.iter().collect();
    cells.sort_by_key(|cell| cell.at);

    let mut open_row: Option<Row> = None;
    for LinkedCell { at, value } in cells {
        if open_row != Some(at.row) {
            if open_row.is_some() {
                xml.push_str("</row>");
            }
            xml.push_str(&format!("<row r=\"{}\">", at.row.index() + 1));
            open_row = Some(at.row);
        }

        xml.push_str("<cell r=\"");
        write_area(Area::new(*at, *at), xml);
        let (value_type, written) = match value {
            // Excel has neither infinity nor NaN.
            LinkedValue::Number(number) if !number.is_finite() => {
                (" t=\"e\"", WrittenValue::Error(CellError::Num))
            }
            LinkedValue::Number(number) => ("", WrittenValue::Number(*number)),
            LinkedValue::Bool(is_true) => (" t=\"b\"", WrittenValue::Bool(*is_true)),
            LinkedValue::Text(text) => (" t=\"str\"", WrittenValue::ResultText(text)),
            LinkedValue::Error(error) => (" t=\"e\"", WrittenValue::Error(*error)),
        };
        xml.push_str(&format!("\"{value_type}>"));
        write_value(xml, "", written);
        xml.push_str("</cell>");
    }

    if open_row.is_some() {
        xml.push_str("</row>");
    }
}
