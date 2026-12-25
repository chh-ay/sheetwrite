//! The cells of a sheet into an XLSX file, a few rows at a time, so that a page can react between
//! two calls.

mod taken_cells;
mod workbook_cells;

use std::io::Write;

use rustc_hash::FxHashMap;
use sheetwrite_base::{Area, CellError, CellPos, Col, Row};
use sheetwrite_document::{FileProblems, Loss, ProblemCode};
use sheetwrite_xlsx::{ErrorReason, SpillObstacle, WrittenFormula};

pub use self::workbook_cells::WorkbookCells;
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

use self::taken_cells::{Blocked, Content, Spilling, TakenCell, TakenCells};
use self::workbook_cells::WorkbookFacts;
use super::more_formulas;
use crate::cells::{payload_num, payload_str_id, StyledCell};
use crate::formula_tokens::check_formula_syntax;
use crate::formula_xlsx::{reads_live_data, FormulaPlace};
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{CellKey, FormulaError, KIND_BOOL, KIND_ERROR, KIND_NUMBER, KIND_STRING};

/// A column and one of the store's styles in it.
pub type ColumnStyle = (u32, u32);

/// What the store doesn't know about a sheet.
#[derive(Clone, Debug, Default)]
pub struct SheetOptions {
    /// The place in the file's list of formats for each of [`WorkbookCells::column_styles`].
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

fn more_loading(count: u32) -> String {
    match count {
        1 => "1 more cell was still loading.".to_owned(),
        _ => format!("{count} more cells were still loading."),
    }
}

const GETTING_DATA: Loss<'static> = (
    ProblemCode::GettingData,
    "A cell was still loading. It was saved as #N/A.",
);
const LIVE_DATA: Loss<'static> = (
    ProblemCode::LiveDataFormula,
    "A formula that loads live data was saved as text, so that the file doesn't load data by itself \
     when it's opened.",
);

/// Writes the cells of a sheet.
pub struct SheetExport {
    sheet: SheetHandle,
    options: SheetOptions,
    /// How many of the replaced cells are written.
    replaced_count: usize,
    problems: FileProblems,
    cell_count: usize,
    row: Vec<(u32, TakenCell)>,
}

impl std::fmt::Debug for SheetExport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SheetExport")
            .field("sheet", &self.sheet)
            .field("cell_count", &self.cell_count)
            .finish_non_exhaustive()
    }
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

/// Where the cells of a row come from.
#[derive(Clone, Copy)]
struct RowSource<'a> {
    store: &'a CellStore,
    cells: &'a TakenCells,
    facts: &'a WorkbookFacts,
}

impl SheetExport {
    #[must_use]
    pub fn new(sheet: u32, options: SheetOptions) -> Self {
        Self {
            sheet: SheetHandle::from_raw(sheet),
            options,
            replaced_count: 0,
            problems: FileProblems::default(),
            cell_count: 0,
            row: Vec::new(),
        }
    }

    /// How many cells of the store are written so far, without those that a spill fills.
    #[must_use]
    pub const fn cell_count(&self) -> usize {
        self.cell_count
    }

    /// What the file couldn't take as it was. The places are on this sheet and don't name it.
    #[must_use]
    pub fn into_problems(self) -> FileProblems {
        self.problems
    }

    /// Writes up to `row_count` more rows that have cells. False after the last one. `store` has the
    /// texts, and the cells that `cells` hasn't taken yet.
    pub fn rows<W: Write>(
        &mut self,
        (cells, store): (&mut WorkbookCells, &CellStore),
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
        row_count: usize,
    ) -> sheetwrite_xlsx::Result<bool> {
        let sheet = self.sheet.raw();
        for _ in 0..row_count {
            let in_store = cells.next_row(sheet)?;
            let replaced = self.options.replaced.get(self.replaced_count);
            let in_list = replaced.map(|cell| cell.at.0);
            let Some(row) = in_store.into_iter().chain(in_list).min() else {
                return self.end(cells, writer);
            };

            if in_store == Some(row) {
                self.write_row((cells, store), row, writer, host)?;
            }
            self.write_replaced(writer, |next| next.0 == row)?;
        }

        let has_more =
            cells.next_row(sheet)?.is_some() || self.replaced_count < self.options.replaced.len();
        if has_more {
            Ok(true)
        } else {
            self.end(cells, writer)
        }
    }

    /// Writes the cells that the store has in `row`, and the replaced ones before each.
    fn write_row<W: Write>(
        &mut self,
        (cells, store): (&mut WorkbookCells, &CellStore),
        row: u32,
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
    ) -> sheetwrite_xlsx::Result<()> {
        let mut in_row = std::mem::take(&mut self.row);
        if let Some(source) = cells.give_row(store, (self.sheet.raw(), row), &mut in_row)? {
            for &(column, cell) in &in_row {
                let at = (row, column);
                self.write_replaced(writer, |next| next < at)?;
                self.write_cell(source, (at, cell), writer, host)?;
            }
        }

        in_row.clear();
        self.row = in_row;
        Ok(())
    }

