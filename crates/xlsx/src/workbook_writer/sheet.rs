use std::fmt;
use std::io::Write;
use std::iter::Peekable;
use std::vec;

use rustc_hash::FxHashSet;
use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos, Row};
use sheetwrite_document::{is_within, CellText, FileProblems};

use super::pieces::{Ids, SheetPieces};
use super::tables::{NewTable, TableRow};
use super::{
    content_type, relate_all, relationship, Contents, NewWorkbook, WorkbookWriter, BUFFER_BYTES,
};
use crate::drawn_objects::DrawnObjects;
use crate::error::{Error, Result, SheetFault};
use crate::formats::NewFormats;
use crate::package::relationships::Target;
use crate::package::NewPart;
use crate::rows::RowSettings;
use crate::sheet::{
    fills_from, write_cell, write_end_tag, write_row_tag, WrittenCell, WrittenFormula, WrittenValue,
};
use crate::spreadsheet::spreadsheet_part;
use crate::subjects::{TABLES, WORKSHEETS};
use crate::workbook::Visibility;
use crate::xml::writer::LeftOpen;

const DRAWING_STEM: &str = "xl/drawings/drawing";

#[derive(Debug, Clone, Default)]
pub struct NewSheet {
    pub name: String,
    pub visibility: Visibility,
    /// The area with all cells, if it is known. Excel finds it itself.
    pub used_area: Option<Area>,
    /// From the top down. Excel takes all hidden ones for rows that a person hid, not a filter.
    pub rows: Vec<RowSettings>,
    pub drawn: DrawnObjects,
    pub pieces: SheetPieces,
}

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
    ids: Ids,
    after_cells: String,
    after_drawing: String,
    extensions: String,
    drawn: DrawnObjects,
    contents: Contents,
    xml: String,
    /// `<worksheet>` and in it `<sheetData>`, which last until the end.
    worksheet: LeftOpen,
    cells: LeftOpen,
    open_row: Option<Row>,
    last_cell: Option<CellPos>,
    settled_rows: Peekable<SettledRows>,
    filled_areas: Vec<Area>,
    shared_formulas: FxHashSet<u32>,
    tables: Vec<NewTable>,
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
        let NewSheet {
            used_area,
            rows,
            drawn,
            pieces,
            // Written by `workbook_xml`.
            name: _,
            visibility: _,
        } = &mut workbook.sheets[index];
        let settled_rows = SettledRows {
            runs: std::mem::take(rows).into_iter().peekable(),
            next_row: 0,
        };
        let SheetPieces {
            properties,
            before_cells,
            after_cells,
            after_drawing,
            extensions,
            relationships,
        } = std::mem::take(pieces);
        let own_drawn = std::mem::take(drawn);
        let ids = relate_all(&mut part, relationships)?;

        let mut xml = String::new();
        let mut root = spreadsheet_part(&mut xml, WORKSHEETS.word).content();
        root.piece(&ids.put_into(&properties)?);
        if let Some(area) = *used_area {
            root.child("dimension").attribute("ref", area);
        }
        root.piece(&ids.put_into(&before_cells)?);
        let cells = root.child("sheetData").content().leave_open();
        let worksheet = root.leave_open();

        let on_sheet = workbook.tables.iter().filter(|table| table.sheet == index);
        let tables = on_sheet.map(NewTable::new).collect();

        Ok(Self {
            part,
            workbook,
            index,
            ids,
            after_cells,
            after_drawing,
            extensions,
            drawn: own_drawn,
            contents,
            xml,
            worksheet,
            cells,
            open_row: None,
            last_cell: None,
            settled_rows: settled_rows.peekable(),
            filled_areas: Vec::new(),
            shared_formulas: FxHashSet::default(),
            tables,
            tables_in_row: Vec::new(),
        })
    }

    pub const fn formats(&mut self) -> &mut NewFormats {
        &mut self.workbook.formats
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
        if style >= self.workbook.formats.count() {
            return Err(SheetFault::Style);
        }

        match cell.value {
            // The shared texts are the writer's own, which gives them their places.
            WrittenValue::SharedText(_) => return Err(SheetFault::SharedString),
            WrittenValue::TypedText(text) | WrittenValue::ResultText(text)
                if !is_within(text, CellText::UNITS_MAX) =>
            {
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

    /// For a caller that has a cell whose format isn't in the workbook's list.
    #[cold]
    #[must_use]
    pub fn missing_format(&self, at: CellPos) -> Error {
        self.refused(SheetFault::Style, at)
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
        self.cells.resume(&mut self.xml).end();
        let mut worksheet = self.worksheet.resume(&mut self.xml);
        worksheet.piece(&self.ids.put_into(&self.after_cells)?);

        let sheet_name = &self.workbook.sheets[self.index].name;
        let mut problems = FileProblems::on_sheet(sheet_name);
        let drawing = self.drawn.to_drawing(&self.workbook.images, &mut problems);
        let drawing_name = if drawing.is_empty() {
            None
        } else {
            let name = self.part.claim_numbered_name(DRAWING_STEM, ".xml");
            let target = Target::Part(name.as_str().to_owned());
            let id = self.part.relate(&relationship("drawing"), target)?;
            worksheet.child("drawing").attribute("r:id", id.as_str());
            Some(name)
        };
        worksheet.piece(&self.ids.put_into(&self.after_drawing)?);

        let mut table_parts = Vec::with_capacity(self.tables.len());
        if !self.tables.is_empty() {
            let list = worksheet.child("tableParts");
            let mut listed = list.attribute("count", self.tables.len()).content();
            for table in &self.tables {
                self.contents.table_count += 1;
                let number = self.contents.table_count;
                let name = TABLES.part_name(number);
                let target = Target::Part(name.clone());
                let id = self.part.relate(&relationship(TABLES.word), target)?;
                listed.child("tablePart").attribute("r:id", id.as_str());
                table_parts.push((name, table.xml(number)?));
            }
        }

        if !self.extensions.is_empty() {
            let mut extensions = worksheet.child("extLst").content();
            extensions.piece(&self.ids.put_into(&self.extensions)?);
        }

        worksheet.end();
        self.part.write(self.xml.as_bytes())?;
        let mut package = self.part.finish()?;
        for (name, xml) in table_parts {
            let mut part = package.start_part(&name, &content_type(TABLES.word))?;
            part.write(xml.as_bytes())?;
            package = part.finish()?;
        }

        if let Some(name) = drawing_name {
            let contents = &self.workbook.contents;
            package = drawing.write(package, name, contents, &mut problems)?;
        }
        if !problems.as_slice().is_empty() {
            self.contents.problems.push(problems);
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
        let settings = settled.map(|(_, settings)| settings);
        write_row_tag(&mut self.xml, "", row.index(), settings.as_ref(), true);
        self.open_row = Some(row);

        self.filled_areas.retain(|area| area.last().row >= row);
        self.tables_in_row.clear();
        let tables = self.tables.iter().enumerate();
        self.tables_in_row
            .extend(tables.filter_map(|(index, table)| Some((index, table.special_row(row)?))));
        Ok(())
    }

    fn write_empty_row(&mut self, row: u32, settings: &RowSettings) -> Result<()> {
        self.make_room()?;
        write_row_tag(&mut self.xml, "", row, Some(settings), false);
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
            write_end_tag(&mut self.xml, "", "row");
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
