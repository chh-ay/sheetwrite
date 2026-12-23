use rustc_hash::FxHashSet;
use sheetwrite_base::{Area, CellError};
use sheetwrite_document::{BlockCell, BlockFormula};
use sheetwrite_xlsx::{Input, PlacedBlock, Problem, RowSettings, SheetReader, Table};

use super::date_shift::DateShift;
use super::formulas::{FormulaReader, SheetFormulas, SheetTable};
use super::hidden_rows::HiddenRows;
use super::linked_workbooks::LinkedWorkbooks;
use super::sheet_size::{SheetSize, PLACES_MAX};
use super::{cell_values, FoundCell, FoundValue, ImportError};
use crate::cells::{payload_num, payload_str_id, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadRefusal, PlacedCells, SavedResult, SheetLoad};
use crate::store::CellStore;
use crate::types::{CellKey, FormulaError, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_STRING};

pub(super) struct LoadedSheet {
    name: String,
    /// The style of a cell is the number of its format plus one, and 0 where the file sets nothing.
    load: SheetLoad<PlacedCells>,
    filled_cells_max: usize,
    formulas: SheetFormulas,
    /// What formulas and tables need, even where the cells are blank.
    room: SheetSize,
    last_set_column: Option<u32>,
    hidden: HiddenRows,
    rows: Vec<RowSettings>,
    markup: Vec<u8>,
    problems: Vec<Problem>,
    column_formats: ColumnFormats,
    /// Array formulas entered with Ctrl+Shift+Enter that fill several cells.
    old_arrays: Vec<CellKey>,
    /// The array formulas that fill several cells or were saved as `#SPILL!`.
    spills: Vec<(CellKey, SavedSpill)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SavedSpill {
    Filled,
    Blocked,
}

/// Each column with each cell format that its cells have.
#[derive(Default)]
struct ColumnFormats {
    found: FxHashSet<(u32, u32)>,
    cell_count: usize,
    /// Cells below each other mostly share their format, which saves the look-up.
    last: Option<(u32, u32)>,
}

impl ColumnFormats {
    fn add_plain_blank(&mut self, column: u32) {
        self.cell_count += 1;
        self.found.insert((column, 0));
    }

    fn add(&mut self, column: u32, format: u32, cell: &BlockCell<'_>) {
        if format == 0 && matches!(cell, BlockCell::Blank | BlockCell::NotLoaded) {
            return;
        }

        self.cell_count += 1;
        let added = Some((column, format));
        if self.last != added {
            self.last = added;
            self.found.extend(added);
        }
    }
}

impl std::fmt::Debug for LoadedSheet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LoadedSheet")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl LoadedSheet {
    pub(super) fn new(name: String, filled_cells_max: usize) -> Self {
        Self {
            name,
            load: SheetLoad::new(PLACES_MAX),
            filled_cells_max,
            formulas: SheetFormulas::default(),
            room: SheetSize::ONE_CELL,
            last_set_column: None,
            hidden: HiddenRows::default(),
            rows: Vec::new(),
            markup: Vec::new(),
            problems: Vec::new(),
            column_formats: ColumnFormats::default(),
            old_arrays: Vec::new(),
            spills: Vec::new(),
        }
    }

    /// Apart, or the browser's build puts the whole import into one function.
    #[inline(never)]
    pub(super) fn read_family(
        &mut self,
        reader: &mut SheetReader<'_, impl Input>,
        links: &LinkedWorkbooks,
        tables: &[SheetTable],
        dates: &DateShift,
    ) -> Result<(), ImportError> {
        loop {
            let mut formula_reader = FormulaReader {
                formulas: &mut self.formulas,
                links,
                tables,
            };
            let Some(placed) = reader.next_block(&mut formula_reader)? else {
                break;
            };
            let cells = self.convert(&placed, dates);
            if self.cell_count() > self.filled_cells_max {
                return Err(ImportError::TooManyFilledCells);
            }

            self.load
                .place(cells)
                .map_err(|refusal| ImportError::Sheet(self.name.clone(), refusal))?;
        }

        let set_columns = reader.columns().iter();
        self.last_set_column = set_columns.map(|run| run.columns.last()).max();
        let hidden_rows = reader.rows().iter().filter(|run| run.hides_cells());
        self.hidden.rows = hidden_rows
            .map(|run| [run.rows.first(), run.rows.last()])
            .collect();
        self.hidden.filtered_areas.extend(reader.filtered_area());
        self.rows = reader.rows().to_vec();
        self.markup = reader.take_markup();
        self.problems = reader.problems().to_vec();
        self.spills.sort_unstable_by_key(|(at, _)| *at);
        Ok(())
    }

    pub(super) fn problems(&self) -> &[Problem] {
        &self.problems
    }

    pub(super) fn old_arrays(&self) -> &[CellKey] {
        &self.old_arrays
    }

