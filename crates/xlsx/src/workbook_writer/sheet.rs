use std::fmt;
use std::io::Write;
use std::iter::{Flatten, Peekable};
use std::ops::RangeInclusive;
use std::vec;

use rustc_hash::FxHashSet;
use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Row};

use super::tables::{NewTable, TableRow};
use super::{
    content_type, relationship, root, Contents, NewWorkbook, WorkbookWriter, BUFFER_BYTES,
};
use crate::error::{Error, Result, SheetFault};
use crate::package::relationships::Target;
use crate::package::NewPart;
use crate::sheet::{fills_from, write_cell, WrittenCell, WrittenFormula, WrittenValue};
use crate::workbook::Visibility;

const TEXT_UNITS_MAX: usize = 32_767;

#[derive(Debug, Clone, Copy)]
pub struct NewSheet<'a> {
    pub name: &'a str,
    pub visibility: Visibility,
    /// The area with all cells, if it is known. Excel finds it itself.
    pub used_area: Option<Area>,
    /// The first and last row of each run of hidden rows, from the top down. Excel takes all of
    /// them for rows that a person hid, not a filter.
    pub hidden_rows: &'a [[u32; 2]],
}

type HiddenRows = Peekable<Flatten<vec::IntoIter<RangeInclusive<u32>>>>;

/// A sheet that takes its cells by row and then by column. [`Self::finish`] gives the workbook
/// back.
pub struct SheetWriter<'a, W> {
    part: NewPart<W>,
    workbook: NewWorkbook<'a>,
    name: &'a str,
    contents: Contents,
    xml: String,
    open_row: Option<Row>,
    last_cell: Option<CellPos>,
    /// The hidden rows that aren't written yet.
    hidden_rows: HiddenRows,
    /// The areas that formulas fill, from the open row on.
    filled_areas: Vec<Area>,
    /// The shared formulas whose first cell was written.
    shared_formulas: FxHashSet<u32>,
    tables: Vec<NewTable>,
    /// The tables with their header or totals in the open row.
    tables_in_row: Vec<(usize, TableRow)>,
}

impl<'a, W: Write> SheetWriter<'a, W> {
    pub(super) fn start(
        part: NewPart<W>,
        workbook: NewWorkbook<'a>,
        contents: Contents,
        index: usize,
        sheet: &NewSheet<'a>,
    ) -> Self {
        let runs = sheet.hidden_rows.iter().map(|&[first, last]| first..=last);
        let hidden_rows: Vec<_> = runs.collect();

        let mut xml = root("worksheet");
        if let Some(area) = sheet.used_area {
            xml.push_str("<dimension ref=\"");
            write_area(area, &mut xml);
            xml.push_str("\"/>");
        }
        xml.push_str("<sheetData>");

        let tables = workbook.tables.iter();
        let on_sheet = tables.filter(|table| table.sheet == index);

        Self {
            part,
            workbook,
            name: sheet.name,
            contents,
            xml,
            open_row: None,
            last_cell: None,
            hidden_rows: hidden_rows.into_iter().flatten().peekable(),
            filled_areas: Vec::new(),
            shared_formulas: FxHashSet::default(),
            tables: on_sheet.map(NewTable::new).collect(),
            tables_in_row: Vec::new(),
        }
    }

    /// Fails for a cell with which the file couldn't be opened, such as one that doesn't come after
    /// the one before.
    pub fn write_cell(&mut self, cell: &WrittenCell<'_>) -> Result<()> {
        self.check_cell(cell)
            .map_err(|fault| self.refused(fault, cell.at))?;

        self.last_cell = Some(cell.at);
        if cell.is_nothing() {
            return Ok(());
        }

        if self.open_row != Some(cell.at.row) {
            self.start_row(cell.at.row)?;
        }

        for &(table, row) in &self.tables_in_row {
            let noticed = self.tables[table].notice(row, cell);
            noticed.map_err(|fault| self.refused(fault, cell.at))?;
        }

        self.contents.has_spills |= matches!(cell.formula, Some(WrittenFormula::Spilling { .. }));
        let value = if let WrittenValue::TypedText(text) = cell.value {
            WrittenValue::SharedText(self.contents.strings.index_of(text))
        } else {
            cell.value
        };
        write_cell(&mut self.xml, "", &WrittenCell { value, ..*cell });
        Ok(())
    }

