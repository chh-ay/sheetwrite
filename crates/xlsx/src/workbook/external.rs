//! Links to other workbooks: the `externalLink` parts a workbook lists in
//! `<externalReferences>`. Formulas name a link by its place in that list,
//! `[1]Annual!C10`; the part keeps the linked file's sheet names and the
//! values Excel last read from it, which a formula shows until the file is
//! opened again.

use crate::convert::usize_from_u32;
use crate::error::{Limit, Result};
use crate::io::Input;
use crate::limits::Limits;
use crate::number::{parse_index, parse_number, push_number, push_whole, NumberText};
use crate::opc::{attribute_text, Relationship};
use crate::reference::{parse_cell, push_cell, CellAddress};
use crate::schema::{MAIN_NAMESPACE, MAIN_NAMESPACES, RELATIONSHIPS, XML_DECLARATION};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name, Attributes};
use crate::xml::text::{decode_escapes, decode_text, push_escaped, push_utf8};
use crate::zip::percent_decoded;

/// The relationship type of the linked file, beside the office document ones.
const LINK_PATH: &str = "externalLinkPath";

/// One linked workbook.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalBook {
    /// The linked file as the link names it, such as `Budget.xlsx` or
    /// `file:///C:\Reports\Budget.xlsx`.
    pub target: String,
    /// The linked file's sheets that formulas read, with their saved values.
    pub sheets: Vec<ExternalSheet>,
}

/// One sheet of a linked workbook.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExternalSheet {
    /// The sheet's name in the linked file.
    pub name: String,
    /// The saved values, row by row.
    pub cells: Vec<ExternalCell>,
}

/// A saved value of a linked sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalCell {
    /// Where the value is on its sheet.
    pub address: CellAddress,
    /// The value.
    pub value: ExternalValue,
}

/// What a linked cell held when Excel last read it.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalValue {
    /// A number; a date is its serial.
    Number(f64),
    /// `TRUE` or `FALSE`.
    Boolean(bool),
    /// Text.
    Text(String),
    /// An error value, such as `#N/A`.
    Error(String),
}

impl ExternalBook {
    /// The linked file's name without its folder and with its `%20`-style
    /// escapes read, such as `Budget 2024.xlsx`: how a formula in the editor
    /// names the book.
    #[must_use]
    pub fn file_name(&self) -> String {
        let target = self.target.as_str();
        let name = target
            .rfind(['/', '\\'])
            .map_or(target, |slash| &target[slash + 1..]);
        percent_decoded(name.as_bytes())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_else(|| name.to_owned())
    }
}

/// The element the link reader is inside.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Elsewhere,
    SheetNames,
    SheetData,
    Value,
}

/// What the link reader holds between tokens.
struct LinkRead {
    book: ExternalBook,
    /// The `r:id` of `<externalBook>`; a DDE or OLE link has none.
    relationship_id: Option<String>,
    place: Place,
    sheet: Option<usize>,
    cell: Option<(CellAddress, CellType)>,
    text: String,
    cells: u64,
}

/// The `t` of a linked cell.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CellType {
    Number,
    Boolean,
    Text,
    Error,
}

/// Reads the `externalLink` part in `xml`, whose relationships are
/// `relationships`; `None` for a link that is not to a workbook.
pub(crate) fn read_link<I: Input>(
    xml: &mut XmlReader<I>,
    relationships: &[Relationship],
    limits: &Limits,
) -> Result<Option<ExternalBook>> {
    let mut read = LinkRead {
        book: ExternalBook::default(),
        relationship_id: None,
        place: Place::Elsewhere,
        sheet: None,
        cell: None,
        text: String::new(),
        cells: 0,
    };
    loop {
        match xml.next()? {
            Token::Start { name: span } => {
                let name = xml.bytes(span);
                if xml.depth() == 1 && !declares_namespace(name, xml.attributes(), MAIN_NAMESPACES)
                {
                    return Ok(None);
                }
                read.start(local_name(name), xml.depth(), xml.attributes(), limits)?;
            }
            Token::End => read.end(xml.depth()),
            Token::Text(span) if read.place == Place::Value => {
                decode_text(xml.bytes(span), &mut read.text)?;
            }
            Token::Literal(span) if read.place == Place::Value => {
                push_utf8(xml.bytes(span), &mut read.text)?;
            }
            Token::Text(_) | Token::Literal(_) => {}
            Token::Finish => break,
        }
    }
    let Some(id) = read.relationship_id else {
        return Ok(None);
    };
    let related = relationships
        .iter()
        .find(|relationship| relationship.id == id);
    Ok(related.map(|relationship| ExternalBook {
        target: relationship.target.clone(),
        sheets: read.book.sheets,
    }))
}

