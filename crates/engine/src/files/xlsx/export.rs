//! The cells of a sheet into an XLSX file, a few rows at a time, so that a page can react between
//! two calls.

use std::io::Write;
use std::iter::Peekable;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::{Area, CellError, CellPos, Col, Row};
use sheetwrite_xlsx::{ErrorReason, SpillObstacle, WrittenFormula};

pub use sheetwrite_xlsx::CellFormats;
pub use sheetwrite_xlsx::DeflatedBytes;
pub use sheetwrite_xlsx::Error;
pub use sheetwrite_xlsx::ErrorKind;
pub use sheetwrite_xlsx::Excess;
pub use sheetwrite_xlsx::ExtraPart;
pub use sheetwrite_xlsx::Limits;
pub use sheetwrite_xlsx::NewRelationship;
pub use sheetwrite_xlsx::NewSheet;
pub use sheetwrite_xlsx::NewWorkbook;
pub use sheetwrite_xlsx::Relationship;
pub use sheetwrite_xlsx::RowHeight;
pub use sheetwrite_xlsx::RowSettings;
pub use sheetwrite_xlsx::SheetPieces;
pub use sheetwrite_xlsx::SheetWriter;
pub use sheetwrite_xlsx::Target;
pub use sheetwrite_xlsx::Visibility;
pub use sheetwrite_xlsx::WorkbookPieces;
pub use sheetwrite_xlsx::WorkbookWriter;
pub use sheetwrite_xlsx::WrittenCell;
pub use sheetwrite_xlsx::WrittenValue;

use crate::cells::{payload_num, payload_str_id, values_revision, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_tokens::check_formula_syntax;
use crate::formula_xlsx::{reads_live_data, FileSpelling};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{
    CellKey, FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER,
    KIND_STRING,
};

/// A column and one of the store's styles in it.
pub type ColumnStyle = (u32, u32);

/// Each style that a cell of the sheet has, by its column. A column can have a format of its own,
/// so the same style can stand for another format there.
#[must_use]
pub fn column_styles(store: &CellStore, sheet: u32) -> FxHashSet<ColumnStyle> {
    let mut found = FxHashSet::default();
    let Some(data) = store.sheets.get(SheetHandle::from_raw(sheet).index()) else {
        return found;
    };

    for column in 0..data.cells.n_cols() {
        let mut last_style = None;
        for (_, cell) in data.cells.used_cells(column, 0..usize::MAX) {
            if last_style != Some(cell.style) {
                found.insert((u32_from_usize(column), cell.style));
                last_style = Some(cell.style);
            }
        }
    }

    found
}

/// What the store doesn't know about a sheet.
#[derive(Clone, Debug, Default)]
pub struct SheetOptions {
    /// The place in the file's list of formats for each of [`column_styles`].
    pub formats: FxHashMap<ColumnStyle, u32>,
    pub merged: Vec<Area>,
    /// By row and column.
    pub replaced: Vec<ReplacedCell>,
}

/// A cell that the file shows in another way than the store does, such as the output of a pivot
/// table or a link in its own colour.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplacedCell {
    pub at: CellKey,
    /// Its place in the file's list of formats.
    pub format: u32,
    /// `None` keeps what the store has there.
    pub value: Option<ReplacedValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReplacedValue {
    Blank,
    Number(f64),
    Bool(bool),
    Error(CellError),
    Text(String),
}

/// What a formula's file text needs from outside the store: the number of a linked workbook, or the
/// name of a measure. `None` when the text stays as it is.
pub trait HostSpelling {
    /// Called only for a formula that may need it.
    fn spell(&mut self, formula: &str) -> Option<String>;
}

/// Functions whose calls the host may spell in another way: Excel's Euro Currency Tools are another
/// workbook, and a pivot table over the data model names its measures.
const HOST_FUNCTIONS: [&str; 2] = ["EUROCONVERT", "GETPIVOTDATA"];

fn may_need_host(formula: &str) -> bool {
    let has_call = |name: &str| {
        let mut places = formula.as_bytes().windows(name.len());
        places.any(|text| text.eq_ignore_ascii_case(name.as_bytes()))
    };
    formula.contains(['[', '!']) || HOST_FUNCTIONS.into_iter().any(has_call)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportWarning {
    /// Excel would remove the formula, so its cell has only the value.
    RefusedFormula {
        at: CellKey,
        formula: String,
        reason: String,
    },
    /// The formula reads live data from outside, such as `RTD`. A file must not start that where it
    /// is opened, so the cell has the formula's text.
    LiveData { at: CellKey },
}

pub struct SheetExport {
    sheet: SheetHandle,
    options: SheetOptions,
    next_row: usize,
    /// How many of the replaced cells are written.
    replaced_count: usize,
    /// The columns with cells from [`Self::next_row`] on.
    columns: Vec<usize>,
    spelling: FileSpelling,
    always_calculated: FxHashSet<CellKey>,
    warnings: Vec<ExportWarning>,
    cell_count: usize,
    values_revision: u64,
}

impl std::fmt::Debug for SheetExport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SheetExport")
            .field("sheet", &self.sheet)
            .field("next_row", &self.next_row)
            .finish_non_exhaustive()
    }
}