    fn check_cell(&mut self, cell: &WrittenCell<'_>) -> Result<(), SheetFault> {
        if self.last_cell.is_some_and(|before| before >= cell.at) {
            return Err(SheetFault::RowOrder);
        }

        if usize_from_u32(cell.style) >= self.workbook.cell_formats.len().max(1) {
            return Err(SheetFault::Style);
        }

        match cell.value {
            // The shared texts are the writer's own, which gives them their places.
            WrittenValue::SharedText(_) => return Err(SheetFault::SharedString),
            WrittenValue::TypedText(text) | WrittenValue::ResultText(text) if is_too_long(text) => {
                return Err(SheetFault::LongText);
            }
            WrittenValue::TypedText(_)
            | WrittenValue::ResultText(_)
            | WrittenValue::Blank
            | WrittenValue::Number(_)
            | WrittenValue::Bool(_)
            | WrittenValue::Error(_) => {}
        }

        let mut filled = self.filled_areas.iter();
        if cell.formula.is_some() && filled.any(|area| area.contains(cell.at)) {
            return Err(SheetFault::Formula);
        }

        let is_complete = match cell.formula {
            None => true,
            Some(WrittenFormula::Normal(text)) => !text.is_empty(),
            Some(
                WrittenFormula::Array { area, text } | WrittenFormula::Spilling { area, text },
            ) => {
                if self.meets_table(area) {
                    return Err(SheetFault::FilledTable);
                }

                self.filled_areas.push(area);
                !text.is_empty() && fills_from(area, cell.at)
            }
            Some(WrittenFormula::SharedFirst { index, area, text }) => {
                let is_new = self.shared_formulas.insert(index);
                is_new && !text.is_empty() && area.contains(cell.at)
            }
            Some(WrittenFormula::SharedUse { index }) => self.shared_formulas.contains(&index),
            // Nobody knows here what it says.
            Some(WrittenFormula::Xml(_)) => false,
        };
        is_complete.then_some(()).ok_or(SheetFault::Formula)
    }

    /// Whether a formula would fill several cells of which one is in a table.
    fn meets_table(&self, filled: Area) -> bool {
        let mut tables = self.tables.iter();
        filled.first() != filled.last() && tables.any(|table| table.area().intersects(filled))
    }

    #[cold]
    fn refused(&self, fault: SheetFault, at: CellPos) -> Error {
        let mut subject = format!("the cell {}!", self.name);
        write_area(Area::new(at, at), &mut subject);
        Error::from(fault).about(subject)
    }

    /// Fails while a table lacks a cell of its header.
    pub fn finish(mut self) -> Result<WorkbookWriter<'a, W>> {
        self.close_row();
        while let Some(row) = self.hidden_rows.next() {
            self.write_hidden_row(row)?;
        }
        self.xml.push_str("</sheetData>");

        let mut table_parts = Vec::with_capacity(self.tables.len());
        if !self.tables.is_empty() {
            let count = self.tables.len();
            self.xml
                .push_str(&format!("<tableParts count=\"{count}\">"));
            for table in &self.tables {
                self.contents.table_count += 1;
                let number = self.contents.table_count;
                let name = format!("xl/tables/table{number}.xml");
                let target = Target::Part(name.clone());
                let id = self.part.relate(&relationship("table"), target)?;
                self.xml.push_str(&format!("<tablePart r:id=\"{id}\"/>"));
                table_parts.push((name, table.xml(number)?));
            }
            self.xml.push_str("</tableParts>");
        }

        self.xml.push_str("</worksheet>");
        self.part.write(self.xml.as_bytes())?;
        let mut package = self.part.finish()?;
        for (name, xml) in table_parts {
            let mut part = package.start_part(&name, &content_type("table"))?;
            part.write(xml.as_bytes())?;
            package = part.finish()?;
        }

        Ok(WorkbookWriter {
            package,
            workbook: self.workbook,
            contents: self.contents,
        })
    }

    fn start_row(&mut self, row: Row) -> Result<()> {
        self.close_row();
        while let Some(hidden) = self.hidden_rows.next_if(|hidden| *hidden < row.index()) {
            self.write_hidden_row(hidden)?;
        }

        self.make_room()?;
        let is_hidden = self.hidden_rows.next_if_eq(&row.index()).is_some();
        let mark = if is_hidden { " hidden=\"1\"" } else { "" };
        self.xml
            .push_str(&format!("<row r=\"{}\"{mark}>", row.index() + 1));
        self.open_row = Some(row);

        self.filled_areas.retain(|area| area.last().row >= row);
        self.tables_in_row.clear();
        let tables = self.tables.iter().enumerate();
        self.tables_in_row
            .extend(tables.filter_map(|(index, table)| Some((index, table.special_row(row)?))));
        Ok(())
    }

    /// A hidden row without cells.
    fn write_hidden_row(&mut self, row: u32) -> Result<()> {
        self.make_room()?;
        self.xml
            .push_str(&format!("<row r=\"{}\" hidden=\"1\"/>", row + 1));
        Ok(())
    }

    fn make_room(&mut self) -> Result<()> {
        if self.xml.len() >= BUFFER_BYTES {
            self.part.write(self.xml.as_bytes())?;
            self.xml.clear();
        }

        Ok(())
    }

    fn close_row(&mut self) {
        if self.open_row.take().is_some() {
            self.xml.push_str("</row>");
        }
    }
}

/// Excel wants to repair a workbook with a longer text in a cell.
fn is_too_long(text: &str) -> bool {
    text.len() > TEXT_UNITS_MAX && text.encode_utf16().count() > TEXT_UNITS_MAX
}

impl<W> fmt::Debug for SheetWriter<'_, W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SheetWriter")
            .field("last_cell", &self.last_cell)
            .finish_non_exhaustive()
    }
}
