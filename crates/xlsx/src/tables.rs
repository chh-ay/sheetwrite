pub(crate) mod active_filter;
#[cfg(test)]
mod names_and_tables_tests;

use rustc_hash::FxHashSet;
use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;

use crate::error::input::Input;
use crate::error::{PackageFault, Result, SheetFault, XmlFault};
use crate::names::DefinedName;
use crate::problem::subjects::TABLES;
use crate::problem::UNKNOWN_TOTAL;
use crate::sheet::address::parse_area;
use crate::tables::active_filter::has_condition;
use crate::xml::escaped_text::decode_escapes;
use crate::xml::number::parse_flag;
use crate::xml::number::parse_index;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::spreadsheet::is_root;
use crate::xml::spreadsheet::read_text;
use crate::xml::tag::StartTag;
use sheetwrite_document::problem::FileProblems;

/// A table as the file has it. Its cells, also those of the header and the totals row, are in the
/// sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The place of its sheet in the workbook's list.
    pub sheet: usize,
    pub name: String,
    pub area: Area,
    pub has_header_row: bool,
    pub has_totals_row: bool,
    pub is_filtered: bool,
    pub columns: Vec<TableColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    /// The formula that new rows get.
    pub calculated: Option<ColumnFormula>,
    pub total: Option<ColumnTotal>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnFormula {
    /// As the file spells it, without `=`.
    pub text: String,
    pub is_array: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnTotal {
    Label(String),
    Function(TotalFunction),
    /// A formula of the user's own.
    Formula(ColumnFormula),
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
    pub(crate) fn read(
        mut xml: XmlReader<impl Input>,
        sheet: usize,
        problems: &mut FileProblems,
    ) -> Result<Self> {
        let Token::Start(root) = xml.next_token()? else {
            return Err(xml.locate(XmlFault::Syntax));
        };

        if !is_root(root, TABLES.word.as_bytes()) {
            return Err(xml.locate(PackageFault::Root));
        }

        let parsed = Self::parse(root, sheet).ok_or(SheetFault::Table);
        let mut table = parsed.map_err(|fault| xml.locate(fault))?;

        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"tableColumn" => {
                    let parsed = TableColumn::parse(tag, problems).ok_or(SheetFault::Table);
                    let mut column = parsed.map_err(|fault| xml.locate(fault))?;
                    column.read_formulas(&mut xml)?;
                    table.columns.push(column);
                }
                Token::Start(tag) if tag.local_name() == b"tableColumns" => {}
                Token::Start(tag) if tag.local_name() == b"autoFilter" => {
                    table.is_filtered = has_condition(&mut xml)?;
                }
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
            is_filtered: false,
            columns: Vec::new(),
        })
    }

    /// Excel doesn't open a workbook where they don't fit.
    pub(crate) fn has_fitting_columns(&self) -> bool {
        let mut names = FxHashSet::default();
        let are_unique = self
            .columns
            .iter()
            .all(|column| names.insert(column.name.to_lowercase()));

        are_unique && u32_from_usize(self.columns.len()) == self.area.lines(Axis::Column).count()
    }
}

/// The names that no further table can have, in lower case: those of the whole workbook and of the
/// tables so far.
pub(crate) struct TakenNames(FxHashSet<String>);

impl TakenNames {
    pub(crate) fn of(names: &[DefinedName]) -> Self {
        let of_workbook = names.iter().filter(|defined| defined.sheet.is_none());
        Self(
            of_workbook
                .map(|defined| defined.name.to_lowercase())
                .collect(),
        )
    }

    /// Gives `false` for a table without a name of its own, with which Excel opens no workbook.
    pub(crate) fn take(&mut self, table: &Table) -> bool {
        !table.name.is_empty() && self.0.insert(table.name.to_lowercase())
    }
}

impl ColumnFormula {
    /// Reads the element whose start tag was given last, and which says `is_array`.
    fn read(is_array: bool, xml: &mut XmlReader<impl Input>) -> Result<Self> {
        let mut text = String::new();
        read_text(xml, &mut text)?;
        Ok(Self { text, is_array })
    }
}

impl TableColumn {
    fn parse(tag: StartTag<'_>, problems: &mut FileProblems) -> Option<Self> {
        let text = |name: &[u8]| {
            let mut decoded = tag.attribute(name)?.decode().into_owned();
            decode_escapes(&mut decoded, 0);
            Some(decoded)
        };

        let function = match tag.attribute(b"totalsRowFunction").map(|word| word.bytes()) {
            // The formula of `custom` follows in an element of its own.
            None | Some(b"none" | b"custom") => None,
            Some(word) => {
                let known = TotalFunction::parse(word);
                if known.is_none() {
                    problems.report(UNKNOWN_TOTAL, None);
                }

                known
            }
        };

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
                    self.calculated = Some(ColumnFormula::read(is_array(tag), xml)?);
                }
                Token::Start(tag) if tag.local_name() == b"totalsRowFormula" => {
                    let formula = ColumnFormula::read(is_array(tag), xml)?;
                    self.total = Some(ColumnTotal::Formula(formula));
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

fn is_array(tag: StartTag<'_>) -> bool {
    let flag = tag.attribute(b"array");
    flag.is_some_and(|written| parse_flag(written.bytes()))
}

impl TotalFunction {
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