    /// The formulas that filled their cells although an earlier one, saved as `#SPILL!`, may want
    /// them too. Row by row is the order in which spills take cells without a mark.
    pub(super) fn spill_holders(&self) -> impl Iterator<Item = CellKey> + '_ {
        let spills = self.spills.iter();
        let after_blocked = spills.skip_while(|(_, saved)| *saved == SavedSpill::Filled);
        after_blocked
            .filter(|(_, saved)| *saved == SavedSpill::Filled)
            .map(|(at, _)| *at)
    }

    /// How many cells have a value, a formula or a format of their own.
    pub(super) const fn cell_count(&self) -> usize {
        self.column_formats.cell_count
    }

    pub(super) fn column_formats(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.column_formats.found.iter().copied()
    }

    pub(super) fn rows(&self) -> &[RowSettings] {
        &self.rows
    }

    pub(super) fn values_in(&self, area: Area) -> Vec<FoundCell> {
        let cells = self.load.values_in(area).into_iter();
        cells
            .map(|(at, cell)| FoundCell {
                at,
                // Each of them has a value, so none has the 0 of an unset cell.
                format: cell.style - 1,
                value: match cell.kind {
                    KIND_STRING => {
                        let text = self.load.text_of(payload_str_id(cell.payload));
                        FoundValue::Text(text.to_owned())
                    }
                    KIND_ERROR => {
                        let error = FormulaError::from_calculated_or_value_error(cell.payload);
                        FoundValue::Error(error.shown_text())
                    }
                    KIND_BOOL => FoundValue::Bool(payload_num(cell.payload) != 0.0),
                    _ => FoundValue::Number(payload_num(cell.payload)),
                },
            })
            .collect()
    }

    pub(super) fn has_formula_in(&self, area: Area) -> bool {
        self.keys(area).any(|at| self.formulas.has(at))
    }

    /// The cells of an area within the sheet.
    fn keys(&self, area: Area) -> impl Iterator<Item = CellKey> + use<> {
        let (first, last) = (area.first(), area.last());
        let size = self.size();
        let rows = first.row.index()..=last.row.index().min(u32_from_usize(size.rows));
        let columns = first.col.index()..=last.col.index().min(u32_from_usize(size.columns));
        rows.flat_map(move |row| columns.clone().map(move |column| (row, column)))
    }

    /// Takes the cells of an area out: values, formulas and formats. The sheet keeps its size.
    pub(super) fn clear(&mut self, area: Area) {
        self.load.clear(area);
        let mut has_removed = false;
        for at in self.keys(area) {
            has_removed |= self.formulas.remove(at);
        }

        if has_removed {
            let formulas = &self.formulas;
            self.old_arrays.retain(|at| !formulas.is_removed(*at));
            self.spills.retain(|(at, _)| !formulas.is_removed(*at));
        }
    }

    pub(super) fn take_markup(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.markup)
    }

    /// The last column with a width or format of its own.
    pub(super) const fn last_set_column(&self) -> Option<u32> {
        self.last_set_column
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn add_table(&mut self, table: &Table) {
        let last = table.area.last();
        self.room.reach(last.row.index(), last.col.index());
        if table.is_filtered {
            self.hidden.filtered_areas.push(table.area);
        }
    }

    pub(super) fn check_size(&self) -> Result<(), ImportError> {
        let size = self.size();
        if size.cells() > PLACES_MAX {
            let refusal = LoadRefusal::TooManyCells {
                rows_that_fit: PLACES_MAX.div_euclid(size.columns),
            };
            return Err(ImportError::Sheet(self.name.clone(), refusal));
        }

        Ok(())
    }

    fn convert(&mut self, placed: &PlacedBlock, dates: &DateShift) -> PlacedCells {
        let size = placed.block.size();
        let first = (placed.first.row.index(), placed.first.col.index());
        let mut cells = Vec::with_capacity(usize_from_u32(size.rows.get() * size.columns.get()));

        let contents = placed.block.content().into_iter();
        let columns = contents.flat_map(|content| content.columns());
        let formats = placed.block.styles().into_iter();
        let format_columns = formats.flat_map(|styles| styles.columns());
        for ((column, column_formats), column_index) in columns.zip(format_columns).zip(first.1..) {
            for ((cell, style), row) in column.zip(column_formats).zip(first.0..) {
                self.column_formats.add(column_index, *style, &cell);
                let loaded_style = loaded_style(*style, &cell);
                let shifted = shift(cell, *style, dates);
                let (kind, payload) = self.value(shifted, (row, column_index), *style, dates);
                cells.push(StyledCell {
                    kind,
                    payload,
                    style: loaded_style,
                });
            }
        }

        for at in &placed.plain_blanks {
            let (row, column) = (at.row.index() - first.0, at.col.index() - first.1);
            let index = usize_from_u32(column * size.rows.get() + row);
            cells[index].style = FIRST_FORMAT;
            self.column_formats.add_plain_blank(at.col.index());
        }

        PlacedCells {
            first_row: usize_from_u32(first.0),
            first_column: usize_from_u32(first.1),
            row_count: usize_from_u32(size.rows.get()),
            cells,
        }
    }

    fn value(
        &mut self,
        cell: BlockCell<'_>,
        at: CellKey,
        style: u32,
        dates: &DateShift,
    ) -> (u8, u64) {
        match cell {
            BlockCell::Formula(formula) => {
                self.add_formula(formula, at, style, dates);
                (KIND_EMPTY, 0)
            }
            BlockCell::Text(text) => (KIND_STRING, self.load.text(text)),
            BlockCell::Number(_)
            | BlockCell::Bool(_)
            | BlockCell::Error(_)
            | BlockCell::Blank
            | BlockCell::NotLoaded => plain(cell),
        }
    }

    fn add_formula(
        &mut self,
        formula: BlockFormula<'_>,
        at: CellKey,
        style: u32,
        dates: &DateShift,
    ) {
        let result = formula
            .saved()
            .filter(|value| !matches!(value, BlockCell::Blank));
        let saved = result.map(|value| {
            if let BlockCell::Text(text) = value {
                SavedResult::Text(text.to_owned())
            } else {
                plain(shift(value, style, dates)).into()
            }
        });
        self.formulas.save(at, style, saved);

        self.room.reach(at.0, at.1);
        if let Some(filled) = formula.held_spill() {
            let is_one_cell = filled.rows.get() == 1 && filled.columns.get() == 1;
            if !is_one_cell && self.formulas.is_old_array(at) {
                self.old_arrays.push(at);
            }

            if matches!(formula.saved(), Some(BlockCell::Error(CellError::Spill))) {
                self.spills.push((at, SavedSpill::Blocked));
            } else if !is_one_cell {
                self.spills.push((at, SavedSpill::Filled));
            } else {
                // One value has no cell to fight over.
            }

            let last_row = at.0 + filled.rows.get() - 1;
            self.room.reach(last_row, at.1 + filled.columns.get() - 1);
        }
    }

    pub(super) fn add_to(
        &self,
        store: &mut CellStore,
        index: usize,
    ) -> Result<SheetHandle, ImportError> {
        let size = self.size();
        let handle = store
            .add_sheet_for(size.columns, size.rows, Some(self.cell_count()))
            .map_err(ImportError::Store)?;
        if !store.set_sheet_name(handle.raw(), &format!("sheet-{}", index + 1), &self.name) {
            return Err(ImportError::Store(format!(
                "the name of the sheet \"{}\" is taken",
                self.name
            )));
        }

        Ok(handle)
    }

    /// Makes a sheet of the store large enough, if it isn't yet.
    pub(super) fn make_room(
        &self,
        store: &mut CellStore,
        sheet: SheetHandle,
    ) -> Result<(), ImportError> {
        let cells = &store.sheets[sheet].cells;
        let needed = self.size().covering(cells.row_count(), cells.n_cols());
        let has_room = store.resize_rows(sheet.raw(), needed.rows)
            && store.resize_columns(sheet.raw(), needed.columns);
        if !has_room {
            let refusal = LoadRefusal::OutOfMemory;
            return Err(ImportError::Sheet(self.name.clone(), refusal));
        }

        Ok(())
    }

    pub(super) fn size(&self) -> SheetSize {
        self.room.covering(self.load.rows(), self.load.columns())
    }

    pub(super) const fn formulas(&self) -> &SheetFormulas {
        &self.formulas
    }

    /// Everything but the formulas, which need the other sheets first.
    pub(super) fn into_parts(self) -> (SheetContent, SheetFormulas) {
        let content = SheetContent {
            load: self.load,
            hidden: self.hidden,
        };
        (content, self.formulas)
    }
}

