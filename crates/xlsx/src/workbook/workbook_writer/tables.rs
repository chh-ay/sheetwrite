//! A table keeps the names of its columns and what its totals row shows a second time, beside the
//! cells. Excel refuses the whole workbook where the two differ, so both are taken from the cells.

use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Row;

use crate::error::{Error, Result, SheetFault};
use crate::problem::subjects::TABLES;
use crate::sheet::{WrittenCell, WrittenFormula, WrittenValue};
use crate::tables::{ColumnFormula, ColumnTotal, Table, TableColumn, TotalFunction};
use crate::xml::escaped_text::CellText;
use crate::xml::spreadsheet::spreadsheet_part;
use crate::xml::writer::Element;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TableRow {
    Header,
    Totals,
}

#[derive(Debug)]
pub(super) struct NewTable {
    table: Table,
    written_header_count: usize,
}

impl NewTable {
    pub(super) fn new(table: &Table) -> Self {
        let mut own = table.clone();
        if own.has_totals_row {
            for column in &mut own.columns {
                column.total = None;
            }
        }

        Self {
            table: own,
            written_header_count: 0,
        }
    }

    pub(super) const fn area(&self) -> Area {
        self.table.area
    }

    pub(super) fn special_row(&self, row: Row) -> Option<TableRow> {
        let area = self.table.area;
        if self.table.has_header_row && row == area.first().row {
            Some(TableRow::Header)
        } else if self.table.has_totals_row && row == area.last().row {
            Some(TableRow::Totals)
        } else {
            None
        }
    }

    pub(super) fn notice(
        &mut self,
        row: TableRow,
        cell: &WrittenCell<'_>,
    ) -> Result<(), SheetFault> {
        if !self.table.area.contains(cell.at) {
            return Ok(());
        }

        let place = cell.at.col.index() - self.table.area.first().col.index();
        let name = &self.table.name;
        let column = self.table.columns.get_mut(usize_from_u32(place));
        let own_column = column.ok_or(SheetFault::Table)?;
        match row {
            TableRow::Header => {
                if cell.formula.is_some() || cell.value != WrittenValue::TypedText(&own_column.name)
                {
                    return Err(SheetFault::Table);
                }

                self.written_header_count += 1;
            }
            TableRow::Totals => own_column.total = total_of(name, &own_column.name, cell)?,
        }

        Ok(())
    }

    pub(super) fn xml(&self, id: u32) -> Result<String> {
        let table = &self.table;
        if table.has_header_row && self.written_header_count != table.columns.len() {
            let subject = format!("the header cells of the table {}", table.name);
            return Err(Error::from(SheetFault::Table).about(subject));
        }

        let mut xml = String::new();
        let mut root = spreadsheet_part(&mut xml, TABLES.word)
            .attribute("id", id)
            .attribute("name", table.name.as_str())
            .attribute("displayName", table.name.as_str())
            .attribute("ref", table.area)
            .optional_attribute("headerRowCount", (!table.has_header_row).then_some(false))
            .optional_attribute("totalsRowCount", table.has_totals_row.then_some(true))
            .optional_attribute("totalsRowShown", (!table.has_totals_row).then_some(false))
            .content();
        let list = root.child("tableColumns");
        let mut columns = list.attribute("count", table.columns.len()).content();
        for (index, column) in table.columns.iter().enumerate() {
            write_column(&mut columns, index + 1, column);
        }

        columns.end();
        root.end();
        Ok(xml)
    }
}

fn total_of(
    table_name: &str,
    column_name: &str,
    cell: &WrittenCell<'_>,
) -> Result<Option<ColumnTotal>, SheetFault> {
    let formula = |text: &str, is_array| {
        ColumnTotal::Formula(ColumnFormula {
            text: text.to_owned(),
            is_array,
        })
    };

    Ok(Some(match cell.formula {
        Some(WrittenFormula::Normal(text) | WrittenFormula::SharedFirst { text, .. }) => {
            match listed_function(text, table_name, column_name) {
                Some(function) => ColumnTotal::Function(function),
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
            WrittenValue::TypedText(text) => ColumnTotal::Label(text.to_owned()),
            WrittenValue::SharedText(_) => return Err(SheetFault::Table),
            // Excel keeps any value under a function of its list, and refuses one under none.
            WrittenValue::Number(_)
            | WrittenValue::Bool(_)
            | WrittenValue::Error(_)
            | WrittenValue::ResultText(_) => ColumnTotal::Function(TotalFunction::Sum),
        },
    }))
}

/// The function of Excel's list for totals rows that writes this formula.
fn listed_function(formula: &str, table_name: &str, column_name: &str) -> Option<TotalFunction> {
    let call = formula.strip_prefix("SUBTOTAL(")?.strip_suffix(')')?;
    let (number, reference) = call.split_once(',')?;
    let column = reference.strip_prefix(table_name)?;
    let is_own_column = column == format!("[{}]", column_in_reference(column_name));

    function_with_subtotal(number).filter(|_| is_own_column)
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

fn write_column(columns: &mut Element<'_>, id: usize, column: &TableColumn) {
    let (label, function, total) = match &column.total {
        Some(ColumnTotal::Label(label)) => (Some(CellText(label)), None, None),
        Some(ColumnTotal::Function(function)) => (None, Some(function_word(*function)), None),
        Some(ColumnTotal::Formula(formula)) => (None, Some("custom"), Some(formula)),
        None => (None, None, None),
    };
    let mut element = columns
        .child("tableColumn")
        .attribute("id", id)
        .attribute("name", CellText(&column.name))
        .optional_attribute("totalsRowLabel", label)
        .optional_attribute("totalsRowFunction", function)
        .content();

    for (name, formula) in [
        ("calculatedColumnFormula", column.calculated.as_ref()),
        ("totalsRowFormula", total),
    ] {
        if let Some(ColumnFormula { text, is_array }) = formula {
            let array = is_array.then_some(true);
            let formula_tag = element.child(name).optional_attribute("array", array);
            formula_tag.text(text.as_str());
        }
    }
}

/// A function of a totals row, its word in a file and the number by which `SUBTOTAL` knows it.
type FunctionNames = (TotalFunction, &'static str, &'static str);

const FUNCTIONS: [FunctionNames; 8] = [
    (TotalFunction::Average, "average", "101"),
    (TotalFunction::CountNumbers, "countNums", "102"),
    (TotalFunction::Count, "count", "103"),
    (TotalFunction::Max, "max", "104"),
    (TotalFunction::Min, "min", "105"),
    (TotalFunction::StandardDeviation, "stdDev", "107"),
    (TotalFunction::Sum, "sum", "109"),
    (TotalFunction::Variance, "var", "110"),
];

fn function_word(function: TotalFunction) -> &'static str {
    let mut functions = FUNCTIONS.iter();
    let found = functions.find(|(known, _, _)| *known == function);
    found.map_or("none", |(_, word, _)| word)
}

fn function_with_subtotal(number: &str) -> Option<TotalFunction> {
    let mut functions = FUNCTIONS.iter();
    let found = functions.find(|(_, _, subtotal)| *subtotal == number);
    found.map(|(function, _, _)| *function)
}
