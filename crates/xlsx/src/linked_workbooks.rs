use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{CellError, CellPos};

use crate::address::parse_cell;
use crate::error::{Result, SheetFault};
use crate::input::Input;
use crate::number::{parse_bool, parse_index, parse_number};
use crate::package::relationships::{Relationship, Target};
use crate::problem::{PROGRAM_LINK, UNKNOWN_ERROR};
use crate::spreadsheet::{check_root, has_flag, parse_error, read_text, relationship_id};
use crate::subjects::LINKED_WORKBOOKS;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use sheetwrite_document::FileProblems;

/// Far more than a workbook has; each takes memory even without a name.
const SHEETS_MAX: usize = 65_536;

/// Another workbook that formulas refer to, with what Excel read from it last.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedWorkbook {
    /// Where it is, as the file spells it, such as `Budget%202024.xlsx`.
    pub address: String,
    pub sheets: Vec<LinkedSheet>,
    pub names: Vec<LinkedName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedName {
    pub name: String,
    /// The place of its sheet in the workbook's list; `None` for a name of the whole workbook.
    pub sheet: Option<usize>,
    /// As that workbook spells it, without `=`. Its references don't say which workbook they mean.
    pub formula: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedSheet {
    pub name: String,
    /// The cells that formulas refer to, as far as they weren't blank.
    pub cells: Vec<LinkedCell>,
    /// The file has nothing about its cells, so they are `#REF!` and not blank.
    pub is_unread: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LinkedCell {
    pub at: CellPos,
    pub value: LinkedValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkedValue {
    Number(f64),
    Bool(bool),
    Text(String),
    Error(CellError),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueType {
    Number,
    Bool,
    Text,
    Error,
}

impl LinkedWorkbook {
    /// `None` for a link that isn't to a workbook but to a running program (DDE or OLE).
    pub(crate) fn read(
        xml: &mut XmlReader<impl Input>,
        relationships: &[Relationship],
        problems: &mut FileProblems,
    ) -> Result<Option<Self>> {
        check_root(xml, LINKED_WORKBOOKS.word.as_bytes())?;

        let mut book_address = None;
        let mut sheets: Vec<LinkedSheet> = Vec::new();
        let mut names = Vec::new();
        let mut current = 0;

        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"externalBook" if book_address.is_none() => {
                        let found = find_address(tag, relationships).ok_or(SheetFault::Link);
                        book_address = Some(found.map_err(|fault| xml.locate(fault))?);
                    }
                    b"externalBook" => return Err(xml.locate(SheetFault::Link)),
                    b"sheetName" if sheets.len() == SHEETS_MAX => {
                        return Err(xml.locate(SheetFault::Link));
                    }
                    b"sheetName" => sheets.push(LinkedSheet {
                        name: tag
                            .attribute(b"val")
                            .map(|name| name.decode().into_owned())
                            .unwrap_or_default(),
                        cells: Vec::new(),
                        is_unread: true,
                    }),
                    b"sheetData" => current = open_sheet(&mut sheets, tag),
                    b"cell" => {
                        let place = tag.attribute(b"r");
                        let at = place.and_then(|written| parse_cell(written.bytes()));
                        let value_type = ValueType::parse(tag);
                        let read = read_value(xml, value_type, problems)?;

                        let target = at.zip(sheets.get_mut(current));
                        let (at, sheet) = target.ok_or_else(|| xml.locate(SheetFault::Link))?;
                        sheet
                            .cells
                            .extend(read.map(|value| LinkedCell { at, value }));
                    }
                    b"definedName" => {
                        let name = LinkedName::read(tag);
                        names.extend(name.map_err(|fault| xml.locate(fault))?);
                    }
                    b"sheetNames" | b"sheetDataSet" | b"definedNames" => {}
                    // Each cell says its row too.
                    b"row" => tag.leave_out(&[b"r"]),
                    // Further addresses of the same file, for one that has moved. A link to a
                    // running program is reported below as a whole.
                    b"alternateUrls" | b"ddeLink" | b"oleLink" => xml.leave_out()?,
                    _ => xml.skip_unread()?,
                },
                Token::Finish => break,
                Token::End | Token::Text(_) => {}
            }
        }

        if book_address.is_none() {
            problems.report(PROGRAM_LINK, None);
        }

        Ok(book_address.map(|address| Self {
            address,
            sheets,
            names,
        }))
    }
}

impl LinkedName {
    /// `None` for a name that refers to nothing.
    fn read(tag: StartTag<'_>) -> Result<Option<Self>, SheetFault> {
        let name = tag.attribute(b"name").ok_or(SheetFault::Link)?;
        let sheet = match tag.attribute(b"sheetId") {
            Some(written) => Some(parse_index(written.bytes()).ok_or(SheetFault::Link)?),
            None => None,
        };

        let formula = tag.attribute(b"refersTo").map(|written| written.decode());
        Ok(formula.map(|text| Self {
            name: name.decode().into_owned(),
            sheet: sheet.map(usize_from_u32),
            formula: text.strip_prefix('=').unwrap_or(&text).to_owned(),
        }))
    }
}

impl ValueType {
    fn parse(tag: StartTag<'_>) -> Self {
        match tag.attribute(b"t").map(|word| word.bytes()) {
            Some(b"b") => Self::Bool,
            Some(b"e") => Self::Error,
            Some(b"str") => Self::Text,
            Some(_) | None => Self::Number,
        }
    }
}

fn open_sheet(sheets: &mut [LinkedSheet], tag: StartTag<'_>) -> usize {
    let place = tag.attribute(b"sheetId");
    let index = place.and_then(|written| parse_index(written.bytes()));
    let current = index.map_or(usize::MAX, usize_from_u32);

    if let Some(sheet) = sheets.get_mut(current) {
        sheet.is_unread = has_flag(tag, b"refreshError");
    }

    current
}

fn read_value(
    xml: &mut XmlReader<impl Input>,
    value_type: ValueType,
    problems: &mut FileProblems,
) -> Result<Option<LinkedValue>> {
    let mut text = String::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"v" => read_text(xml, &mut text)?,
            Token::Start(_) => xml.skip_unread()?,
            Token::End | Token::Finish => break,
            Token::Text(_) => {}
        }
    }

    if text.is_empty() && value_type != ValueType::Text {
        return Ok(None);
    }

    Ok(Some(match value_type {
        ValueType::Number => {
            let number = parse_number(text.as_bytes());
            LinkedValue::Number(number.ok_or_else(|| xml.locate(SheetFault::Value))?)
        }
        ValueType::Bool => {
            let is_true = parse_bool(text.as_bytes());
            LinkedValue::Bool(is_true.ok_or_else(|| xml.locate(SheetFault::Value))?)
        }
        ValueType::Text => LinkedValue::Text(text),
        ValueType::Error => LinkedValue::Error(parse_error(&text).unwrap_or_else(|| {
            problems.report(UNKNOWN_ERROR, None);
            CellError::Value
        })),
    }))
}

fn find_address(tag: StartTag<'_>, relationships: &[Relationship]) -> Option<String> {
    let id = relationship_id(tag)?;
    let relationship = relationships
        .iter()
        .find(|relationship| relationship.id == id)?;

    match &relationship.target {
        Target::External(address) | Target::Unusable(address) | Target::Part(address) => {
            Some(address.clone())
        }
        Target::Location(_) => None,
    }
}
