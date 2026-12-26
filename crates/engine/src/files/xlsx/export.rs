//! The cells of a sheet into an XLSX file, a few rows at a time, so that a page can react between
//! two calls.

mod taken_cells;
mod workbook_cells;

use std::io::Write;

use rustc_hash::FxHashMap;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;
use sheetwrite_base::value::CellError;
use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::problem::Loss;
use sheetwrite_document::problem::ProblemCode;
use sheetwrite_xlsx::sheet::ErrorReason;
use sheetwrite_xlsx::sheet::SpillObstacle;
use sheetwrite_xlsx::sheet::WrittenFormula;

pub use self::workbook_cells::WorkbookCells;
pub use sheetwrite_xlsx::error::Error;
pub use sheetwrite_xlsx::error::ErrorKind;
pub use sheetwrite_xlsx::error::Excess;
pub use sheetwrite_xlsx::error::Limits;
pub use sheetwrite_xlsx::formats::NewFormats;
pub use sheetwrite_xlsx::sheet::RowHeight;
pub use sheetwrite_xlsx::sheet::RowSettings;
pub use sheetwrite_xlsx::sheet::WrittenCell;
pub use sheetwrite_xlsx::sheet::WrittenValue;
pub use sheetwrite_xlsx::workbook::ExtraPart;
pub use sheetwrite_xlsx::workbook::NewRelationship;
pub use sheetwrite_xlsx::workbook::NewSheet;
pub use sheetwrite_xlsx::workbook::NewWorkbook;
pub use sheetwrite_xlsx::workbook::SheetPieces;
pub use sheetwrite_xlsx::workbook::SheetWriter;
pub use sheetwrite_xlsx::workbook::Visibility;
pub use sheetwrite_xlsx::workbook::WorkbookPieces;
pub use sheetwrite_xlsx::workbook::WorkbookWriter;
pub use sheetwrite_xlsx::DeflatedBytes;
pub use sheetwrite_xlsx::Relationship;
pub use sheetwrite_xlsx::Target;

use self::taken_cells::{Blocked, Content, Spilling, TakenCell, TakenCells};
use self::workbook_cells::WorkbookFacts;
use super::more_formulas;
use crate::formula::excel_spelling::reads_live_data;
use crate::formula::excel_spelling::FormulaPlace;
use crate::formula_help::check_formula_syntax;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::payload_str_id;
use crate::sheet::cells::StyledCell;
use crate::sheet::sheet_handle::SheetHandle;
use crate::sheet::spill::SpillRange;
use crate::store::CellStore;
use crate::value::types::CellKey;
use crate::value::types::FormulaError;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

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

    /// Writes rows of the sheet to `writer`. `store` has the texts, and the cells that weren't taken
    /// yet.
    pub const fn rows<'e, W, H>(
        &'e mut self,
        store: &'e CellStore,
        writer: &'e mut SheetWriter<W>,
        host: &'e mut H,
    ) -> RowsExport<'e, W, H> {
        RowsExport {
            export: self,
            store,
            writer,
            host,
        }
    }

    /// The next replaced cell, one that the store has nothing for, if it is due.
    fn next_replaced(&mut self, is_due: impl Fn(CellKey) -> bool) -> Option<&ReplacedCell> {
        let next = self.options.replaced.get(self.replaced_count)?;
        if !is_due(next.at) {
            return None;
        }

        self.replaced_count += 1;
        Some(next)
    }

    fn error_reason(&self, spilling: &Spilling) -> Option<ErrorReason> {
        let calculation_error = u32::from(spilling.calculation_error);
        match &spilling.blocked {
            Some(Blocked { needed, by }) => Some(self.obstacle(*needed, *by)),
            None => (calculation_error > 0).then_some(ErrorReason::Calculation(calculation_error)),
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

/// A sheet's cells on their way from the store to a file.
pub struct RowsExport<'e, W, H> {
    export: &'e mut SheetExport,
    store: &'e CellStore,
    writer: &'e mut SheetWriter<W>,
    host: &'e mut H,
}

impl<W, H> std::fmt::Debug for RowsExport<'_, W, H> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RowsExport")
            .field("export", &self.export)
            .finish_non_exhaustive()
    }
}