pub(super) struct SheetContent {
    load: SheetLoad<PlacedCells>,
    hidden: HiddenRows,
}

impl SheetContent {
    /// `styles` has the store's style for each one of the load.
    pub(super) fn attach(
        self,
        store: &mut CellStore,
        sheet: SheetHandle,
        styles: &[u32],
    ) -> Result<(), LoadRefusal> {
        self.load.attach(store, sheet, styles)?;
        self.hidden.attach(store, sheet);
        Ok(())
    }
}

/// The style of a cell with format 0; see [`LoadedSheet::load`].
const FIRST_FORMAT: u32 = 1;

/// See [`LoadedSheet::load`].
const fn loaded_style(format: u32, cell: &BlockCell<'_>) -> u32 {
    if format == 0 && matches!(cell, BlockCell::Blank) {
        0
    } else {
        format + 1
    }
}

fn shift<'a>(value: BlockCell<'a>, format: u32, dates: &DateShift) -> BlockCell<'a> {
    if let BlockCell::Number(number) = value {
        BlockCell::Number(dates.apply(number, format))
    } else {
        value
    }
}

fn plain(value: BlockCell<'_>) -> (u8, u64) {
    match value {
        BlockCell::Number(number) => cell_values::number(number),
        BlockCell::Bool(is_true) => cell_values::boolean(is_true),
        BlockCell::Error(error) => cell_values::error(error),
        BlockCell::Blank | BlockCell::NotLoaded | BlockCell::Text(_) | BlockCell::Formula(_) => {
            (KIND_EMPTY, 0)
        }
    }
}