/// A cell of the sheet and where it was found.
struct Place<'a> {
    store: &'a CellStore,
    data: &'a SheetData,
    at: CellKey,
    cell: StyledCell,
}

/// A formula and where the file has it.
struct CellFormula<'a> {
    position: CellPos,
    style: u32,
    source: &'a str,
}

/// A formula of a cell as the file gets it.
enum Spelled {
    Formula {
        text: String,
        is_dynamic: bool,
    },
    /// Only the value is written.
    Value,
    Text(String),
}

impl SheetExport {
    pub fn new(store: &mut CellStore, sheet: u32, options: SheetOptions) -> Self {
        let always = store.always_calculated_cells();
        let (cells, _) = always.as_chunks::<3>();
        let on_sheet = cells.iter().filter(|cell| cell[0] == sheet);
        let handle = SheetHandle::from_raw(sheet);
        let column_count = store
            .sheets
            .get(handle.index())
            .map_or(0, |data| data.cells.n_cols());
        let tables = store.bindings.tables.iter();
        let table_names: Vec<_> = tables.map(|(_, table)| table.name.clone()).collect();

        Self {
            sheet: handle,
            options,
            next_row: 0,
            replaced_count: 0,
            columns: (0..column_count).collect(),
            spelling: FileSpelling::new(&table_names),
            always_calculated: on_sheet.map(|cell| (cell[1], cell[2])).collect(),
            warnings: Vec::new(),
            cell_count: 0,
            values_revision: values_revision(),
        }
    }

    /// Whether every cell still has the value it had at the start. If not, the rows so far and the
    /// next ones belong to two states of the workbook.
    #[must_use]
    pub fn is_current(&self) -> bool {
        self.values_revision == values_revision()
    }

    /// How many cells of the store are written so far, without those that a spill fills.
    #[must_use]
    pub const fn cell_count(&self) -> usize {
        self.cell_count
    }

    #[must_use]
    pub fn take_warnings(&mut self) -> Vec<ExportWarning> {
        std::mem::take(&mut self.warnings)
    }

