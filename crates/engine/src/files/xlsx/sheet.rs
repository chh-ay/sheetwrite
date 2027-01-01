use sheetwrite_base::{Area, CellError};
use sheetwrite_document::{
    BlockCell, BlockFormula, Color, LineRuns, Problem, RowPatch, SheetSettings, SheetVisibility,
    TabChange,
};
use sheetwrite_xlsx::{FileTable, Input, PlacedBlock, RowSettings, SheetReader};

use super::date_shift::DateShift;
use super::formulas::{FormulaReader, SheetFormulas, SheetTable};
use super::hidden_rows::{filter_rows, take_filtered_rows};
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
    filtered_areas: Vec<Area>,
    filtered: LineRuns<RowPatch>,
    visibility: SheetVisibility,
    settings: SheetSettings,
    tab_color: Option<Color>,
    rows: Vec<RowSettings>,
    markup: Vec<u8>,
    problems: Vec<Problem>,
    /// Cells with a value, a formula or a format of their own.
    cell_count: usize,
    /// Array formulas entered with Ctrl+Shift+Enter that fill several cells.
    old_arrays: Vec<CellKey>,
    /// The array formulas that fill several cells, were saved as `#SPILL!` or have no result.
    spills: Vec<(CellKey, SavedSpill)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SavedSpill {
    Filled,
    Blocked,
    /// By a program that doesn't calculate, so the file doesn't say which cells it fills.
    NotCalculated,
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
    pub(super) fn new(name: String, visibility: SheetVisibility, filled_cells_max: usize) -> Self {
        Self {
            name,
            load: SheetLoad::new(PLACES_MAX),
            filled_cells_max,
            formulas: SheetFormulas::default(),
            room: SheetSize::ONE_CELL,
            last_set_column: None,
            filtered_areas: Vec::new(),
            filtered: LineRuns::default(),
            visibility,
            settings: SheetSettings::default(),
            tab_color: None,
            rows: Vec::new(),
            markup: Vec::new(),
            problems: Vec::new(),
            cell_count: 0,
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

        self.last_set_column = reader.last_set_column();
        self.settings = reader.take_settings();
        self.tab_color = reader.tab_color();
        self.filtered_areas.extend(reader.filtered_area());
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

    /// The formulas that get their cells although an earlier one may want them too: that one was
    /// saved as `#SPILL!`, or neither has a result, and then Excel lets the later one win. Row by
    /// row is the order in which spills take cells without a mark.
    pub(super) fn spill_holders(&self) -> impl Iterator<Item = CellKey> + '_ {
        let spills = self.spills.iter();
        let after_first = spills.skip_while(|(_, saved)| *saved == SavedSpill::Filled);
        after_first
            .skip(1)
            .filter(|(_, saved)| *saved != SavedSpill::Blocked)
            .map(|(at, _)| *at)
    }

    pub(super) const fn cell_count(&self) -> usize {
        self.cell_count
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

    pub(super) fn add_table(&mut self, table: &FileTable) {
        let last = table.area().last();
        self.room.reach(last.row.index(), last.col.index());
        if table.is_filtered {
            self.filtered_areas.push(table.area());
        }
    }

    /// Once every table was added.
    pub(super) fn separate_filtered_rows(&mut self) {
        self.filtered = take_filtered_rows(&mut self.settings.rows, &self.filtered_areas);
    }

    /// Gives the store what the sheet has besides its cells and formulas, and returns how its tab
    /// looks.
    pub(super) fn give_settings(
        &mut self,
        store: &mut CellStore,
        sheet: SheetHandle,
    ) -> Option<[TabChange; 2]> {
        let sheet_id = store.tabs.id(sheet)?.clone();
        store.load_settings(sheet, &sheet_id, std::mem::take(&mut self.settings));
        Some([
            TabChange::Show {
                sheet_id: sheet_id.clone(),
                visibility: self.visibility,
            },
            TabChange::Paint {
                sheet_id,
                color: self.tab_color,
            },
        ])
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
                let is_blank = matches!(cell, BlockCell::Blank | BlockCell::NotLoaded);
                self.cell_count += usize::from(*style != 0 || !is_blank);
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
            self.cell_count += 1;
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
        let has_result = result.is_some();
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
            } else if !has_result {
                self.spills.push((at, SavedSpill::NotCalculated));
            } else {
                // One value has no cell to fight over.
            }

            let last_row = at.0 + filled.rows.get() - 1;
            self.room.reach(last_row, at.1 + filled.columns.get() - 1);
        }
    }

    /// Before the sheet is calculated, since spills take their cells then.
    pub(super) fn mark_spill_holders(
        &self,
        store: &mut CellStore,
        sheet: SheetHandle,
    ) -> Result<(), ImportError> {
        let holders: Vec<_> = self.spill_holders().collect();
        if holders.is_empty() || store.open_spill_holders(sheet, &holders) {
            return Ok(());
        }

        let message = format!("The spills of {} can't be marked.", self.name);
        Err(ImportError::Store(message))
    }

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
            filtered: self.filtered,
        };
        (content, self.formulas)
    }
}

pub(super) struct SheetContent {
    load: SheetLoad<PlacedCells>,
    filtered: LineRuns<RowPatch>,
}

impl SheetContent {
    /// `styles` has the store's style for each one of the load.
    pub(super) fn attach(
        self,
        store: &mut CellStore,
        sheet: SheetHandle,
        styles: &[u32],
    ) -> Result<(), ImportError> {
        let attached = self.load.attach(store, sheet, styles);
        attached.map_err(|refusal| {
            let name = store.tabs.names()[sheet].clone();
            ImportError::Sheet(name, refusal)
        })?;

        if !filter_rows(store, sheet, &self.filtered) {
            let reason = "The filtered rows of a sheet would be lost.";
            return Err(ImportError::Store(reason.to_owned()));
        }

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
