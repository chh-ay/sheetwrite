use std::fmt;
use std::io::Write;
use std::iter::Peekable;
use std::vec;

use rustc_hash::FxHashSet;
use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Row};

use super::pieces::{Ids, SheetPieces};
use super::tables::{NewTable, TableRow};
use super::{
    content_type, relate_all, relationship, root, CellFormats, Contents, NewWorkbook,
    WorkbookWriter, BUFFER_BYTES,
};
use crate::error::{Error, Result, SheetFault};
use crate::package::relationships::Target;
use crate::package::NewPart;
use crate::rows::RowSettings;
use crate::sheet::{
    fills_from, push_number, write_cell, WrittenCell, WrittenFormula, WrittenValue,
};
use crate::workbook::Visibility;

const TEXT_UNITS_MAX: usize = 32_767;

#[derive(Debug, Clone)]
pub struct NewSheet {
    pub name: String,
    pub visibility: Visibility,
    /// The area with all cells, if it is known. Excel finds it itself.
    pub used_area: Option<Area>,
    /// From the top down. Excel takes all hidden ones for rows that a person hid, not a filter.
    pub rows: Vec<RowSettings>,
    pub pieces: SheetPieces,
}

impl NewSheet {
    /// A visible sheet without settings.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            visibility: Visibility::Visible,
            used_area: None,
            rows: Vec::new(),
            pieces: SheetPieces::default(),
        }
    }
}

/// Each row that has settings.
#[derive(Debug)]
struct SettledRows {
    runs: Peekable<vec::IntoIter<RowSettings>>,
    next_row: u32,
}

impl Iterator for SettledRows {
    type Item = (u32, RowSettings);

    fn next(&mut self) -> Option<Self::Item> {
        let settings = *self.runs.peek()?;
        let row = self.next_row.max(settings.rows.first());
        if row == settings.rows.last() {
            self.runs.next();
        }

        self.next_row = row + 1;
        Some((row, settings))
    }
}

/// A sheet that takes its cells by row and then by column. [`Self::finish`] gives the workbook
/// back.
pub struct SheetWriter<W> {
    part: NewPart<W>,
    workbook: NewWorkbook,
    index: usize,
    format_count: Option<usize>,
    ids: Ids,
    after_cells: String,
    extensions: String,
    contents: Contents,
    xml: String,
    open_row: Option<Row>,
    last_cell: Option<CellPos>,
    /// The rows with settings that aren't written yet.
    settled_rows: Peekable<SettledRows>,
    /// The areas that formulas fill, from the open row on.
    filled_areas: Vec<Area>,
    /// The shared formulas whose first cell was written.
    shared_formulas: FxHashSet<u32>,
    tables: Vec<NewTable>,
    /// The tables with their header or totals in the open row.
    tables_in_row: Vec<(usize, TableRow)>,
}

impl<W: Write> SheetWriter<W> {
    pub(super) fn start(
        mut part: NewPart<W>,
        mut workbook: NewWorkbook,
        contents: Contents,
        index: usize,
    ) -> Result<Self> {
        // The sheet is written once, so its settings and pieces can move out.
        let sheet = &mut workbook.sheets[index];
        let settled_rows = SettledRows {
            runs: std::mem::take(&mut sheet.rows).into_iter().peekable(),
            next_row: 0,
        };
        let SheetPieces {
            properties,
            before_cells,
            after_cells,
            extensions,
            relationships,
        } = std::mem::take(&mut sheet.pieces);
        let ids = relate_all(&mut part, relationships)?;

        let mut xml = root("worksheet");
        xml.push_str(&ids.put_into(&properties)?);
        if let Some(area) = sheet.used_area {
            xml.push_str("<dimension ref=\"");
            write_area(area, &mut xml);
            xml.push_str("\"/>");
        }
        xml.push_str(&ids.put_into(&before_cells)?);
        xml.push_str("<sheetData>");

        let on_sheet = workbook.tables.iter().filter(|table| table.sheet == index);
        let tables = on_sheet.map(NewTable::new).collect();
        let format_count = match &workbook.cell_formats {
            CellFormats::Listed(formats) => Some(formats.len().max(1)),
            CellFormats::Part(_) => None,
        };

        Ok(Self {
            part,
            workbook,
            index,
            format_count,
            ids,
            after_cells,
            extensions,
            contents,
            xml,
            open_row: None,
            last_cell: None,
            settled_rows: settled_rows.peekable(),
            filled_areas: Vec::new(),
            shared_formulas: FxHashSet::default(),
            tables,
            tables_in_row: Vec::new(),
        })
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

        let mut filled = self.filled_areas.iter();
        let is_result = cell.formula.is_some() || filled.any(|area| area.contains(cell.at));
        let metadata = &mut self.contents.metadata;
        metadata.has_spills |= matches!(cell.formula, Some(WrittenFormula::Spilling { .. }));
        let mark = metadata.value_mark(cell, is_result);
        let value_mark = mark.map_or_else(String::new, |place| format!(" vm=\"{place}\""));

        let value = if let WrittenValue::TypedText(text) = cell.value {
            WrittenValue::SharedText(self.contents.strings.index_of(text))
        } else {
            cell.value
        };
        let written = WrittenCell {
            other_attributes: &value_mark,
            value,
            ..*cell
        };
        write_cell(&mut self.xml, "", &written);
        Ok(())
    }