    /// Writes up to `row_count` more rows that have cells. False after the last one. The store
    /// must not change between two calls.
    pub fn rows<W: Write>(
        &mut self,
        store: &CellStore,
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
        row_count: usize,
    ) -> sheetwrite_xlsx::Result<bool> {
        let Some(data) = store.sheets.get(self.sheet.index()) else {
            return Ok(false);
        };

        let mut columns: Vec<(usize, Peekable<_>)> = self
            .columns
            .iter()
            .map(|&column| {
                let cells = data.cells.used_cells(column, self.next_row..usize::MAX);
                (column, cells.peekable())
            })
            .collect();
        for _ in 0..row_count {
            let next_rows = columns.iter_mut().filter_map(|(_, cells)| cells.peek());
            let in_store = next_rows.map(|&(row, _)| row).min();
            let replaced = self.options.replaced.get(self.replaced_count);
            let in_list = replaced.map(|cell| usize_from_u32(cell.at.0));
            let Some(row) = in_store.into_iter().chain(in_list).min() else {
                self.columns.clear();
                return self.end(data, writer);
            };

            let in_row = columns.iter_mut().filter_map(|(column, cells)| {
                let (_, cell) = cells.next_if(|&(at_row, _)| at_row == row)?;
                Some(((u32_from_usize(row), u32_from_usize(*column)), cell))
            });
            for (at, cell) in in_row {
                self.write_replaced(writer, |next| next < at)?;
                let place = Place {
                    store,
                    data,
                    at,
                    cell,
                };
                self.write_cell(&place, writer, host)?;
            }
            self.write_replaced(writer, |next| usize_from_u32(next.0) == row)?;
            self.next_row = row + 1;
        }

        columns.retain_mut(|(_, cells)| cells.peek().is_some());
        self.columns = columns.into_iter().map(|(column, _)| column).collect();
        if self.columns.is_empty() && self.replaced_count >= self.options.replaced.len() {
            return self.end(data, writer);
        }
        Ok(true)
    }

    /// Fails if the store has more cells than the file, which nobody would notice in the file.
    fn end<W: Write>(
        &self,
        data: &SheetData,
        writer: &SheetWriter<W>,
    ) -> sheetwrite_xlsx::Result<bool> {
        let stored = data.cells.persisted_count();
        if stored == self.cell_count {
            Ok(false)
        } else {
            Err(writer.lost_cells(self.cell_count, stored))
        }
    }

    /// Writes the next replaced cells, those that the store has nothing for, while `is_due`.
    fn write_replaced<W: Write>(
        &mut self,
        writer: &mut SheetWriter<W>,
        is_due: impl Fn(CellKey) -> bool,
    ) -> sheetwrite_xlsx::Result<()> {
        while let Some(cell) = self.options.replaced.get(self.replaced_count) {
            if !is_due(cell.at) {
                break;
            }

            self.replaced_count += 1;
            if let Some(position) = position(cell.at) {
                let value = cell
                    .value
                    .as_ref()
                    .map_or(WrittenValue::Blank, written_value);
                write_value(writer, (position, cell.format), value)?;
            }
        }

        Ok(())
    }

    fn write_cell<W: Write>(
        &mut self,
        place: &Place<'_>,
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
    ) -> sheetwrite_xlsx::Result<()> {
        let Place {
            store,
            data,
            at,
            cell,
        } = *place;
        let Some(position) = position(at) else {
            return Ok(());
        };

        let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
        let index = data.cells.index(row, column);
        let source_kind = data.cells.source_kind_at(index);
        if source_kind != KIND_EMPTY || data.cells.style_at(index) != 0 {
            self.cell_count += 1;
        }

        let next_replaced = self.options.replaced.get(self.replaced_count);
        let replaced = next_replaced.filter(|next| next.at == at);
        let format = self.options.formats.get(&(at.1, cell.style)).copied();
        let style = replaced.map(|next| next.format).or(format).unwrap_or(0);

        if let Some(next) = replaced {
            self.replaced_count += 1;
            if let Some(value) = &next.value {
                return write_value(writer, (position, style), written_value(value));
            }
        }

        let source = if source_kind == KIND_FORMULA {
            store.formula_source(self.sheet.raw(), row, column)
        } else {
            None
        };
        let Some(formula) = source else {
            // A pivot table without output says why in its first cell. Excel has no such error, and
            // the cell itself is blank.
            let is_of_pivot = source_kind == KIND_EMPTY
                && error_of(cell).is_some()
                && data.spill.owner(at).is_none();
            if is_of_pivot {
                return write_value(writer, (position, style), WrittenValue::Blank);
            }

            let is_filled = source_kind == KIND_EMPTY && cell.kind != KIND_EMPTY;
            return write_value(
                writer,
                (position, style),
                typed_value(store, cell, is_filled),
            );
        };

        let written = CellFormula {
            position,
            style,
            source: &formula,
        };
        self.write_formula(place, writer, host, &written)
    }

