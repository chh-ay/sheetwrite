//! Excel's newer errors, `#SPILL!` and `#CALC!`. For older programs the cell itself says `#VALUE!`.
//! Its `vm` leads to an entry of the metadata, that to a rich value, and the value's structure says
//! which of its numbers is the type of the error.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::CellError;

use crate::error::Result;
use crate::input::Input;
use crate::number::parse_index;
use crate::spreadsheet::{check_root, read_text};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const RICH_VALUE: &[u8] = b"XLRICHVALUE";

/// For each kind of rich value, which of its numbers is the type of its error.
#[derive(Debug, Default)]
pub(crate) struct RichValueKinds(Vec<Option<usize>>);

#[derive(Debug, Default)]
pub(crate) struct RichValues(Vec<Option<CellError>>);

/// The error that each `vm` of a cell stands for.
#[derive(Debug, Default)]
pub(crate) struct RichErrors(Vec<Option<CellError>>);

impl RichValueKinds {
    pub(crate) fn read(mut xml: XmlReader<impl Input>) -> Result<Self> {
        let mut kinds = Self::default();
        let mut is_error = false;
        let mut key_count = 0;

        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"s" => {
                    is_error = is_named(tag, b"t", b"_error");
                    key_count = 0;
                    kinds.0.push(None);
                }
                Token::Start(tag) if tag.local_name() == b"k" => {
                    let is_type = is_error && is_named(tag, b"n", b"errorType");
                    fill_last(&mut kinds.0, is_type.then_some(key_count));
                    key_count += 1;
                }
                Token::Finish => return Ok(kinds),
                Token::Start(_) | Token::End | Token::Text(_) => {}
            }
        }
    }
}

impl RichValues {
    pub(crate) fn read(mut xml: XmlReader<impl Input>, kinds: &RichValueKinds) -> Result<Self> {
        let mut values = Self::default();
        let mut type_place = None;
        let mut place = 0;
        let mut text = String::new();

        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"rv" => {
                    let kind = number(tag, b"s").and_then(|index| kinds.0.get(index));
                    type_place = kind.copied().flatten();
                    place = 0;
                    values.0.push(None);
                }
                Token::Start(tag) if tag.local_name() == b"v" => {
                    text.clear();
                    read_text(&mut xml, &mut text)?;
                    let error_type =
                        parse_index(text.as_bytes()).filter(|_| type_place == Some(place));
                    fill_last(&mut values.0, error_type.and_then(error_of_type));
                    place += 1;
                }
                Token::Finish => return Ok(values),
                Token::Start(_) | Token::End | Token::Text(_) => {}
            }
        }
    }
}

impl RichErrors {
    pub(crate) fn read(mut xml: XmlReader<impl Input>, values: &RichValues) -> Result<Self> {
        check_root(&mut xml, b"metadata")?;

        let mut errors = Self::default();
        let mut type_count = 0;
        let mut rich_type = None;
        let mut entries = Vec::new();
        let mut is_in_values = false;

        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"metadataType" => {
                        type_count += 1;
                        let is_rich = is_named(tag, b"name", RICH_VALUE);
                        rich_type = rich_type.or_else(|| is_rich.then_some(type_count));
                    }
                    // Only the errors are looked for here. Cells report other rich values.
                    b"futureMetadata" if !is_named(tag, b"name", RICH_VALUE) => {
                        xml.leave_out()?;
                    }
                    b"valueMetadata" => is_in_values = true,
                    b"bk" if is_in_values => errors.0.push(None),
                    b"bk" => entries.push(None),
                    b"rvb" => {
                        let value = number(tag, b"i").and_then(|index| values.0.get(index));
                        fill_last(&mut entries, value.copied().flatten());
                    }
                    b"rc" if rich_type.is_some() && number(tag, b"t") == rich_type => {
                        let entry = number(tag, b"v").and_then(|index| entries.get(index));
                        fill_last(&mut errors.0, entry.copied().flatten());
                    }
                    b"metadataTypes" | b"futureMetadata" | b"extLst" | b"ext" | b"rc" => {}
                    _ => xml.leave_out()?,
                },
                Token::Finish => return Ok(errors),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    /// `value_metadata` is a cell's `vm`, which counts from 1.
    pub(crate) fn get(&self, value_metadata: u32) -> Option<CellError> {
        let index = usize_from_u32(value_metadata).checked_sub(1)?;
        self.0.get(index).copied().flatten()
    }
}

fn fill_last<T>(entries: &mut [Option<T>], found: Option<T>) {
    if let Some(last) = entries.last_mut().filter(|_| found.is_some()) {
        *last = found;
    }
}

/// The errors that Excel writes as rich values, with its numbers for them.
const ERROR_TYPES: [(CellError, u32); 2] = [(CellError::Spill, 8), (CellError::Calc, 13)];

fn error_of_type(error_type: u32) -> Option<CellError> {
    let mut types = ERROR_TYPES.iter();
    let found = types.find(|(_, number)| *number == error_type);
    found.map(|(error, _)| *error)
}

/// `None` for an error that a file writes in the cell itself.
pub(crate) fn type_of_error(error: CellError) -> Option<u32> {
    let mut types = ERROR_TYPES.iter();
    let found = types.find(|(known, _)| *known == error);
    found.map(|(_, number)| *number)
}

fn is_named(tag: StartTag<'_>, attribute: &[u8], name: &[u8]) -> bool {
    tag.attribute(attribute)
        .is_some_and(|written| written.bytes() == name)
}

fn number(tag: StartTag<'_>, attribute: &[u8]) -> Option<usize> {
    let written = tag.attribute(attribute)?;
    parse_index(written.bytes()).map(usize_from_u32)
}
