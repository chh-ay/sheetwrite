use sheetwrite_base::{Axis, Lines};

use crate::error::{Result, SheetFault};
use crate::input::Input;
use crate::number::{parse_index, parse_number};
use crate::spreadsheet::has_flag;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Every column could have settings of its own.
const RUNS_MAX: usize = 16_384;
const OUTLINE_LEVEL_MAX: u32 = 7;

/// What a sheet says about columns side by side. Columns that it doesn't name are as the sheet's
/// default has them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSettings {
    pub columns: Lines,
    pub width: Option<ColumnWidth>,
    /// The cell format of its blank cells.
    pub style: u32,
    pub is_hidden: bool,
    /// How many outline groups the columns are in, up to 7.
    pub outline_level: u32,
    /// Whether the outline group beside the column is closed.
    pub is_collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnWidth {
    /// In digits of the workbook's default font, with Excel's padding, exactly as the file has it.
    pub digits: f64,
    /// Whether a person or a program set it.
    pub is_custom: bool,
    /// Whether Excel fitted it to the cells.
    pub is_fitted: bool,
}

/// Adds the runs of the open `<cols>`, up to its end tag. A sheet can have several `<cols>`, and
/// where two runs overlap, the later one counts.
pub(crate) fn read_columns(
    xml: &mut XmlReader<impl Input>,
    cell_format_count: u32,
    runs: &mut Vec<ColumnSettings>,
) -> Result<()> {
    loop {
        match xml.next_token()? {
            Token::Start(_) if runs.len() == RUNS_MAX => {
                return Err(xml.locate(SheetFault::Column));
            }
            Token::Start(tag) if tag.local_name() == b"col" => {
                let run = ColumnSettings::parse(tag, cell_format_count);
                runs.push(run.map_err(|fault| xml.locate(fault))?);
                xml.skip_element()?;
            }
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

impl ColumnSettings {
    fn parse(tag: StartTag<'_>, cell_format_count: u32) -> Result<Self, SheetFault> {
        let column = |name| number(tag, name)?.checked_sub(1);
        let columns = column(b"min")
            .zip(column(b"max"))
            .and_then(|(first, last)| Lines::between(Axis::Column, first, last));
        let is_known = |style: &u32| *style < cell_format_count;
        let is_allowed = |level: &u32| *level <= OUTLINE_LEVEL_MAX;

        Ok(Self {
            columns: columns.ok_or(SheetFault::Column)?,
            width: ColumnWidth::parse(tag)?,
            style: number(tag, b"style")
                .filter(is_known)
                .ok_or(SheetFault::Style)?,
            is_hidden: has_flag(tag, b"hidden"),
            outline_level: number(tag, b"outlineLevel")
                .filter(is_allowed)
                .ok_or(SheetFault::Column)?,
            is_collapsed: has_flag(tag, b"collapsed"),
        })
    }
}

/// 0 without the attribute, `None` for one that is no number.
fn number(tag: StartTag<'_>, name: &[u8]) -> Option<u32> {
    match tag.attribute(name) {
        Some(written) => parse_index(written.bytes()),
        None => Some(0),
    }
}

impl ColumnWidth {
    fn parse(tag: StartTag<'_>) -> Result<Option<Self>, SheetFault> {
        let Some(written) = tag.attribute(b"width") else {
            return Ok(None);
        };

        let digits = parse_number(written.bytes()).filter(|digits| *digits >= 0.0);
        Ok(Some(Self {
            digits: digits.ok_or(SheetFault::Column)?,
            is_custom: has_flag(tag, b"customWidth"),
            is_fitted: has_flag(tag, b"bestFit"),
        }))
    }
}