    fn write_formula<W: Write>(
        &mut self,
        place: &Place<'_>,
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
        formula: &CellFormula<'_>,
    ) -> sheetwrite_xlsx::Result<()> {
        let Place {
            store,
            data,
            at,
            cell,
        } = *place;
        let CellFormula {
            position,
            style,
            source,
        } = *formula;
        let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
        let (kind, payload) = data.resolved_cell(row, column, &store.formula_slots);
        let shown = StyledCell {
            kind,
            payload,
            style: cell.style,
        };
        let (text, is_dynamic) = match self.spell(store, host, at, source) {
            Spelled::Formula { text, is_dynamic } => (text, is_dynamic),
            Spelled::Value => {
                return write_value(writer, (position, style), typed_value(store, shown, true))
            }
            Spelled::Text(text) => {
                return write_value(writer, (position, style), WrittenValue::TypedText(&text))
            }
        };

        let installed = data.spill.installed(at);
        let blocked = data.spill.attempt(at).filter(|_| installed.is_none());
        let end = installed.map_or(at, |range| (range.row_end, range.col_end));
        let area = Area::new(position, self::position(end).unwrap_or(position));

        let mut written = WrittenCell::new(position, result_value(store, shown));
        written.style = style;
        written.formula = Some(if is_dynamic || installed.is_some() {
            WrittenFormula::Spilling { area, text: &text }
        } else {
            WrittenFormula::Normal(&text)
        });
        written.is_always_calculated = self.always_calculated.contains(&at);
        written.error_reason = match error_of(shown) {
            Some(FormulaError::Spill) => blocked.map(|range| self.obstacle(store, data, range)),
            Some(FormulaError::Calc) => {
                let cell = [self.sheet.raw(), at.0, at.1];
                let reason = store.calc_error_sub_type(&cell, source);
                (reason > 0).then(|| ErrorReason::Calculation(u32::from(reason)))
            }
            _ => None,
        };
        writer.write_cell(&written)
    }

    fn spell(
        &mut self,
        store: &CellStore,
        host: &mut impl HostSpelling,
        at: CellKey,
        formula: &str,
    ) -> Spelled {
        if reads_live_data(formula) {
            self.warnings.push(ExportWarning::LiveData { at });
            return Spelled::Text(formula.to_owned());
        }

        if let Some(fault) = check_formula_syntax(formula) {
            self.warnings.push(ExportWarning::RefusedFormula {
                at,
                formula: formula.to_owned(),
                reason: fault.message(),
            });
            return Spelled::Value;
        }

        let has_brackets = formula.contains('[');
        let mut tables = store.bindings.tables.iter().map(|(_, table)| table);
        let holder = tables.find(|table| {
            has_brackets
                && table.sheet == self.sheet
                && (table.row_start..=table.row_end).contains(&at.0)
                && (table.col_start..=table.col_end).contains(&at.1)
        });
        let spelled = self
            .spelling
            .spell(formula, holder.map(|table| table.name.as_str()));
        let by_host = may_need_host(&spelled.text)
            .then(|| host.spell(&spelled.text))
            .flatten();
        Spelled::Formula {
            text: by_host.unwrap_or(spelled.text),
            is_dynamic: spelled.is_dynamic,
        }
    }

