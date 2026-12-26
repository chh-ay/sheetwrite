//! A table keeps the names of its columns and what its totals row shows a second time, beside the
//! cells. Excel refuses the whole workbook where the two differ, so both are taken from the cells.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Row};
use sheetwrite_document::{ColumnTotal, TotalsFunction};

use super::{FileTable, ObjectFormula};
use crate::error::{Error, Result, SheetFault};
use crate::escaped_text::CellText;
use crate::file_words::FileWord;
use crate::sheet::{WrittenCell, WrittenFormula, WrittenValue};
use crate::spreadsheet::spreadsheet_part;
use crate::subjects::TABLES;
use crate::xml::writer::Element;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableRow {
    Header,
    Totals,
}

#[derive(Debug)]
pub(crate) struct NewTable {
    table: FileTable,
    /// What each column shows below, or would with a totals row.
    totals: Vec<Option<Total>>,
    written_header_count: usize,
}

#[derive(Debug, Clone)]
enum Total {
    Label(String),
    Function(TotalsFunction),
    /// A formula of the user's own.
    Formula(ObjectFormula),
}

impl NewTable {
    pub(crate) fn new(table: &FileTable) -> Self {
        let columns = table.table.columns.as_slice().iter();
        let totals = columns.zip(&table.formulas).map(|(column, own)| {
            match (&own.total, &column.hidden_total) {
                (Some(formula), _) => Some(Total::Formula(formula.clone())),
                (None, Some(ColumnTotal::Label(label))) => {
                    Some(Total::Label(label.as_str().to_owned()))
                }
                (None, Some(ColumnTotal::Function(function))) => Some(Total::Function(*function)),
                (None, Some(ColumnTotal::Formula(_)) | None) => None,
            }
        });

        Self {
            table: table.clone(),
            totals: totals.collect(),
            written_header_count: 0,
        }
    }

    pub(crate) const fn area(&self) -> Area {
        self.table.area()
    }

    pub(crate) fn special_row(&self, row: Row) -> Option<TableRow> {
        let table = &self.table.table;
        if !table.hides_header && row == table.area.first().row {
            Some(TableRow::Header)
        } else if table.has_totals && row == table.area.last().row {
            Some(TableRow::Totals)
        } else {
            None
        }
    }

    pub(crate) fn notice(
        &mut self,
        row: TableRow,
        cell: &WrittenCell<'_>,
    ) -> Result<(), SheetFault> {
        let table = &self.table.table;
        if !table.area.contains(cell.at) {
            return Ok(());
        }

        let place = usize_from_u32(cell.at.col.index() - table.area.first().col.index());
        let columns = table.columns.as_slice().iter();
        let mut own = columns.zip(&mut self.totals).skip(place);
        let (column, total) = own.next().ok_or(SheetFault::Table)?;
        let name = column.name.as_str();
        match row {
            TableRow::Header => {
                if cell.formula.is_some() || cell.value != WrittenValue::TypedText(name) {
                    return Err(SheetFault::Table);
                }

                self.written_header_count += 1;
            }
            TableRow::Totals => *total = total_of(table.name.as_str(), name, cell)?,
        }

        Ok(())
    }

    pub(crate) fn xml(&self, id: u32) -> Result<String> {
        let table = &self.table.table;
        let columns = table.columns.as_slice();
        if !table.hides_header && self.written_header_count != columns.len() {
            let subject = format!("the header cells of the table {}", table.name.as_str());
            return Err(Error::from(SheetFault::Table).about(subject));
        }

        let mut xml = String::new();
        let mut root = spreadsheet_part(&mut xml, TABLES.word)
            .attribute("id", id)
            .attribute("name", table.name.as_str())
            .attribute("displayName", table.name.as_str())
            .attribute("ref", table.area)
            .optional_attribute("headerRowCount", table.hides_header.then_some(false))
            .optional_attribute("totalsRowCount", table.has_totals.then_some(true))
            .optional_attribute("totalsRowShown", (!table.has_totals).then_some(false))
            .content();
        let mut list = root
            .child("tableColumns")
            .attribute("count", columns.len())
            .content();
        let with_formulas = columns.iter().zip(&self.table.formulas).zip(&self.totals);
        for (index, ((column, formulas), total)) in with_formulas.enumerate() {
            let calculated = formulas.calculated.as_ref();
            write_column(
                &mut list,
                index + 1,
                column.name.as_str(),
                calculated,
                total.as_ref(),
            );
        }

        list.end();
        root.end();
        Ok(xml)
    }
}