impl LinkRead {
    fn start(
        &mut self,
        name: &[u8],
        depth: usize,
        attributes: Attributes<'_>,
        limits: &Limits,
    ) -> Result<()> {
        match (self.place, depth, name) {
            (Place::Elsewhere, 2, b"externalBook") => {
                self.relationship_id =
                    attribute(attributes, |qualified| local_name(qualified) == b"id")?;
            }
            (Place::Elsewhere, 3, b"sheetNames") => self.place = Place::SheetNames,
            (Place::SheetNames, 4, b"sheetName") => {
                if self.book.sheets.len() >= usize_from_u32(limits.sheets_max) {
                    return Err(Limit::Sheets.into());
                }
                let name = attribute(attributes, |qualified| qualified == b"val")?;
                self.book.sheets.push(ExternalSheet {
                    name: name.unwrap_or_default(),
                    cells: Vec::new(),
                });
            }
            (Place::Elsewhere, 4, b"sheetData") => {
                let written = attribute(attributes, |qualified| qualified == b"sheetId")?;
                self.sheet = written
                    .and_then(|id| parse_index(id.as_bytes()))
                    .map(usize_from_u32);
                self.place = Place::SheetData;
            }
            (Place::SheetData, 6, b"cell") => {
                self.cells += 1;
                if self.cells > limits.cells_max {
                    return Err(Limit::Cells.into());
                }
                self.cell = parse_link_cell(attributes);
            }
            (Place::SheetData, 7, b"v") if self.cell.is_some() => {
                self.text.clear();
                self.place = Place::Value;
            }
            _ => {}
        }
        Ok(())
    }

    /// Leaves the element that ended with the reader `depth` elements deep.
    fn end(&mut self, depth: usize) {
        match (self.place, depth) {
            (Place::Value, 6) => {
                self.place = Place::SheetData;
                self.keep_value();
            }
            (Place::SheetNames, 2) | (Place::SheetData, 3) => self.place = Place::Elsewhere,
            (Place::SheetData, 5) => self.cell = None,
            _ => {}
        }
    }

    /// Keeps the value just read for the cell it belongs to.
    fn keep_value(&mut self) {
        let Some((address, kind)) = self.cell.take() else {
            return;
        };
        decode_escapes(&mut self.text, 0);
        let text = std::mem::take(&mut self.text);
        let value = match kind {
            CellType::Number => match parse_number(text.as_bytes()) {
                Some(number) => ExternalValue::Number(number),
                None => return,
            },
            CellType::Boolean => ExternalValue::Boolean(text == "1"),
            CellType::Text => ExternalValue::Text(text),
            CellType::Error => ExternalValue::Error(text),
        };
        if let Some(sheet) = self.sheet.and_then(|index| self.book.sheets.get_mut(index)) {
            sheet.cells.push(ExternalCell { address, value });
        }
    }
}

/// The text of the first attribute whose name `matches`.
fn attribute(
    mut attributes: Attributes<'_>,
    matches: impl Fn(&[u8]) -> bool,
) -> Result<Option<String>> {
    attributes
        .find(|attribute| matches(attribute.name))
        .map(|attribute| attribute_text(attribute.value))
        .transpose()
}

/// The address and type of a linked `<cell>`; `None` without a readable `r`.
fn parse_link_cell(attributes: Attributes<'_>) -> Option<(CellAddress, CellType)> {
    let mut address = None;
    let mut kind = CellType::Number;
    for attribute in attributes {
        match attribute.name {
            b"r" => address = parse_cell(attribute.value),
            b"t" => {
                kind = match attribute.value {
                    b"b" => CellType::Boolean,
                    b"e" => CellType::Error,
                    b"str" | b"s" | b"inlineStr" => CellType::Text,
                    _ => CellType::Number,
                };
            }
            _ => {}
        }
    }
    address.map(|at| (at, kind))
}

