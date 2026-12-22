use std::fmt;

use sheetwrite_base::a1_notation::{
    sheet_name_needs_quotes, write_area, write_sheet_name, AreaEnd,
};
use sheetwrite_base::Area;

/// The longest formula Excel takes, which bounds the number of areas too.
const TEXT_UNITS_MAX: usize = 8_192;

/// Characters that Excel allows in no sheet name.
const REFUSED_IN_SHEET_NAMES: [char; 7] = [':', '\\', '/', '?', '*', '[', ']'];

/// Cells as people and formulas write them: `Data!B2:C5`, `'My sheet'!A:A`,
/// `Data!1:3` or `A1:B2,D4`. The sheet is still a name here; the workbook says
/// which sheet has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct A1Reference {
    sheet_name: Option<Box<str>>,
    /// In the order they were written; they may overlap.
    areas: Vec<Area>,
}

impl A1Reference {
    #[must_use]
    pub fn new(sheet_name: Option<&str>, area: Area) -> Self {
        Self {
            sheet_name: sheet_name.map(Box::from),
            areas: vec![area],
        }
    }

    /// Reads capital and small letters, `$` signs, corners in any order and
    /// spaces around each area.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong, and how to write it instead.
    pub fn read(text: &str) -> Result<Self, AddressError> {
        if text.trim().is_empty() {
            return Err(AddressError::Empty);
        }
        if text.encode_utf16().count() > TEXT_UNITS_MAX {
            return Err(AddressError::TooLong);
        }

        let mut sheet_name: Option<Box<str>> = None;
        let mut areas = Vec::new();
        let mut rest = Some(text);

        while let Some(unread) = rest {
            let (own_sheet, after_sheet) = read_sheet_name(unread.trim_start())?;
            let (area, after_area) = match after_sheet.split_once(',') {
                Some((area, after)) => (area, Some(after)),
                None => (after_sheet, None),
            };

            if let Some(name) = own_sheet {
                let is_other = !areas.is_empty()
                    && sheet_name.as_deref().map(str::to_lowercase) != Some(name.to_lowercase());
                if is_other {
                    return Err(AddressError::SeveralSheets);
                }

                sheet_name.get_or_insert(name);
            }

            areas.push(read_area(area.trim())?);
            rest = after_area;
        }

        Ok(Self { sheet_name, areas })
    }

    /// `None` for cells of whatever sheet the reader means.
    #[must_use]
    pub fn sheet_name(&self) -> Option<&str> {
        self.sheet_name.as_deref()
    }

    /// At least one.
    #[must_use]
    pub fn areas(&self) -> &[Area] {
        &self.areas
    }
}

/// Writes the short form that Excel uses, with quotes only where a formula
/// needs them.
impl fmt::Display for A1Reference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = String::new();

        if let Some(name) = self.sheet_name() {
            write_sheet_name(name, sheet_name_needs_quotes(name), &mut text);
            text.push('!');
        }

        for (position, area) in self.areas.iter().enumerate() {
            if position > 0 {
                text.push(',');
            }
            write_area(*area, &mut text);
        }

        formatter.write_str(&text)
    }
}

/// The sheet name that `text` starts with, if any, and what follows its `!`.
fn read_sheet_name(text: &str) -> Result<(Option<Box<str>>, &str), AddressError> {
    let (name, after) = if let Some(quoted) = text.strip_prefix('\'') {
        read_quoted(quoted)?
    } else {
        let end = text.find(['!', ',']).unwrap_or(text.len());
        let (name, after) = text.split_at(end);
        let Some(cells) = after.strip_prefix('!') else {
            return Ok((None, text));
        };

        (name.to_owned(), cells)
    };

    if name.is_empty() || name.contains(REFUSED_IN_SHEET_NAMES) {
        return Err(AddressError::SheetName(name));
    }

    let is_quoted = text.starts_with('\'');
    let is_plain = |character: char| character.is_alphanumeric() || matches!(character, '_' | '.');
    if !is_quoted && !name.chars().all(is_plain) {
        return Err(AddressError::UnquotedSheetName(name));
    }

    Ok((Some(name.into_boxed_str()), after))
}

/// The name up to its closing `'`, where `''` stands for one `'`, and what
/// follows the `!` after it.
fn read_quoted(text: &str) -> Result<(String, &str), AddressError> {
    let mut name = String::new();
    let mut rest = text;

    loop {
        let (part, after) = rest.split_once('\'').ok_or(AddressError::OpenQuote)?;
        name.push_str(part);

        if let Some(cells) = after.strip_prefix('!') {
            return Ok((name, cells));
        }

        rest = after.strip_prefix('\'').ok_or(AddressError::OpenQuote)?;
        name.push('\'');
    }
}

