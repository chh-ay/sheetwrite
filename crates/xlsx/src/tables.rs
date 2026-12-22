use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::{Area, Axis};

use crate::address::parse_area;
use crate::error::{PackageFault, Result, SheetFault, XmlFault};
use crate::escaped_text::decode_escapes;
use crate::input::Input;
use crate::number::parse_index;
use crate::spreadsheet::{is_root, read_text};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// A table as the file has it. Its cells, also those of the header and the totals row, are in the
/// sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The place of its sheet in the workbook's list.
    pub sheet: usize,
    /// The name that formulas use.
    pub name: String,
    pub area: Area,
    pub has_header_row: bool,
    pub has_totals_row: bool,
    /// One for each column of `area`, in that order.
    pub columns: Vec<TableColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    /// The formula that new rows get, as the file spells it.
    pub calculated: Option<String>,
    pub total: Option<ColumnTotal>,
}

/// What the totals row shows below a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnTotal {
    Label(String),
    Function(TotalFunction),
    /// A formula of the user's own, as the file spells it.
    Formula(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotalFunction {
    Sum,
    Min,
    Max,
    Average,
    Count,
    CountNumbers,
    StandardDeviation,
    Variance,
}

impl Table {
    pub(crate) fn read(mut xml: XmlReader<impl Input>, sheet: usize) -> Result<Self> {
        let Token::Start(root) = xml.next_token()? else {
            return Err(xml.locate(XmlFault::Syntax));
        };

        if !is_root(root, b"table") {
            return Err(xml.locate(PackageFault::Root));
        }

        let parsed = Self::parse(root, sheet).ok_or(SheetFault::Table);
        let mut table = parsed.map_err(|fault| xml.locate(fault))?;

        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"tableColumn" => {
                    let parsed = TableColumn::parse(tag).ok_or(SheetFault::Table);
                    let mut column = parsed.map_err(|fault| xml.locate(fault))?;
                    column.read_formulas(&mut xml)?;
                    table.columns.push(column);
                }
                Token::Start(tag) if tag.local_name() == b"tableColumns" => {}
                Token::Start(_) => xml.skip_element()?,
                Token::Finish if table.has_fitting_columns() => return Ok(table),
                Token::Finish => return Err(xml.locate(SheetFault::Table)),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn parse(tag: StartTag<'_>, sheet: usize) -> Option<Self> {
        let has_row = |name: &[u8], default: bool| match tag.attribute(name) {
            Some(count) => match parse_index(count.bytes())? {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            None => Some(default),
        };

        Some(Self {
            sheet,
            name: tag.attribute(b"displayName")?.decode().into_owned(),
            area: parse_area(tag.attribute(b"ref")?.bytes())?,
            has_header_row: has_row(b"headerRowCount", true)?,
            has_totals_row: has_row(b"totalsRowCount", false)?,
            columns: Vec::new(),
        })
    }

    /// Excel doesn't open a workbook where they don't fit.
    fn has_fitting_columns(&self) -> bool {
        let mut names = FxHashSet::default();
        let are_unique = self
            .columns
            .iter()
            .all(|column| names.insert(column.name.to_lowercase()));

        are_unique && u32_from_usize(self.columns.len()) == self.area.lines(Axis::Column).count()
    }
}

impl TableColumn {
    fn parse(tag: StartTag<'_>) -> Option<Self> {
        let text = |name: &[u8]| {
            let mut decoded = tag.attribute(name)?.decode().into_owned();
            decode_escapes(&mut decoded, 0);
            Some(decoded)
        };

        let function = tag
            .attribute(b"totalsRowFunction")
            .and_then(|word| TotalFunction::parse(word.bytes()));

        Some(Self {
            name: text(b"name")?,
            calculated: None,
            total: function
                .map(ColumnTotal::Function)
                .or_else(|| text(b"totalsRowLabel").map(ColumnTotal::Label)),
        })
    }

    fn read_formulas(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"calculatedColumnFormula" => {
                    let mut formula = String::new();
                    read_text(xml, &mut formula)?;
                    self.calculated = Some(formula);
                }
                Token::Start(tag) if tag.local_name() == b"totalsRowFormula" => {
                    let mut formula = String::new();
                    read_text(xml, &mut formula)?;
                    self.total = Some(ColumnTotal::Formula(formula));
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl TotalFunction {
    /// `None` too for `custom`, whose formula follows in an element of its own.
    const fn parse(word: &[u8]) -> Option<Self> {
        Some(match word {
            b"sum" => Self::Sum,
            b"min" => Self::Min,
            b"max" => Self::Max,
            b"average" => Self::Average,
            b"count" => Self::Count,
            b"countNums" => Self::CountNumbers,
            b"stdDev" => Self::StandardDeviation,
            b"var" => Self::Variance,
            _ => return None,
        })
    }
}
