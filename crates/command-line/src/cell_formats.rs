//! Which format a cell of the file has, for the cells that hold something and for the blank ones.

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};
use sheetwrite_document::{A1Reference, AreaIndex, Problem, ProblemCode, SheetArea, SheetId};
use sheetwrite_engine::{ViewMemory, ViewedPart, Workbook};

use crate::sheet_size::ReachedCells;
use crate::workbook_file::{id_of_sheet, FileSheet, FormatNumber, WorkbookFile};

/// A view has room for more.
const CELLS_AT_ONCE: usize = 1 << 17;

/// The formats of a sheet's cells in some areas.
pub(crate) struct CellFormats<'a> {
    own: FxHashMap<CellPos, FormatNumber>,
    rows: &'a [(Lines, FormatNumber)],
    columns: Vec<(Lines, FormatNumber)>,
}

impl<'a> CellFormats<'a> {
    pub(crate) fn in_areas(workbook: &WorkbookFile, sheet: &'a FileSheet, areas: &[Area]) -> Self {
        let wanted: AreaIndex = areas.iter().copied().collect();
        let is_wanted = |at| wanted.meeting(Area::new(at, at)).next().is_some();
        let cells = sheet.formatted_cells().map(|(at, _, format)| (at, format));
        Self {
            own: cells.filter(|(at, _)| is_wanted(*at)).collect(),
            rows: &sheet.row_formats,
            columns: column_formats(workbook, sheet),
        }
    }

    /// In Excel's order: that of the cell itself, of its row, of its column, of the workbook. This
    /// goes, with [`misread_cells`], once the workbook knows the formats of rows itself.
    pub(crate) fn format_of(&self, at: CellPos) -> FormatNumber {
        let own = self.own.get(&at).copied();
        own.or_else(|| format_of_line(self.rows, at.row.index()))
            .or_else(|| format_of_line(&self.columns, at.col.index()))
            .unwrap_or_default()
    }
}

/// `runs` come in order, and no two hold the same line.
fn format_of_line(runs: &[(Lines, FormatNumber)], line: u32) -> Option<FormatNumber> {
    let place = runs.partition_point(|(run, _)| run.last() < line);
    let (run, format) = runs.get(place)?;
    run.contains(line).then_some(*format)
}

/// Where the runs of a damaged file overlap, the later one counts, unless it would open a column.
pub(crate) fn column_formats(
    workbook: &WorkbookFile,
    sheet: &FileSheet,
) -> Vec<(Lines, FormatNumber)> {
    let is_locked = |number: FormatNumber| {
        let format = workbook.formats.get(usize_from_u32(number));
        format.is_none_or(|own| own.protection.locked != Some(false))
    };
    let columns = &sheet.column_formats;
    let last = columns.iter().map(|(run, _)| run.last()).max();
    let mut named = vec![None; last.map_or(0, |column| usize_from_u32(column) + 1)];
    for (run, format) in columns {
        let can_open = !is_locked(*format);
        for before in &mut named[usize_from_u32(run.first())..=usize_from_u32(run.last())] {
            if !(can_open && before.is_some_and(is_locked)) {
                *before = Some(*format);
            }
        }
    }

    let formats: Vec<FormatNumber> = named.into_iter().map(Option::unwrap_or_default).collect();
    let mut first = 0;
    let alike = formats.chunk_by(|one, next| one == next);
    alike
        .filter_map(|run| {
            let count = u32_from_usize(run.len());
            let lines = Lines::new(Axis::Column, first, count)?;
            first += count;
            Some((lines, run[0]))
        })
        .filter(|(_, format)| *format != 0)
        .collect()
}

/// What a typed text means depends on the number format of its cell. The workbook has those of the
/// cells that the edits name, but an edit can make the sheet longer, and then whole rows and columns
/// reach others. `changed` is what the edits wrote; none of them changed a format.
pub(crate) fn misread_cells(
    workbook: &WorkbookFile,
    reached: &[ReachedCells],
    edited: &Workbook,
    changed: &[SheetArea],
) -> Vec<Problem> {
    let mut memory = ViewMemory::default();
    let sheets = workbook.sheets.iter().zip(reached).enumerate();
    let found = sheets.filter_map(|(index, (sheet, cells))| {
        let typed: AreaIndex = cells.typed.iter().copied().collect();
        let id = SheetId::new(&id_of_sheet(index))?;
        let on_sheet = changed.iter().filter(|written| written.sheet_id == id);
        let filled: Vec<Area> = on_sheet
            .flat_map(|written| {
                let meeting = typed.meeting(written.area);
                meeting.filter_map(|area| area.intersection(written.area))
            })
            .collect();
        if filled.is_empty() {
            return None;
        }

        let formats = CellFormats::in_areas(workbook, sheet, &filled);
        filled.iter().find_map(|area| {
            let rows: Vec<Row> = area.rows().collect();
            let columns: Vec<Col> = area.columns().collect();
            let row_count = CELLS_AT_ONCE.div_euclid(columns.len()).max(1);
            rows.chunks(row_count).find_map(|some| {
                let part = ViewedPart {
                    sheet_id: id.clone(),
                    rows: some.to_vec(),
                    columns: columns.clone(),
                };
                misread_cell(workbook, sheet, &formats, edited, &part, &mut memory)
            })
        })
    });
    found.collect()
}

fn misread_cell(
    workbook: &WorkbookFile,
    sheet: &FileSheet,
    formats: &CellFormats<'_>,
    edited: &Workbook,
    part: &ViewedPart,
    memory: &mut ViewMemory,
) -> Option<Problem> {
    let views = match edited.view(std::slice::from_ref(part), memory) {
        Ok(views) => views,
        Err(problem) => return Some(problem),
    };
    let view = views.first()?;

    let columns = &part.columns;
    let rows = part.rows.iter();
    let places = rows.flat_map(|row| {
        columns.iter().map(|column| CellPos {
            row: *row,
            col: *column,
        })
    });
    let mut cells = places.zip(&view.cells);
    let (at, _) = cells.find(|(at, cell)| {
        let of_file = workbook.formats.get(usize_from_u32(formats.format_of(*at)));
        let shown = view.looks.get(usize_from_u32(cell.look));
        let numbers = of_file.zip(shown);
        numbers.is_none_or(|(own, look)| own.number_format != look.number_format)
    })?;

    let place = A1Reference::new(Some(&sheet.name), Area::new(at, at));
    let message = format!("Text was typed into {place} before the format of this cell was known.");
    let problem = Problem::new(ProblemCode::EditNotSupported, message).at(place);
    Some(problem.with_hint("Name the cells instead of whole rows or columns."))
}