    /// Fails if the store has more cells than the file, which nobody would notice in the file.
    fn end<W: Write>(
        &self,
        cells: &mut WorkbookCells,
        writer: &SheetWriter<W>,
    ) -> sheetwrite_xlsx::Result<bool> {
        let stored = cells.stored(self.sheet.raw());
        if stored != self.cell_count {
            return Err(writer.lost_cells(self.cell_count, stored));
        }

        cells.finish_sheet(self.sheet.raw());
        Ok(false)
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
        source: RowSource<'_>,
        (at, cell): (CellKey, TakenCell),
        writer: &mut SheetWriter<W>,
        host: &mut impl HostSpelling,
    ) -> sheetwrite_xlsx::Result<()> {
        let Some(position) = position(at) else {
            return Ok(());
        };
        if cell.is_own {
            self.cell_count += 1;
        }

        let next_replaced = self.options.replaced.get(self.replaced_count);
        let replaced = next_replaced.filter(|next| next.at == at);
        let format = self.options.formats.get(&(at.1, cell.shown.style)).copied();
        let style = replaced.map(|next| next.format).or(format).unwrap_or(0);

        if let Some(next) = replaced {
            self.replaced_count += 1;
            if let Some(value) = &next.value {
                return write_value(writer, (position, style), written_value(value));
            }
        }

        let value = match cell.content {
            Content::Blank => WrittenValue::Blank,
            Content::Typed => {
                if error_of(cell.shown).is_some_and(is_on_its_way) {
                    self.problems
                        .report_own(GETTING_DATA, more_loading, Some(position));
                }
                typed_value(source.store, cell.shown, false)
            }
            Content::Filled => typed_value(source.store, cell.shown, true),
            Content::Formula(place) => {
                let (text, spilling) = source.cells.formula(place);
                let spelled = self.spell(source.facts, host, (at, &spilling), text);
                return self.write_formula(
                    source,
                    (at, position, style),
                    (cell.shown, spilling, &spelled),
                    writer,
                );
            }
        };

        let mut written = WrittenCell::new(position, value);
        written.style = style;
        written.hides_outer_format = cell.shown.style != 0;
        writer.write_cell(&written)
    }

    fn write_formula<W: Write>(
        &self,
        source: RowSource<'_>,
        (at, position, style): (CellKey, CellPos, u32),
        (shown, spilling, spelled): (StyledCell, Spilling, &Spelled),
        writer: &mut SheetWriter<W>,
    ) -> sheetwrite_xlsx::Result<()> {
        let store = source.store;
        let (text, is_dynamic) = match spelled {
            Spelled::Formula { text, is_dynamic } => (text, *is_dynamic),
            Spelled::Value => {
                return write_value(writer, (position, style), typed_value(store, shown, true))
            }
            Spelled::Text(text) => {
                return write_value(writer, (position, style), WrittenValue::TypedText(text))
            }
        };

        let installed = spilling.installed;
        let end = installed.map_or(at, |range| (range.row_end, range.col_end));
        let area = Area::new(position, self::position(end).unwrap_or(position));

        let mut written = WrittenCell::new(position, result_value(store, shown));
        written.style = style;
        written.formula = Some(if is_dynamic {
            WrittenFormula::Spilling { area, text }
        } else {
            WrittenFormula::Normal(text)
        });
        written.is_always_calculated = source.facts.is_always_calculated(self.sheet.raw(), at);
        let calculation_error = u32::from(spilling.calculation_error);
        let blocked = spilling.blocked;
        written.error_reason = blocked
            .map(|Blocked { needed, by }| self.obstacle(needed, by))
            .or_else(|| {
                (calculation_error > 0).then_some(ErrorReason::Calculation(calculation_error))
            });
        writer.write_cell(&written)
    }

    fn spell(
        &mut self,
        facts: &WorkbookFacts,
        host: &mut impl HostSpelling,
        (at, spilling): (CellKey, &Spilling),
        formula: &str,
    ) -> Spelled {
        if reads_live_data(formula) {
            self.problems
                .report_own(LIVE_DATA, more_formulas, position(at));
            return Spelled::Text(formula.to_owned());
        }

        if let Some(fault) = check_formula_syntax(formula) {
            let message = format!(
                "Excel can't read {formula}, so only its value was saved: {}",
                fault.message()
            );
            let loss = (ProblemCode::RefusedFormula, message.as_str());
            self.problems.report_own(loss, more_formulas, position(at));
            return Spelled::Value;
        }

        let holder = formula
            .contains('[')
            .then(|| facts.table_at(self.sheet, at))
            .flatten();
        let place = FormulaPlace {
            sheet: self.sheet,
            table: holder,
            fills_area: spilling.needs_area(),
        };
        let spelled = facts.spelling.spell(formula, &place);
        let by_host = may_need_host(&spelled.text)
            .then(|| host.spell(&spelled.text))
            .flatten();
        Spelled::Formula {
            text: by_host.unwrap_or(spelled.text),
            is_dynamic: spelled.is_dynamic,
        }
    }

    /// `known` is what is in the way if it isn't a cell.
    fn obstacle(&self, range: SpillRange, known: Option<SpillObstacle>) -> ErrorReason {
        let area = position(range.anchor)
            .zip(position((range.row_end, range.col_end)))
            .map(|(first, last)| Area::new(first, last));
        let mut merged = self.options.merged.iter();
        let by = known.unwrap_or_else(|| {
            if area.is_some_and(|needed| merged.any(|other| other.intersects(needed))) {
                SpillObstacle::MergedCells
            } else {
                SpillObstacle::Cells
            }
        });

        ErrorReason::BlockedSpill {
            by,
            rows: range.row_end - range.anchor.0 + 1,
            columns: range.col_end - range.anchor.1 + 1,
        }
    }
}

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

pub(super) fn position((row, column): CellKey) -> Option<CellPos> {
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
