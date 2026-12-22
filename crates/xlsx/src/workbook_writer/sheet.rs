use std::fmt;
use std::io::Write;
use std::iter::{Flatten, Peekable};
use std::ops::RangeInclusive;
use std::vec;

use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::{Area, CellPos, Row};

use super::tables::{NewTable, TableRow};
use super::{content_type, relationship, root, Contents, WorkbookWriter};
use crate::error::{Result, SheetFault};
use crate::package::relationships::Target;
use crate::package::NewPart;
use crate::sheet::{write_cell, WrittenCell, WrittenFormula, WrittenValue};
use crate::tables::Table;
use crate::workbook::Visibility;

/// The XML goes to the output once there is this much of it.
const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct NewSheet<'a> {
    /// Another one than each sheet before it, in small letters too.
    pub name: &'a str,
    pub visibility: Visibility,
    /// The area with all cells, if it is known. Excel finds it itself.
    pub used_area: Option<Area>,
    /// The first and last row of each run of hidden rows, from the top down.
    pub hidden_rows: &'a [[u32; 2]],
    /// The tables on this sheet. What a totals row shows is taken from its cells.
    pub tables: &'a [Table],
}

type HiddenRows = Peekable<Flatten<vec::IntoIter<RangeInclusive<u32>>>>;

/// A sheet that takes its cells by row and then by column. [`Self::finish`] gives the workbook
/// back.
pub struct SheetWriter<W> {
    part: NewPart<W>,
    contents: Contents,
    xml: String,
    open_row: Option<Row>,
    last_cell: Option<CellPos>,
    /// The hidden rows that aren't written yet.
    hidden_rows: HiddenRows,
    tables: Vec<NewTable>,
    /// The tables with their header or totals in the open row.
    tables_in_row: Vec<(usize, TableRow)>,
}

impl<W: Write> SheetWriter<W> {
    pub(super) fn start(
        part: NewPart<W>,
        contents: Contents,
        sheet: &NewSheet<'_>,
    ) -> Result<Self> {
        let are_in_order = sheet
            .hidden_rows
            .windows(2)
            .all(|runs| runs[0][1] < runs[1][0]);
        let last_row = sheet.hidden_rows.last().map_or(0, |run| run[1]);
        if !are_in_order || Row::new(last_row).is_none() {
            return Err(SheetFault::RowOrder.into());
        }

        let runs = sheet.hidden_rows.iter().map(|&[first, last]| first..=last);
        let hidden_rows: Vec<_> = runs.collect();

        let mut xml = root("worksheet");
        if let Some(area) = sheet.used_area {
            xml.push_str("<dimension ref=\"");
            write_area(area, &mut xml);
            xml.push_str("\"/>");
        }
        xml.push_str("<sheetData>");

        Ok(Self {
            part,
            contents,
            xml,
            open_row: None,
            last_cell: None,
            hidden_rows: hidden_rows.into_iter().flatten().peekable(),
            tables: sheet.tables.iter().map(NewTable::new).collect(),
            tables_in_row: Vec::new(),
        })
    }

    /// Fails for a cell that doesn't come after the one before, because Excel opens no such sheet.
    pub fn write_cell(&mut self, cell: &WrittenCell<'_>) -> Result<()> {
        if self.last_cell.is_some_and(|before| before >= cell.at) {
            return Err(SheetFault::RowOrder.into());
        }

        self.last_cell = Some(cell.at);
        if cell.is_nothing() {
            return Ok(());
        }

        if self.open_row != Some(cell.at.row) {
            self.start_row(cell.at.row)?;
        }

        for &(table, row) in &self.tables_in_row {
            self.tables[table].notice(row, cell)?;
        }

        self.contents.last_style = self.contents.last_style.max(cell.style);
        self.contents.has_spills |= matches!(cell.formula, Some(WrittenFormula::Spilling { .. }));
        let value = if let WrittenValue::TypedText(text) = cell.value {
            WrittenValue::SharedText(self.contents.strings.index_of(text))
        } else {
            cell.value
        };
        write_cell(&mut self.xml, "", &WrittenCell { value, ..*cell });
        Ok(())
    }

    pub fn finish(mut self) -> Result<WorkbookWriter<W>> {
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

impl<W> fmt::Debug for SheetWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SheetWriter")
            .field("last_cell", &self.last_cell)
            .finish_non_exhaustive()
    }
}