    fn check_cell(&mut self, cell: &WrittenCell<'_>) -> Result<(), SheetFault> {
        if self.last_cell.is_some_and(|before| before >= cell.at) {
            return Err(SheetFault::RowOrder);
        }

        let style = usize_from_u32(cell.style);
        if self.format_count.is_some_and(|count| style >= count) {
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

    /// For a caller whose sheet has `stored` cells, of which only `written` came here.
    #[cold]
    #[must_use]
    pub fn lost_cells(&self, written: usize, stored: usize) -> Error {
        let name = &self.workbook.sheets[self.index].name;
        Error::from(SheetFault::LostCells)
            .about(format!("the sheet {name}, {written} of {stored} cells"))
    }

    #[cold]
    fn refused(&self, fault: SheetFault, at: CellPos) -> Error {
        let mut subject = format!("the cell {}!", self.workbook.sheets[self.index].name);
        write_area(Area::new(at, at), &mut subject);
        Error::from(fault).about(subject)
    }

    /// Fails while a table lacks a cell of its header.
    pub fn finish(mut self) -> Result<WorkbookWriter<W>> {
        self.close_row();
        while let Some((row, settings)) = self.settled_rows.next() {
            self.write_empty_row(row, &settings)?;
        }
        self.xml.push_str("</sheetData>");
        self.xml.push_str(&self.ids.put_into(&self.after_cells)?);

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

        if !self.extensions.is_empty() {
            self.xml.push_str("<extLst>");
            self.xml.push_str(&self.ids.put_into(&self.extensions)?);
            self.xml.push_str("</extLst>");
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
        let is_before = |settled: &(u32, RowSettings)| settled.0 < row.index();
        while let Some((earlier, settings)) = self.settled_rows.next_if(is_before) {
            self.write_empty_row(earlier, &settings)?;
        }

        self.make_room()?;
        let is_own = |settled: &(u32, RowSettings)| settled.0 == row.index();
        let settled = self.settled_rows.next_if(is_own);
        self.push_row_tag(row.index(), settled.map(|(_, settings)| settings).as_ref());
        self.xml.push('>');
        self.open_row = Some(row);

        self.filled_areas.retain(|area| area.last().row >= row);
        self.tables_in_row.clear();
        let tables = self.tables.iter().enumerate();
        self.tables_in_row
            .extend(tables.filter_map(|(index, table)| Some((index, table.special_row(row)?))));
        Ok(())
    }

    /// A row with settings and without cells.
    fn write_empty_row(&mut self, row: u32, settings: &RowSettings) -> Result<()> {
        self.make_room()?;
        self.push_row_tag(row, Some(settings));
        self.xml.push_str("/>");
        Ok(())
    }

    /// Leaves the tag open.
    fn push_row_tag(&mut self, row: u32, known: Option<&RowSettings>) {
        self.xml.push_str(&format!("<row r=\"{}\"", row + 1));
        let Some(settings) = known else {
            return;
        };

        if let Some(style) = settings.style {
            self.xml
                .push_str(&format!(" s=\"{style}\" customFormat=\"1\""));
        }
        if let Some(height) = settings.height {
            self.xml.push_str(" ht=\"");
            push_number(&mut self.xml, height.points);
            self.xml.push_str(if height.is_custom {
                "\" customHeight=\"1\""
            } else {
                "\""
            });
        }
        if settings.is_hidden {
            self.xml.push_str(" hidden=\"1\"");
        }
        if settings.outline_level > 0 {
            let level = settings.outline_level;
            self.xml.push_str(&format!(" outlineLevel=\"{level}\""));
        }
        if settings.is_collapsed {
            self.xml.push_str(" collapsed=\"1\"");
        }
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

impl<W> fmt::Debug for SheetWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SheetWriter")
            .field("last_cell", &self.last_cell)
            .finish_non_exhaustive()
    }
}
