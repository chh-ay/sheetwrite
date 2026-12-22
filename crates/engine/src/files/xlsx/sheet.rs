use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::BlockCell;
use sheetwrite_xlsx::{Input, PlacedBlock, SheetReader, Table};

use super::formulas::{FormulaReader, SheetFormulas};
use super::linked_workbooks::LinkedWorkbooks;
use super::ImportError;
use crate::cells::{encode_num, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::bulk_load::{LoadRefusal, PlacedCells, SavedResult, SheetLoad};
use crate::store::CellStore;
use crate::types::{KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING};

pub(super) struct LoadedSheet {
    name: String,
    load: SheetLoad,
    formulas: SheetFormulas,
    /// The rows and columns that formulas and tables need, even where the cells are blank.
    room: (usize, usize),
    /// The first and last row of each run.
    hidden_rows: Vec<[u32; 2]>,
    /// Where filters hide rows.
    filtered: Vec<Area>,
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
    pub(super) fn new(name: String, cells_max: usize) -> Self {
        Self {
            name,
            load: SheetLoad::new(cells_max),
            formulas: SheetFormulas::default(),
            room: (1, 1),
            hidden_rows: Vec::new(),
            filtered: Vec::new(),
        }
    }

    pub(super) fn read(
        &mut self,
        reader: &mut SheetReader<'_, impl Input>,
        links: &LinkedWorkbooks,
    ) -> Result<(), ImportError> {
        while let Some(placed) =
            reader.next_block(&mut FormulaReader::new(&mut self.formulas, links))?
        {
            let cells = self.convert(&placed);
            self.load
                .place(cells)
                .map_err(|refusal| ImportError::Sheet(self.name.clone(), refusal))?;
        }

        self.hidden_rows = reader.hidden_rows().to_vec();
        self.filtered.extend(reader.filtered_area());
        let (rows, columns) = self.formulas.needed_size();
        self.room = (self.room.0.max(rows), self.room.1.max(columns));
        Ok(())
    }

    pub(super) fn add_table(&mut self, table: &Table) {
        self.make_room(table.area.last());
        if table.is_filtered {
            self.filtered.push(table.area);
        }
    }

    fn make_room(&mut self, last: CellPos) {
        self.room.0 = self.room.0.max(usize_from_u32(last.row.index()) + 1);
        self.room.1 = self.room.1.max(usize_from_u32(last.col.index()) + 1);
    }

    pub(super) fn check_size(&self, cells_max: usize) -> Result<(), ImportError> {
        let (rows, columns) = self.size();
        if rows.saturating_mul(columns) > cells_max {
            let name = self.name.clone();
            return Err(ImportError::Sheet(name, LoadRefusal::TooManyCells));
        }

        Ok(())
    }

    fn convert(&mut self, placed: &PlacedBlock) -> PlacedCells {
        let size = placed.block.size();
        let first_row = usize_from_u32(placed.first.row.index());
        let first_column = usize_from_u32(placed.first.col.index());
        let mut cells = Vec::with_capacity(usize_from_u32(size.rows.get() * size.columns.get()));

        let content = placed.block.content();
        let styles = placed.block.styles();
        let columns = content.into_iter().flat_map(|content| content.columns());
        let style_columns = styles.into_iter().flat_map(|styles| styles.columns());
        for ((column, offset), column_styles) in columns.zip(first_column..).zip(style_columns) {
            for ((cell, style), row) in column.zip(column_styles).zip(first_row..) {
                let (kind, payload) = match cell {
                    BlockCell::Formula(formula) => {
                        let saved = formula.saved().map(saved_result);
                        self.formulas.save(row, offset, *style, saved);
                        if let Some(filled) = formula.held_spill() {
                            let rows = row + usize_from_u32(filled.rows.get());
                            let columns = offset + usize_from_u32(filled.columns.get());
                            self.room = (self.room.0.max(rows), self.room.1.max(columns));
                        }

                        (KIND_EMPTY, 0)
                    }
                    BlockCell::Text(text) => (KIND_STRING, self.load.text(text)),
                    value => plain(value),
                };
                cells.push(StyledCell {
                    kind,
                    payload,
                    style: *style,
                });
            }
        }

        PlacedCells {
            first_row,
            first_column,
            row_count: usize_from_u32(size.rows.get()),
            cells,
        }
    }

    pub(super) fn add_to(
        &self,
        store: &mut CellStore,
        index: usize,
    ) -> Result<SheetHandle, ImportError> {
        let (rows, columns) = self.size();
        let handle = store
            .try_add_sheet(columns, rows)
            .map_err(ImportError::Store)?;
        if !store.set_sheet_name(handle.raw(), &format!("sheet-{}", index + 1), &self.name) {
            return Err(ImportError::Store(format!(
                "the name of the sheet \"{}\" is taken",
                self.name
            )));
        }

        Ok(handle)
    }

    fn size(&self) -> (usize, usize) {
        (
            self.load.rows().max(self.room.0),
            self.load.columns().max(self.room.1),
        )
    }

    /// Everything but the formulas, which need the other sheets first.
    pub(super) fn into_parts(self) -> (SheetContent, SheetFormulas) {
        let content = SheetContent {
            load: self.load,
            hidden_rows: self.hidden_rows,
            filtered: self.filtered,
        };
        (content, self.formulas)
    }
}

pub(super) struct SheetContent {
    load: SheetLoad,
    hidden_rows: Vec<[u32; 2]>,
    filtered: Vec<Area>,
}

impl SheetContent {
    pub(super) fn attach(self, store: &mut CellStore, sheet: SheetHandle, styles: &[u32]) {
        self.load.attach(store, sheet, styles);
        if self.hidden_rows.is_empty() {
            return;
        }

        if self.filtered.is_empty() {
            store.set_row_visibility(sheet.raw(), self.hidden_rows.as_flattened(), None);
            return;
        }

        // The file marks every hidden row alike. Those in a filter's area count as filtered, as in
        // Excel.
        let hidden = self
            .hidden_rows
            .iter()
            .flat_map(|[first, last]| *first..=*last);
        let (filtered, manual): (Vec<u32>, Vec<u32>) = hidden.partition(|row| {
            let mut areas = self.filtered.iter();
            areas.any(|area| (area.first().row.index()..=area.last().row.index()).contains(row))
        });

        let mut hidden_by_filter = filtered.into_iter().peekable();
        let rows = 0..u32_from_usize(store.sheets[sheet].cells.row_count());
        let kept = rows.filter(|row| hidden_by_filter.next_if_eq(row).is_none());
        let kept: Vec<u32> = kept.collect();
        let manual: Vec<[u32; 2]> = manual.into_iter().map(|row| [row, row]).collect();
        store.set_row_visibility(sheet.raw(), manual.as_flattened(), Some(kept));
    }
}

fn plain(value: BlockCell<'_>) -> (u8, u64) {
    match value {
        BlockCell::Number(number) => (KIND_NUMBER, encode_num(number)),
        BlockCell::Bool(is_true) => (KIND_BOOL, encode_num(f64::from(u8::from(is_true)))),
        BlockCell::Error(error) => (KIND_ERROR, error.slot() as u64),
        BlockCell::Blank | BlockCell::NotLoaded | BlockCell::Text(_) | BlockCell::Formula(_) => {
            (KIND_EMPTY, 0)
        }
    }
}

fn saved_result(value: BlockCell<'_>) -> SavedResult {
    if let BlockCell::Text(text) = value {
        return SavedResult::Text(text.to_owned());
    }

    let (kind, payload) = plain(value);
    SavedResult::Value(kind, payload)
}
