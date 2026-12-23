//! Cells taken out of the store for a file, so that the store may change before they are written.

use std::collections::TryReserveError;
use std::ops::Range;
use std::sync::Arc;

use sheetwrite_xlsx::SpillObstacle;

use super::error_of;
use crate::cells::StyledCell;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet::SheetData;
use crate::sheet_handle::SheetHandle;
use crate::spill::SpillRange;
use crate::store::CellStore;
use crate::types::{CellKey, FormulaEntry, FormulaError, KIND_EMPTY, KIND_FORMULA};

/// What a taken cell shows besides its style.
#[derive(Clone, Copy)]
pub(super) enum Content {
    /// It has only a style.
    Blank,
    Typed,
    /// The value belongs to the result of a formula in another cell.
    Filled,
    /// The place of its formula among [`TakenCells::formulas`].
    Formula(u32),
}

#[derive(Clone, Copy)]
pub(super) struct TakenCell {
    pub(super) row: u32,
    /// Whether the cell counts as one of the sheet's own: a value or a style, not only a result.
    pub(super) is_own: bool,
    pub(super) content: Content,
    /// Its text is still in the store.
    pub(super) shown: StyledCell,
}

/// What only few formulas have.
#[derive(Clone, Copy, Default)]
pub(super) struct Spilling {
    pub(super) installed: Option<SpillRange>,
    /// The area that the result needs, and what is in its way, unless that is a cell.
    pub(super) blocked: Option<(SpillRange, Option<SpillObstacle>)>,
    /// Why a formula shows `#CALC!`, as Excel numbers it.
    pub(super) calculation_error: u8,
}

struct TakenFormula {
    text: Range<usize>,
    spilling: Option<Box<Spilling>>,
}

struct TakenColumn {
    column: u32,
    cells: Vec<TakenCell>,
    next: usize,
}

/// The cells of some rows of a sheet. They are given out row by row.
pub(super) struct TakenCells {
    columns: Vec<TakenColumn>,
    formulas: Vec<TakenFormula>,
    /// The texts of all formulas, one after the other: a text of its own for each takes several
    /// times as long.
    formula_texts: String,
    /// The store doesn't number its texts anew while this exists.
    _texts: Arc<()>,
}

impl TakenCells {
    /// Takes the cells in `rows` of `columns`. It only reads, so a failure changes nothing.
    pub(super) fn take(
        store: &CellStore,
        sheet: SheetHandle,
        columns: &[usize],
        rows: Range<usize>,
    ) -> Result<Self, TryReserveError> {
        let mut taken = Self {
            columns: Vec::new(),
            formulas: Vec::new(),
            formula_texts: String::new(),
            _texts: store.hold_texts(),
        };
        let Some(data) = store.sheets.get(sheet.index()) else {
            return Ok(taken);
        };

        let names = store.written_names();
        for &column in columns {
            let mut cells = Vec::new();
            for (row, shown) in data.cells.used_cells(column, rows.clone()) {
                let at = (u32_from_usize(row), u32_from_usize(column));
                let index = data.cells.index(row, column);
                let source_kind = data.cells.source_kind_at(index);
                let entry = (source_kind == KIND_FORMULA)
                    .then(|| data.formulas.get(at, &store.formula_slots))
                    .flatten();

                let mut cell = TakenCell {
                    row: at.0,
                    is_own: source_kind != KIND_EMPTY || data.cells.style_at(index) != 0,
                    content: Content::Typed,
                    shown,
                };
                if let Some(entry) = entry {
                    let (kind, payload) = data.resolved_cell(row, column, &store.formula_slots);
                    cell.shown = StyledCell {
                        kind,
                        payload,
                        style: shown.style,
                    };
                    cell.content = Content::Formula(u32_from_usize(taken.formulas.len()));
                    taken.add_formula(entry.source(&names).as_ref(), || {
                        spilling(store, data, sheet, at, cell.shown, entry)
                    })?;
                } else if source_kind == KIND_EMPTY && shown.kind != KIND_EMPTY {
                    // A pivot table without output says why in its first cell. Excel has no such
                    // error, and the cell itself is blank.
                    let is_of_pivot = error_of(shown).is_some() && data.spill.owner(at).is_none();
                    cell.content = if is_of_pivot {
                        Content::Blank
                    } else {
                        Content::Filled
                    };
                }

                push(&mut cells, cell)?;
            }

            if !cells.is_empty() {
                let column = TakenColumn {
                    column: u32_from_usize(column),
                    cells,
                    next: 0,
                };
                push(&mut taken.columns, column)?;
            }
        }

        Ok(taken)
    }

