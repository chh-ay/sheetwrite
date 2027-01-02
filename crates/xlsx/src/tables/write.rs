//! A table keeps the names of its columns and what its totals row shows a second time, beside the
//! cells. Excel refuses the whole workbook where the two differ, so both are taken from the cells.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Row};
use sheetwrite_document::{ColumnTotal, ShortText, Table, TableStyle, TotalsFunction};

use super::{FileTable, ObjectFormula};
use crate::error::{Error, Result, SheetFault};
use crate::escaped_text::CellText;
use crate::file_words::FileWord;
use crate::filters::{write_filter, write_sort, NewFilterColumn, NewSort, NewSortKey};
use crate::formats::NewFormats;
use crate::sheet::{WrittenCell, WrittenFormula, WrittenValue};
use crate::spreadsheet::spreadsheet_part;
use crate::subjects::TABLES;
use crate::xml::writer::{Element, OpenTag};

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

    /// The colours of its filter and its sort are in `formats`.
    pub(crate) fn xml(&self, id: u32, formats: &mut NewFormats) -> Result<String> {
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
            .optional_attribute(
                "totalsRowShown",
                (!table.has_totals && !table.had_totals).then_some(false),
            )
            .content();
        write_filter_and_sort(&mut root, table, formats);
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
        if let Some(style) = &table.style {
            write_style(root.child("tableStyleInfo"), style);
        }
        root.end();
        Ok(xml)
    }
}

/// In the order of the file format. Each column is found by its id, and one that the table doesn't
/// have is without effect.
fn write_filter_and_sort(root: &mut Element<'_>, table: &Table, formats: &mut NewFormats) {
    let Some(with_cells) = table.columns_with_cells() else {
        return;
    };
    let columns: Vec<_> = (0..).zip(with_cells).collect();
    let (Some((_, (_, first))), Some((_, (_, last)))) = (columns.first(), columns.last()) else {
        return;
    };
    let data = Area::new(first.first(), last.last());

    if let Some(filter) = &table.filter {
        let own = filter.columns.as_slice();
        let in_order = columns.iter().filter_map(|(place, (column, _))| {
            let filtered = own.iter().find(|one| one.column_id == column.id)?;
            Some(NewFilterColumn {
                place: *place,
                condition: filtered.condition.as_ref(),
                hides_button: filtered.hides_button,
            })
        });
        let filtered: Vec<_> = in_order.collect();
        let with_buttons = Area::new(table.area.first(), data.last());
        let tag = root.child("autoFilter");
        write_filter(tag, with_buttons, &filtered, None, formats);
    }

    let keys = table.sort_keys.iter().flat_map(|keys| keys.as_slice());
    let found_keys = keys.filter_map(|key| {
        let mut all = columns.iter().map(|(_, its)| its);
        let (_, cells) = all.find(|(column, _)| column.id == key.column_id)?;
        Some(NewSortKey {
            cells: *cells,
            by: &key.by,
            is_descending: key.is_descending,
        })
    });
    let sort = NewSort {
        area: data,
        keys: found_keys.collect(),
    };
    if !sort.keys.is_empty() {
        write_sort(root.child("sortState"), &sort, formats);
    }
}

fn write_style(tag: OpenTag<'_>, style: &TableStyle) {
    let name = style.name.as_ref().map(ShortText::as_str);
    tag.optional_attribute("name", name.map(CellText))
        .attribute("showFirstColumn", style.shows_first_column)
        .attribute("showLastColumn", style.shows_last_column)
        .attribute("showRowStripes", style.shows_row_stripes)
        .attribute("showColumnStripes", style.shows_column_stripes);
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
            match TotalsFunction::of_formula(text, table_name, column_name) {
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
