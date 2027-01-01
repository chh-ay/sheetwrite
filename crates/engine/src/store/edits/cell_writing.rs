//! The one way to write what somebody put into cells. It does everything that belongs to a write, so
//! that no caller can forget a part: it notes the results that go, takes apart a spill in the way,
//! writes contents and formats with their marks, puts formulas into the graph or takes them out, and
//! marks whoever reads the cells. Calculating stays with the caller, once for all its writes.

use rustc_hash::FxHashMap;
use sheetwrite_base::Area;
use sheetwrite_document::{BlockCell, CellBlock, CellOffset, ScatteredCells, SheetId};

use super::held_cells::{cells_of, Place};
use super::made_changes::{place, styled_cells, CellWrite, WrittenCells};
use crate::cells::{encode_num, encode_str_id, StyledCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::{CellSourceWrite, CellStore, RangeWriteAt};
use crate::types::{
    FormulaEntry, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA, KIND_NUMBER, KIND_STRING,
};

/// Whose cells are written. It decides which of them wait to be saved afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// They wait to be saved.
    Own,
    /// Somebody else's confirmed edit. A cell with his content holds what the server has, so it
    /// doesn't wait any more. With only his format, a cell that waits goes on waiting for the same
    /// save.
    Others,
}

/// A write for which everything is there, so that it can't fail.
#[must_use = "the cells aren't written yet"]
pub(super) struct ReservedWrite<'c> {
    write: CellWrite<'c>,
    origin: Origin,
}

impl<'c> ReservedWrite<'c> {
    /// The caller has reserved room for the cells, see [`CellStore::write_checked`].
    pub(super) const fn new(write: CellWrite<'c>, origin: Origin) -> Self {
        Self { write, origin }
    }
}

impl CellStore {
    pub(super) fn write(&mut self, reserved: ReservedWrite<'_>) {
        let ReservedWrite {
            write:
                CellWrite {
                    sheet_id,
                    sheet,
                    cells,
                },
            origin,
        } = reserved;
        let revision = match origin {
            Origin::Own => self.edit.next_cell_revision(),
            Origin::Others => None,
        };

        match cells {
            WrittenCells::Block(area, block) => {
                self.note_results_at(sheet, cells_of(area));
                self.write_block(sheet, area, block, revision);
            }
            WrittenCells::Scattered(all) | WrittenCells::Followed(all) => {
                self.note_results_at(sheet, all.places().iter().copied().map(place));
                self.write_scattered(sheet, all, revision);
            }
            WrittenCells::Cleared(area) => {
                let filled = self.filled_cells(sheet_id, area).collect();
                self.clear_filled(sheet, filled, origin, revision);
            }
            WrittenCells::Styles(styles) => {
                let cells = &mut self.sheets[sheet].cells;
                for ((row, column), style) in styled_cells(styles) {
                    let (row, column) = (usize_from_u32(row), usize_from_u32(column));
                    let is_written = cells.write_style(row, column, style, revision);
                    assert!(is_written, "room for the style is reserved");
                }
            }
        }

        if origin == Origin::Others {
            self.mark_contents_saved(sheet, &cells);
        }
    }

    /// The cells of a clear are marked while it goes through them: it finds no filled ones later.
    fn mark_contents_saved(&mut self, sheet: SheetHandle, cells: &WrittenCells<'_>) {
        let storage = &mut self.sheets[sheet].cells;
        match *cells {
            WrittenCells::Block(area, block) if block.content().is_some() => {
                storage.mark_saved(cells_of(area));
            }
            WrittenCells::Scattered(all) | WrittenCells::Followed(all)
                if all.block().content().is_some() =>
            {
                storage.mark_saved(all.places().iter().copied().map(place));
            }
            WrittenCells::Block(..)
            | WrittenCells::Scattered(_)
            | WrittenCells::Followed(_)
            | WrittenCells::Cleared(_)
            | WrittenCells::Styles(_) => {}
        }
    }

    fn clear_filled(
        &mut self,
        sheet: SheetHandle,
        filled: Vec<Place>,
        origin: Origin,
        revision: Option<u64>,
    ) {
        self.note_results_at(sheet, filled.iter().copied());
        for &at in &filled {
            let cell = StyledCell {
                style: self.held_style(sheet, at),
                ..StyledCell::EMPTY
            };
            self.write_one(sheet, at, cell, None, revision);
        }

        if origin == Origin::Others {
            self.sheets[sheet].cells.mark_saved(filled);
        }
    }

    /// A write drops the result of a formula in its cells. Taking the edit back shows it again.
    fn note_results_at(&mut self, sheet: SheetHandle, places: impl IntoIterator<Item = Place>) {
        let cells = &mut self.sheets[sheet].cells;
        if !cells.notes_replaced_results() {
            return;
        }

        for (row, column) in places {
            let index = cells.index(usize_from_u32(row), usize_from_u32(column));
            cells.note_result(index);
        }
    }