impl<W: Write, H: HostSpelling> RowsExport<'_, W, H> {
    /// Writes up to `count` more rows that have cells. False after the last one.
    pub fn write(
        &mut self,
        cells: &mut WorkbookCells,
        count: usize,
    ) -> sheetwrite_xlsx::error::Result<bool> {
        let sheet = self.export.sheet.raw();
        for _ in 0..count {
            let in_store = cells.next_row(sheet)?;
            let options = &self.export.options;
            let replaced = options.replaced.get(self.export.replaced_count);
            let in_list = replaced.map(|cell| cell.at.0);
            let Some(row) = in_store.into_iter().chain(in_list).min() else {
                return self.end(cells);
            };

            if in_store == Some(row) {
                self.write_row(cells, row)?;
            }
            self.write_replaced(|next| next.0 == row)?;
        }

        let has_replaced = self.export.replaced_count < self.export.options.replaced.len();
        if has_replaced || cells.next_row(sheet)?.is_some() {
            Ok(true)
        } else {
            self.end(cells)
        }
    }

    /// Writes the cells that the store has in `row`, and the replaced ones before each.
    fn write_row(
        &mut self,
        cells: &mut WorkbookCells,
        row: u32,
    ) -> sheetwrite_xlsx::error::Result<()> {
        let mut in_row = std::mem::take(&mut self.export.row);
        let key = (self.export.sheet.raw(), row);
        if let Some(source) = cells.give_row(self.store, key, &mut in_row)? {
            for &(column, cell) in &in_row {
                let at = (row, column);
                self.write_replaced(|next| next < at)?;
                self.write_cell(source, at, cell)?;
            }
        }

        in_row.clear();
        self.export.row = in_row;
        Ok(())
    }

    /// Fails if the store has more cells than the file, which nobody would notice in the file.
    fn end(&self, cells: &mut WorkbookCells) -> sheetwrite_xlsx::error::Result<bool> {
        let sheet = self.export.sheet.raw();
        let stored = cells.stored(sheet);
        if stored != self.export.cell_count {
            return Err(self.writer.lost_cells(self.export.cell_count, stored));
        }

        cells.finish_sheet(sheet);
        Ok(false)
    }

    fn write_replaced(
        &mut self,
        is_due: impl Fn(CellKey) -> bool,
    ) -> sheetwrite_xlsx::error::Result<()> {
        while let Some(cell) = self.export.next_replaced(&is_due) {
            if let Some(position) = position(cell.at) {
                let value = cell.value.as_ref();
                let shown = value.map_or(WrittenValue::Blank, written_value);
                let mut written = WrittenCell::new(position, shown);
                written.style = cell.format;
                self.writer.write_cell(&written)?;
            }
        }

        Ok(())
    }

    fn write_cell(
        &mut self,
        source: RowSource<'_>,
        at: CellKey,
        cell: TakenCell,
    ) -> sheetwrite_xlsx::error::Result<()> {
        let Some(position) = position(at) else {
            return Ok(());
        };
        if cell.is_own {
            self.export.cell_count += 1;
        }

        let TakenCell { shown, content, .. } = cell;
        let mut written = WrittenCell::new(position, WrittenValue::Blank);
        let formats = &self.export.options.formats;
        let format = formats.get(&(at.1, shown.style)).copied();
        written.style = format.ok_or_else(|| self.writer.missing_format(position))?;
        written.hides_outer_format = shown.style != 0;

        if let Some(next) = self.export.next_replaced(|next| next == at) {
            if let Some(value) = &next.value {
                let mut own = WrittenCell::new(position, written_value(value));
                own.style = next.format;
                return self.writer.write_cell(&own);
            }

            written.style = next.format;
        }

        let spelled;
        written.value = match content {
            Content::Blank => WrittenValue::Blank,
            Content::Typed => {
                if error_of(shown).is_some_and(is_on_its_way) {
                    let problems = &mut self.export.problems;
                    problems.report_own(GETTING_DATA, more_loading, Some(position));
                }
                typed_value(self.store, shown, false)
            }
            Content::Filled => typed_value(self.store, shown, true),
            Content::Formula(place) => {
                let (text, spilling) = source.cells.formula(place);
                spelled = self.spell(source.facts, at, spilling.needs_area(), text);
                match &spelled {
                    Spelled::Value => typed_value(self.store, shown, true),
                    Spelled::Text(own_text) => WrittenValue::TypedText(own_text),
                    Spelled::Formula { text, is_dynamic } => {
                        let filled = is_dynamic.then(|| filled_area(position, &spilling));
                        written.formula = Some(match filled {
                            Some(area) => WrittenFormula::Spilling { area, text },
                            None => WrittenFormula::Normal(text),
                        });
                        let sheet = self.export.sheet.raw();
                        written.is_always_calculated = source.facts.is_always_calculated(sheet, at);
                        written.error_reason = self.export.error_reason(&spilling);
                        result_value(self.store, shown)
                    }
                }
            }
        };
        self.writer.write_cell(&written)
    }

    fn spell(
        &mut self,
        facts: &WorkbookFacts,
        at: CellKey,
        fills_area: bool,
        formula: &str,
    ) -> Spelled {
        let problems = &mut self.export.problems;
        if reads_live_data(formula) {
            problems.report_own(LIVE_DATA, more_formulas, position(at));
            return Spelled::Text(formula.to_owned());
        }

        if let Some(fault) = check_formula_syntax(formula) {
            let message = format!(
                "Excel can't read {formula}, so only its value was saved: {}",
                fault.message()
            );
            let loss = (ProblemCode::RefusedFormula, message.as_str());
            problems.report_own(loss, more_formulas, position(at));
            return Spelled::Value;
        }

        let sheet = self.export.sheet;
        let table = formula
            .contains('[')
            .then(|| facts.table_at(sheet, at))
            .flatten();
        let place = FormulaPlace {
            sheet,
            table,
            fills_area,
        };
        let spelled = facts.spelling.spell(formula, &place);
        let by_host = may_need_host(&spelled.text)
            .then(|| self.host.spell(&spelled.text))
            .flatten();
        Spelled::Formula {
            text: by_host.unwrap_or(spelled.text),
            is_dynamic: spelled.is_dynamic,
        }
    }
}

fn filled_area(at: CellPos, spilling: &Spilling) -> Area {
    let filled = spilling.installed.as_ref();
    let last = filled.and_then(|range| position((range.row_end, range.col_end)));
    Area::new(at, last.unwrap_or(at))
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