/// The `externalLink` part of `book` and its relationships part, which
/// names the linked file.
pub(crate) fn push_link(
    xml: &mut Vec<u8>,
    relationships: &mut Vec<u8>,
    book: &ExternalBook,
    number_text: NumberText,
) -> Result<()> {
    xml.extend_from_slice(XML_DECLARATION.as_bytes());
    xml.extend_from_slice(b"<externalLink xmlns=\"");
    xml.extend_from_slice(MAIN_NAMESPACE.as_bytes());
    xml.extend_from_slice(b"\" xmlns:r=\"");
    xml.extend_from_slice(RELATIONSHIPS.as_bytes());
    xml.extend_from_slice(b"\"><externalBook r:id=\"rId1\"><sheetNames>");
    for sheet in &book.sheets {
        xml.extend_from_slice(b"<sheetName val=\"");
        push_escaped(xml, &sheet.name);
        xml.extend_from_slice(b"\"/>");
    }
    xml.extend_from_slice(b"</sheetNames>");
    if book.sheets.iter().any(|sheet| !sheet.cells.is_empty()) {
        xml.extend_from_slice(b"<sheetDataSet>");
        for (id, sheet) in (0_u64..).zip(&book.sheets) {
            push_sheet_data(xml, (id, sheet), number_text)?;
        }
        xml.extend_from_slice(b"</sheetDataSet>");
    }
    xml.extend_from_slice(b"</externalBook></externalLink>");

    relationships.extend_from_slice(XML_DECLARATION.as_bytes());
    relationships.extend_from_slice(
        concat!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        "<Relationship Id=\"rId1\" Type=\""
    )
        .as_bytes(),
    );
    relationships.extend_from_slice(RELATIONSHIPS.as_bytes());
    relationships.push(b'/');
    relationships.extend_from_slice(LINK_PATH.as_bytes());
    relationships.extend_from_slice(b"\" Target=\"");
    push_escaped(relationships, &book.target);
    relationships.extend_from_slice(b"\" TargetMode=\"External\"/></Relationships>");
    Ok(())
}

/// The `<sheetData>` of one linked sheet, numbered `id`, whose cells are in
/// row order.
fn push_sheet_data(
    xml: &mut Vec<u8>,
    (id, sheet): (u64, &ExternalSheet),
    number_text: NumberText,
) -> Result<()> {
    if sheet.cells.is_empty() {
        return Ok(());
    }
    xml.extend_from_slice(b"<sheetData sheetId=\"");
    push_whole(xml, id);
    xml.extend_from_slice(b"\">");
    let mut row = None;
    for cell in &sheet.cells {
        if row != Some(cell.address.row) {
            if row.is_some() {
                xml.extend_from_slice(b"</row>");
            }
            xml.extend_from_slice(b"<row r=\"");
            push_whole(xml, u64::from(cell.address.row) + 1);
            xml.extend_from_slice(b"\">");
            row = Some(cell.address.row);
        }
        xml.extend_from_slice(b"<cell r=\"");
        push_cell(xml, cell.address);
        let kind: &[u8] = match cell.value {
            ExternalValue::Number(_) => b"\"><v>",
            ExternalValue::Boolean(_) => b"\" t=\"b\"><v>",
            ExternalValue::Text(_) => b"\" t=\"str\"><v>",
            ExternalValue::Error(_) => b"\" t=\"e\"><v>",
        };
        xml.extend_from_slice(kind);
        match &cell.value {
            ExternalValue::Number(number) => push_number(xml, *number, number_text)?,
            ExternalValue::Boolean(truth) => xml.push(if *truth { b'1' } else { b'0' }),
            ExternalValue::Text(text) | ExternalValue::Error(text) => push_escaped(xml, text),
        }
        xml.extend_from_slice(b"</v></cell>");
    }
    xml.extend_from_slice(b"</row></sheetData>");
    Ok(())
}