    /// Needs reserved room, and then it can't fail.
    pub(in crate::store) fn write_block(
        &mut self,
        sheet: SheetHandle,
        area: Area,
        block: &CellBlock,
        revision: Option<u64>,
    ) {
        let first = place(area.first());
        let size = block.size();
        let mut sources = FxHashMap::default();
        let mut not_loaded = Vec::new();
        let mut written = Vec::with_capacity(cells_of(area).size_hint().0);

        for at in cells_of(area) {
            let offset = CellOffset {
                row: at.0 - first.0,
                column: at.1 - first.1,
            };
            let (cell, source) = self.stored_cell(sheet, at, block, offset);
            sources.extend(source.map(|entry| (at, entry)));
            if is_not_loaded(block, offset) {
                not_loaded.push(at);
            }
            written.push(cell);
        }

        let row_count = usize_from_u32(size.rows.get());
        let is_written = self.replace_range_sources(
            RangeWriteAt {
                sheet,
                start: (usize_from_u32(first.0), usize_from_u32(first.1)),
                revision,
            },
            (row_count, usize_from_u32(size.columns.get())),
            sources,
            |row, column| {
                let cell = written.get(column * row_count + row);
                cell.copied().unwrap_or(StyledCell::EMPTY)
            },
        );
        assert!(is_written, "room for the block is reserved");

        self.unload(sheet, &not_loaded);
    }

    fn write_scattered(
        &mut self,
        sheet: SheetHandle,
        cells: &ScatteredCells,
        revision: Option<u64>,
    ) {
        let mut not_loaded = Vec::new();

        for (row, &cell_pos) in (0..).zip(cells.places()) {
            let at = place(cell_pos);
            let offset = CellOffset { row, column: 0 };
            if is_not_loaded(cells.block(), offset) {
                not_loaded.push(at);
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, at, cells.block(), offset);
            self.write_one(sheet, at, cell, source, revision);
        }

        self.unload(sheet, &not_loaded);
    }

    fn write_one(
        &mut self,
        sheet: SheetHandle,
        at: Place,
        cell: StyledCell,
        source: Option<FormulaEntry>,
        revision: Option<u64>,
    ) {
        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row: usize_from_u32(at.0),
            column: usize_from_u32(at.1),
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
            source,
            mode: WriteMode::Edit { revision },
        });
        assert!(is_written, "room for the cell is reserved");
    }

    fn held_style(&self, sheet: SheetHandle, (row, column): Place) -> u32 {
        let cells = &self.sheets[sheet].cells;
        cells.style_at(cells.index(usize_from_u32(row), usize_from_u32(column)))
    }

    /// A cell of the block as the store keeps it. A part that the block doesn't
    /// hold stays as it is in the sheet.
    fn stored_cell(
        &mut self,
        sheet: SheetHandle,
        place: Place,
        block: &CellBlock,
        offset: CellOffset,
    ) -> (StyledCell, Option<FormulaEntry>) {
        let own_style = block.styles().and_then(|styles| styles.style(offset));
        let style = own_style.unwrap_or_else(|| self.held_style(sheet, place));

        let Some(content) = block.content().and_then(|all| all.cell(offset)) else {
            let data = &self.sheets[sheet];
            let held = data
                .cells
                .loaded_source_at(usize_from_u32(place.0), usize_from_u32(place.1));
            let (kind, payload) = held.unwrap_or((KIND_EMPTY, 0));
            let cell = StyledCell {
                kind,
                payload,
                style,
            };
            let formula = data.formulas.get(place, &self.formula_slots);
            return (cell, formula.cloned());
        };

        let mut source = None;
        let (kind, payload) = match content {
            BlockCell::Blank | BlockCell::NotLoaded => (KIND_EMPTY, 0),
            BlockCell::Number(number) => (KIND_NUMBER, encode_num(number)),
            BlockCell::Bool(is_true) => (KIND_BOOL, encode_num(f64::from(u8::from(is_true)))),
            BlockCell::Text(text) => (KIND_STRING, encode_str_id(self.intern(text))),
            BlockCell::Error(error) => (KIND_ERROR, u64::from(u32_from_usize(error.slot()))),
            BlockCell::Formula(formula) => {
                source = Some(self.parse_formula_entry(formula.text(), sheet, place.0, place.1));
                (KIND_FORMULA, 0)
            }
        };
        let cell = StyledCell {
            kind,
            payload,
            style,
        };
        (cell, source)
    }

    /// These cells weren't known before the change that is taken back.
    fn unload(&mut self, sheet: SheetHandle, places: &[Place]) {
        if let Some(data) = self.sheets.get_mut(sheet.index()) {
            for &(row, column) in places {
                data.cells
                    .unload_cell(usize_from_u32(row), usize_from_u32(column));
            }
        }
    }
}

fn is_not_loaded(block: &CellBlock, offset: CellOffset) -> bool {
    let cell = block.content().and_then(|content| content.cell(offset));
    matches!(cell, Some(BlockCell::NotLoaded))
}