fn total_of(
    table_name: &str,
    column_name: &str,
    cell: &WrittenCell<'_>,
) -> Result<Option<Total>, SheetFault> {
    let formula = |text: &str, is_array| {
        Total::Formula(ObjectFormula {
            text: text.to_owned(),
            is_array,
        })
    };

    Ok(Some(match cell.formula {
        Some(WrittenFormula::Normal(text) | WrittenFormula::SharedFirst { text, .. }) => {
            match listed_function(text, table_name, column_name) {
                Some(function) => Total::Function(function),
                None => formula(text, false),
            }
        }
        Some(WrittenFormula::Array { text, .. } | WrittenFormula::Spilling { text, .. }) => {
            formula(text, true)
        }
        // Their text isn't known here.
        Some(WrittenFormula::SharedUse { .. } | WrittenFormula::Xml(_)) => {
            return Err(SheetFault::Table);
        }
        None => match cell.value {
            WrittenValue::Blank => return Ok(None),
            WrittenValue::TypedText(text) => Total::Label(text.to_owned()),
            WrittenValue::SharedText(_) => return Err(SheetFault::Table),
            // Excel keeps any value under a function of its list, and refuses one under none.
            WrittenValue::Number(_)
            | WrittenValue::Bool(_)
            | WrittenValue::Error(_)
            | WrittenValue::ResultText(_) => Total::Function(TotalsFunction::Sum),
        },
    }))
}

/// The function of Excel's list for totals rows that writes this formula.
fn listed_function(formula: &str, table_name: &str, column_name: &str) -> Option<TotalsFunction> {
    let call = formula.strip_prefix("SUBTOTAL(")?.strip_suffix(')')?;
    let (number, reference) = call.split_once(',')?;
    let column = reference.strip_prefix(table_name)?;
    let is_own_column = column == format!("[{}]", column_in_reference(column_name));

    let mut functions = TotalsFunction::ALL.iter().copied();
    functions.find(|function| is_own_column && subtotal_number(*function) == number)
}

/// How `SUBTOTAL` knows a function of a totals row.
const fn subtotal_number(function: TotalsFunction) -> &'static str {
    match function {
        TotalsFunction::Average => "101",
        TotalsFunction::CountNumbers => "102",
        TotalsFunction::Count => "103",
        TotalsFunction::Greatest => "104",
        TotalsFunction::Least => "105",
        TotalsFunction::Deviation => "107",
        TotalsFunction::Sum => "109",
        TotalsFunction::Variance => "110",
    }
}

/// A file puts `'` before these characters of a column name in a reference, and brackets of its
/// own around a name with a space at either end.
fn column_in_reference(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if matches!(character, '[' | ']' | '#' | '\'') {
            escaped.push('\'');
        }
        escaped.push(character);
    }

    if name.starts_with(' ') || name.ends_with(' ') {
        format!("[{escaped}]")
    } else {
        escaped
    }
}

fn write_column(
    columns: &mut Element<'_>,
    id: usize,
    name: &str,
    calculated: Option<&ObjectFormula>,
    total: Option<&Total>,
) {
    let (label, function, own_total) = match total {
        Some(Total::Label(label)) => (Some(CellText(label)), None, None),
        Some(Total::Function(function)) => (None, Some(FileWord::word(*function)), None),
        Some(Total::Formula(formula)) => (None, Some("custom"), Some(formula)),
        None => (None, None, None),
    };
    let mut element = columns
        .child("tableColumn")
        .attribute("id", id)
        .attribute("name", CellText(name))
        .optional_attribute("totalsRowLabel", label)
        .optional_attribute("totalsRowFunction", function)
        .content();

    for (word, formula) in [
        ("calculatedColumnFormula", calculated),
        ("totalsRowFormula", own_total),
    ] {
        if let Some(ObjectFormula { text, is_array }) = formula {
            let array = is_array.then_some(true);
            let formula_tag = element.child(word).optional_attribute("array", array);
            formula_tag.text(text.as_str());
        }
    }
}