    fn obstacle(&self, store: &CellStore, data: &SheetData, range: SpillRange) -> ErrorReason {
        let is_past_edge = usize_from_u32(range.row_end) >= data.cells.row_count()
            || usize_from_u32(range.col_end) >= data.cells.n_cols();
        let area = position(range.anchor)
            .zip(position((range.row_end, range.col_end)))
            .map(|(first, last)| Area::new(first, last));
        let mut merged = self.options.merged.iter();
        let by = if is_past_edge {
            SpillObstacle::SheetEdge
        } else if store.spill_meets_table(self.sheet, range) {
            SpillObstacle::Table
        } else if area.is_some_and(|needed| merged.any(|other| other.intersects(needed))) {
            SpillObstacle::MergedCells
        } else {
            SpillObstacle::Cells
        };

        ErrorReason::BlockedSpill {
            by,
            rows: range.row_end - range.anchor.0 + 1,
            columns: range.col_end - range.anchor.1 + 1,
        }
    }
}

/// Writes a cell without a formula.
fn write_value<W: Write>(
    writer: &mut SheetWriter<W>,
    (position, format): (CellPos, u32),
    value: WrittenValue<'_>,
) -> sheetwrite_xlsx::Result<()> {
    let mut written = WrittenCell::new(position, value);
    written.style = format;
    writer.write_cell(&written)
}

#[must_use]
pub fn written_value(value: &ReplacedValue) -> WrittenValue<'_> {
    match value {
        ReplacedValue::Blank => WrittenValue::Blank,
        ReplacedValue::Number(number) => WrittenValue::Number(*number),
        ReplacedValue::Bool(is_true) => WrittenValue::Bool(*is_true),
        ReplacedValue::Error(error) => WrittenValue::Error(*error),
        ReplacedValue::Text(text) => WrittenValue::TypedText(text),
    }
}

fn position((row, column): CellKey) -> Option<CellPos> {
    Some(CellPos {
        row: Row::new(row)?,
        col: Col::new(column)?,
    })
}

/// Whether a cell shows the error only until its value is there.
const fn is_on_its_way(error: FormulaError) -> bool {
    matches!(
        error,
        FormulaError::GettingData | FormulaError::Loading | FormulaError::Busy
    )
}

fn error_of(cell: StyledCell) -> Option<FormulaError> {
    (cell.kind == KIND_ERROR).then(|| FormulaError::from_calculated_or_value_error(cell.payload))
}

fn text_of(store: &CellStore, cell: StyledCell) -> &str {
    store
        .strings
        .get(payload_str_id(cell.payload))
        .unwrap_or_default()
}

/// The value of a cell without a formula. `is_result` is true when a formula put it there.
fn typed_value(store: &CellStore, cell: StyledCell, is_result: bool) -> WrittenValue<'_> {
    match error_of(cell) {
        // Excel saves its own `#GETTING_DATA` so, because a file can't hold it.
        Some(error) if is_on_its_way(error) => WrittenValue::Error(FormulaError::Na),
        Some(error) => WrittenValue::Error(error),
        None if cell.kind == KIND_STRING && !is_result => {
            WrittenValue::TypedText(text_of(store, cell))
        }
        None => result_value(store, cell),
    }
}

/// The result that a formula shows. One that is still on its way is left out, and Excel calculates
/// it.
fn result_value(store: &CellStore, cell: StyledCell) -> WrittenValue<'_> {
    match cell.kind {
        KIND_NUMBER => WrittenValue::Number(payload_num(cell.payload)),
        KIND_BOOL => WrittenValue::Bool(payload_num(cell.payload) != 0.0),
        KIND_STRING => WrittenValue::ResultText(text_of(store, cell)),
        KIND_ERROR => {
            let error = FormulaError::from_calculated_or_value_error(cell.payload);
            if is_on_its_way(error) {
                WrittenValue::Blank
            } else {
                WrittenValue::Error(error)
            }
        }
        _ => WrittenValue::Blank,
    }
}