    fn add_formula(
        &mut self,
        text: &str,
        spilling: impl FnOnce() -> Option<Box<Spilling>>,
    ) -> Result<(), TryReserveError> {
        let start = self.formula_texts.len();
        self.formula_texts.try_reserve(text.len())?;
        self.formula_texts.push_str(text);

        let formula = TakenFormula {
            text: start..self.formula_texts.len(),
            spilling: spilling(),
        };
        push(&mut self.formulas, formula)
    }

    pub(super) fn next_row(&self) -> Option<u32> {
        let next = self.columns.iter().filter_map(TakenColumn::peek);
        next.map(|cell| cell.row).min()
    }

    /// Gives out the cells of the next row that has any, by column, into the empty `cells`.
    pub(super) fn give_row(&mut self, row: u32, cells: &mut Vec<(u32, TakenCell)>) {
        for column in &mut self.columns {
            if let Some(&cell) = column.peek().filter(|cell| cell.row == row) {
                column.next += 1;
                cells.push((column.column, cell));
            }
        }
    }

    pub(super) fn formula(&self, place: u32) -> (&str, Spilling) {
        let formula = &self.formulas[usize_from_u32(place)];
        let spilling = formula.spilling.as_deref().copied();
        (
            &self.formula_texts[formula.text.clone()],
            spilling.unwrap_or_default(),
        )
    }

    /// The style of each cell that isn't given out yet, with its column.
    pub(super) fn styles(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.columns.iter().flat_map(|column| {
            let cells = column.cells[column.next..].iter();
            cells.map(|cell| (column.column, cell.shown.style))
        })
    }
}

impl TakenColumn {
    fn peek(&self) -> Option<&TakenCell> {
        self.cells.get(self.next)
    }
}

fn push<T>(list: &mut Vec<T>, item: T) -> Result<(), TryReserveError> {
    if list.len() == list.capacity() {
        list.try_reserve(1)?;
    }
    list.push(item);
    Ok(())
}

fn spilling(
    store: &CellStore,
    data: &SheetData,
    sheet: SheetHandle,
    at: CellKey,
    shown: StyledCell,
    entry: &FormulaEntry,
) -> Option<Box<Spilling>> {
    let installed = data.spill.installed(at);
    let error = error_of(shown);
    let needed = data
        .spill
        .attempt(at)
        .filter(|_| installed.is_none() && error == Some(FormulaError::Spill));
    let calculation_error = if error == Some(FormulaError::Calc) {
        let source = entry.source(&store.written_names());
        store.calc_error_sub_type(&[sheet.raw(), at.0, at.1], &source)
    } else {
        0
    };

    let found = Spilling {
        installed,
        blocked: needed.map(|range| (range, obstacle(store, data, sheet, range))),
        calculation_error,
    };
    let is_plain = installed.is_none() && needed.is_none() && calculation_error == 0;
    (!is_plain).then(|| Box::new(found))
}

fn obstacle(
    store: &CellStore,
    data: &SheetData,
    sheet: SheetHandle,
    range: SpillRange,
) -> Option<SpillObstacle> {
    let is_past_edge = usize_from_u32(range.row_end) >= data.cells.row_count()
        || usize_from_u32(range.col_end) >= data.cells.n_cols();
    if is_past_edge {
        Some(SpillObstacle::SheetEdge)
    } else {
        store
            .spill_meets_table(sheet, range)
            .then_some(SpillObstacle::Table)
    }
}
