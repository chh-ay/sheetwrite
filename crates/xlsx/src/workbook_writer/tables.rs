//! A table keeps the names of its columns and what its totals row shows a second time, beside the
//! cells. Excel refuses the whole workbook where the two differ, so both are taken from the cells.

use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Row};

use super::root;
use crate::error::{Error, Result, SheetFault};
use crate::escaped_text::push_attribute_text;
use crate::sheet::{WrittenCell, WrittenFormula, WrittenValue};
use crate::tables::{ColumnFormula, ColumnTotal, Table, TableColumn, TotalFunction};
use crate::xml::text::push_escaped;

/// The row of a table that a cell lies in, if the table has to know of it.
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

    /// Takes note of a cell in the header or the totals row of the table, or beside it.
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

    /// `id` is another one for each table of the workbook.
    pub(super) fn xml(&self, id: u32) -> Result<String> {
        let table = &self.table;
        if table.has_header_row && self.written_header_count != table.columns.len() {
            let subject = format!("the header cells of the table {}", table.name);
            return Err(Error::from(SheetFault::Table).about(subject));
        }

        let mut xml = root("table");
        // The attributes go into the root element, whose tag is open.
        xml.truncate(xml.len() - 1);
        xml.push_str(&format!(" id=\"{id}\""));
        for attribute in ["name", "displayName"] {
            xml.push_str(&format!(" {attribute}=\""));
            push_escaped(&mut xml, &table.name);
            xml.push('"');
        }

        xml.push_str(" ref=\"");
        write_area(table.area, &mut xml);
        xml.push('"');
        if !table.has_header_row {
            xml.push_str(" headerRowCount=\"0\"");
        }
        xml.push_str(if table.has_totals_row {
            " totalsRowCount=\"1\">"
        } else {
            " totalsRowShown=\"0\">"
        });

        xml.push_str(&format!("<tableColumns count=\"{}\">", table.columns.len()));
        for (index, column) in table.columns.iter().enumerate() {
            push_column(&mut xml, index + 1, column);
        }
        xml.push_str("</tableColumns></table>");
        Ok(xml)
    }
}

/// What the table has to say about a cell of its totals row.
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

fn push_column(xml: &mut String, id: usize, column: &TableColumn) {
    xml.push_str(&format!("<tableColumn id=\"{id}\" name=\""));
    push_attribute_text(xml, &column.name);
    xml.push('"');
    match &column.total {
        Some(ColumnTotal::Label(label)) => {
            xml.push_str(" totalsRowLabel=\"");
            push_attribute_text(xml, label);
            xml.push('"');
        }
        Some(ColumnTotal::Function(function)) => {
            xml.push_str(&format!(
                " totalsRowFunction=\"{}\"",
                function_word(*function)
            ));
        }
        Some(ColumnTotal::Formula(_)) => xml.push_str(" totalsRowFunction=\"custom\""),
        None => {}
    }

    let total = match &column.total {
        Some(ColumnTotal::Formula(formula)) => Some(formula),
        Some(ColumnTotal::Label(_) | ColumnTotal::Function(_)) | None => None,
    };
    if column.calculated.is_none() && total.is_none() {
        xml.push_str("/>");
        return;
    }

    xml.push('>');
    for (element, formula) in [
        ("calculatedColumnFormula", column.calculated.as_ref()),
        ("totalsRowFormula", total),
    ] {
        let Some(ColumnFormula { text, is_array }) = formula else {
            continue;
        };

        let array = if *is_array { " array=\"1\"" } else { "" };
        xml.push_str(&format!("<{element}{array}>"));
        push_escaped(xml, text);
        xml.push_str(&format!("</{element}>"));
    }
    xml.push_str("</tableColumn>");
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