fn read_area(text: &str) -> Result<Area, AddressError> {
    let Some((start, end)) = text.split_once(':') else {
        return match read_end(text)? {
            cell @ AreaEnd::Cell { .. } => cell.area_to(cell),
            AreaEnd::Column { .. } | AreaEnd::Row { .. } => None,
        }
        .ok_or_else(|| AddressError::LoneLine(text.to_owned()));
    };

    read_end(start.trim())?
        .area_to(read_end(end.trim())?)
        .ok_or_else(|| AddressError::MixedEnds(text.to_owned()))
}

fn read_end(text: &str) -> Result<AreaEnd, AddressError> {
    AreaEnd::read(text).ok_or_else(|| {
        let after_letters = text
            .trim_start_matches('$')
            .trim_start_matches(|character: char| character.is_ascii_alphabetic())
            .trim_start_matches('$');
        let has_address_shape =
            !after_letters.is_empty() && after_letters.bytes().all(|byte| byte.is_ascii_digit());

        if has_address_shape {
            AddressError::OutsideSheet(text.to_owned())
        } else {
            AddressError::NoCells(text.to_owned())
        }
    })
}

/// Why a text is no address. Each holds the part that is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    TooLong,
    /// A sheet name that starts with `'` doesn't end with `'!`.
    OpenQuote,
    /// Empty, or with a character that no sheet name has.
    SheetName(String),
    UnquotedSheetName(String),
    SeveralSheets,
    OutsideSheet(String),
    /// A column or a row without its `:`, such as `B`.
    LoneLine(String),
    /// Two ends of different kinds, such as `A:1`.
    MixedEnds(String),
    NoCells(String),
}

impl AddressError {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Empty => "addressEmpty",
            Self::TooLong => "addressTooLong",
            Self::OpenQuote => "sheetNameOpenQuote",
            Self::SheetName(_) => "sheetNameInvalid",
            Self::UnquotedSheetName(_) => "sheetNameNeedsQuotes",
            Self::SeveralSheets => "addressSeveralSheets",
            Self::OutsideSheet(_) => "addressOutsideSheet",
            Self::LoneLine(_) => "addressIncomplete",
            Self::MixedEnds(_) => "addressMixed",
            Self::NoCells(_) => "addressInvalid",
        }
    }

    /// What to write instead.
    #[must_use]
    pub fn hint(&self) -> String {
        match self {
            Self::Empty | Self::NoCells(_) => {
                "Write the cells as in a formula, such as Data!B2, Data!B2:C5, Data!A:A or Data!1:3."
                    .to_owned()
            }
            Self::TooLong => "Name fewer areas at once.".to_owned(),
            Self::OpenQuote => {
                "Write the sheet name as 'My sheet'!A1, and each ' inside it twice.".to_owned()
            }
            Self::SheetName(_) => "Use the name on the sheet's tab.".to_owned(),
            Self::UnquotedSheetName(name) => {
                let mut quoted = String::new();
                write_sheet_name(name, true, &mut quoted);
                format!("Write {quoted}! before the cells.")
            }
            Self::SeveralSheets => "Use one address for each sheet.".to_owned(),
            Self::OutsideSheet(_) => {
                "Rows go from 1 to 1048576, and columns from A to XFD.".to_owned()
            }
            Self::LoneLine(line) => format!("Write {line}:{line} for all of it."),
            Self::MixedEnds(_) => {
                "Join two cells, two columns or two rows, such as A1:B2, A:B or 1:2.".to_owned()
            }
        }
    }
}

/// Says what is wrong; [`AddressError::hint`] says what to do.
impl fmt::Display for AddressError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("The address is empty."),
            Self::TooLong => write!(
                formatter,
                "The address is longer than {TEXT_UNITS_MAX} characters."
            ),
            Self::OpenQuote => formatter.write_str("The quoted sheet name doesn't end with '!."),
            Self::SheetName(name) if name.is_empty() => {
                formatter.write_str("There is no sheet name before the !.")
            }
            Self::SheetName(name) => write!(formatter, "No sheet can be called {name}."),
            Self::UnquotedSheetName(name) => {
                write!(formatter, "The sheet name {name} needs quotes.")
            }
            Self::SeveralSheets => formatter.write_str("The address names more than one sheet."),
            Self::OutsideSheet(cell) => write!(formatter, "{cell} is outside the sheet."),
            Self::LoneLine(line) => write!(formatter, "{line} is a whole column or row."),
            Self::MixedEnds(area) => write!(formatter, "{area} joins two different things."),
            Self::NoCells(text) => write!(formatter, "\"{text}\" is no cell, column or row."),
        }
    }
}

impl std::error::Error for AddressError {}

#[cfg(test)]
mod tests;
