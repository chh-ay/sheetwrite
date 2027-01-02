//! The one way to write what somebody put into cells. It does everything that belongs to a write, so
//! that no caller can forget a part: it notes the results that go, takes apart a spill in the way,
//! writes contents and formats with their marks, puts formulas into the graph or takes them out, and
//! marks whoever reads the cells. Calculating stays with the caller, once for all its writes.

use rustc_hash::FxHashMap;
use sheetwrite_base::Area;
use sheetwrite_document::{BlockCell, BlockSize, CellBlock, CellOffset, SheetId, StyleRuns};

use super::held_cells::{cells_of, Place};
use super::made_changes::{place, styled_cells, CellWrite, WrittenCells};
use crate::cells::{encode_num, encode_str_id, StyledCell, UnsavedCell};
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::graph::{DirtyRect, MAX_DIRTY_RECTS};
use crate::sheet_handle::SheetHandle;
use crate::store::edit_state::WriteMode;
use crate::store::{prepare_rect_write, CellSourceWrite, CellStore, RangeWriteAt};
use crate::types::{
    cell_key, AbsCellKey, FormulaEntry, KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_FORMULA,
    KIND_NUMBER, KIND_STRING,
};

#[cfg(test)]
mod tests;

/// Fewer cells are marked one by one. After one marked area, the sheet's other marks are areas
/// too, and more than [`MAX_DIRTY_RECTS`] of them are joined over cells that haven't changed.
const CELLS_IN_RUNS_MIN: usize = 1_000;

/// Cells that lie one below the other, each run as one area. `None` for few cells or too many runs.
fn runs_down(places: impl Iterator<Item = Place> + Clone) -> Option<Vec<DirtyRect>> {
    places.clone().nth(CELLS_IN_RUNS_MIN - 1)?;

    let mut runs: Vec<DirtyRect> = Vec::new();
    for (row, column) in places {
        let above = |run: &&mut DirtyRect| run.col_end == column && run.row_end + 1 == row;
        if let Some(run) = runs.last_mut().filter(above) {
            run.row_end = row;
            continue;
        }
        if runs.len() == MAX_DIRTY_RECTS {
            return None;
        }
        runs.push(DirtyRect::cell((row, column)));
    }

    Some(runs)
}

/// Whose cells are written. It decides which of them wait to be saved afterwards, and what happens
/// to a cell that isn't loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// They wait to be saved.
    Own,
    /// Somebody else's confirmed edit. A cell with his content and his format holds just what the
    /// server has, so it doesn't wait any more. With only one of them, a cell that waits goes on
    /// waiting for the same save: its mark doesn't tell which of the two waits.
    ///
    /// A cell that isn't loaded takes only both together. With one of them it stays as it is,
    /// because the other isn't known here. The rows from the source bring both.
    Others,
    /// What the cells held before an edit that is taken back. The caller restores the marks. A
    /// cell that isn't loaded wasn't loaded before the edit either.
    Back,
    /// Rows from the app's source. A cell that waits to be saved keeps what it has.
    Source,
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

    /// `None` if the rows don't know one of their own cells. Saved cells take no room.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "`Workbook::arrive` is the first caller")
    )]
    pub(super) fn from_source(write: CellWrite<'c>) -> Option<Self> {
        let block = match write.cells {
            WrittenCells::Block(_, block) => block,
            WrittenCells::Scattered(all) | WrittenCells::Followed(all) => all.block(),
            WrittenCells::Cleared(_) | WrittenCells::Styles(_) => return None,
        };
        let mut contents = block.content()?.columns().flatten();
        let knows_all = !contents.any(|cell| matches!(cell, BlockCell::NotLoaded));
        knows_all.then_some(Self::new(write, Origin::Source))
    }
}

/// Which cells waited to be saved before a part of an edit, and for which save.
#[derive(Default)]
pub(super) struct MarksBefore {
    written: Vec<(SheetId, Vec<MarkBefore>)>,
    /// No cell of these sheets waited, so what was written there later needs no note.
    all_saved: Vec<SheetId>,
    /// Of each sheet with a data source, for a part that moves cells.
    moved: Option<Vec<(SheetId, Vec<UnsavedCell>)>>,
}

type MarkBefore = (Place, Option<u64>);

impl CellStore {
    /// Before the cells of these writes change.
    pub(super) fn note_marks_of(&self, writes: &[CellWrite<'_>], marks: &mut MarksBefore) {
        if marks.moved.is_some() {
            return;
        }

        for CellWrite {
            sheet_id,
            sheet,
            cells,
        } in writes
        {
            let storage = &self.sheets[*sheet].cells;
            if storage.unsaved_cells_max().is_none() || marks.all_saved.contains(sheet_id) {
                continue;
            }
            if !storage.has_unsaved_cells() {
                marks.all_saved.push((*sheet_id).clone());
                continue;
            }

            let mark_of = |at: Place| {
                let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
                (at, storage.waits_for_save(row, column))
            };
            let before = match *cells {
                WrittenCells::Block(area, _) => cells_of(area).map(mark_of).collect(),
                WrittenCells::Scattered(all) | WrittenCells::Followed(all) => {
                    let places = all.places().iter().copied().map(place);
                    places.map(mark_of).collect()
                }
                WrittenCells::Cleared(area) => {
                    self.filled_cells(sheet_id, area).map(mark_of).collect()
                }
                WrittenCells::Styles(styles) => {
                    styled_cells(styles).map(|(at, _)| mark_of(at)).collect()
                }
            };
            marks.written.push(((*sheet_id).clone(), before));
        }
    }

    /// Before cells move, and every mark with them.
    pub(super) fn note_all_marks(&self, marks: &mut MarksBefore) {
        let sheets = SheetHandle::all(&self.sheets).filter_map(|sheet| {
            let cells = &self.sheets[sheet].cells;
            cells.unsaved_cells_max()?;
            Some((self.tabs.id(sheet)?.clone(), cells.unsaved_cells()))
        });
        marks.moved = Some(sheets.collect());
    }

    /// Once the cells hold what they did before the part.
    pub(super) fn restore_marks(&mut self, marks: MarksBefore) {
        for (sheet_id, unsaved) in marks.moved.into_iter().flatten() {
            if let Some(sheet) = self.tabs.with_id(&sheet_id) {
                self.sheets[sheet].cells.restore_unsaved(&unsaved);
            }
        }

        for sheet_id in marks.all_saved {
            if let Some(sheet) = self.tabs.with_id(&sheet_id) {
                self.sheets[sheet].cells.restore_unsaved(&[]);
            }
        }

        // The first mark of a cell that was written twice comes last.
        for (sheet_id, before) in marks.written.into_iter().rev() {
            if let Some(sheet) = self.tabs.with_id(&sheet_id) {
                self.sheets[sheet].cells.restore_marks(&before);
            }
        }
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
            Origin::Own | Origin::Back => self.edit.next_cell_revision(),
            Origin::Others | Origin::Source => None,
        };
        let leaves_unknown = matches!(origin, Origin::Others | Origin::Back);

        match cells {
            WrittenCells::Block(area, block) if origin == Origin::Source => {
                self.note_results_at(sheet, cells_of(area));
                self.write_arrived(sheet, cells_of(area).zip(offsets_of(block)), block);
                self.sheets[sheet]
                    .formulas
                    .mark_dirty_rect(DirtyRect::of(area));
            }
            WrittenCells::Scattered(all) | WrittenCells::Followed(all)
                if origin == Origin::Source =>
            {
                let places = || all.places().iter().copied().map(place);
                self.note_results_at(sheet, places());
                self.write_arrived(sheet, places().zip(offsets_of(all.block())), all.block());
                self.sheets[sheet].formulas.mark_cells_dirty(places());
            }
            WrittenCells::Block(area, block) => {
                self.note_results_at(sheet, cells_of(area));
                if leaves_unknown && !is_whole(block) && !self.is_area_loaded(sheet, area) {
                    let cells = cells_of(area).zip(offsets_of(block));
                    self.write_each(sheet, cells, block, revision, true);
                } else {
                    self.write_block(sheet, area, block, revision);
                }
            }
            WrittenCells::Scattered(all) | WrittenCells::Followed(all) => {
                let places = || all.places().iter().copied().map(place);
                self.note_results_at(sheet, places());
                let block = all.block();
                let only_known = leaves_unknown && !is_whole(block);
                let cells = places().zip(offsets_of(block));
                self.write_each(sheet, cells, block, revision, only_known);
            }
            WrittenCells::Cleared(area) => {
                let filled = self.filled_cells(sheet_id, area).collect();
                self.clear_filled(sheet, filled, revision);
            }
            WrittenCells::Styles(styles) => {
                self.write_styles(sheet, styles, revision, leaves_unknown);
            }
        }

        if origin == Origin::Others {
            self.mark_whole_cells_saved(sheet, &cells);
        }
    }

    fn write_styles(
        &mut self,
        sheet: SheetHandle,
        styles: &StyleRuns,
        revision: Option<u64>,
        only_known: bool,
    ) {
        let cells = &mut self.sheets[sheet].cells;
        for (at, style) in styled_cells(styles) {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            if !only_known || cells.is_loaded(row, column) {
                let is_written = cells.write_style(row, column, style, revision);
                assert!(is_written, "room for the style is reserved");
            }
        }
    }

    fn is_area_loaded(&self, sheet: SheetHandle, area: Area) -> bool {
        let (first, last) = (place(area.first()), place(area.last()));
        self.sheets[sheet].cells.range_fully_loaded(
            usize_from_u32(first.0),
            usize_from_u32(first.1),
            usize_from_u32(last.0),
            usize_from_u32(last.1),
        )
    }

    fn mark_whole_cells_saved(&mut self, sheet: SheetHandle, cells: &WrittenCells<'_>) {
        let storage = &mut self.sheets[sheet].cells;
        match *cells {
            WrittenCells::Block(area, block) if is_whole(block) => {
                storage.mark_saved(cells_of(area));
            }
            WrittenCells::Scattered(all) | WrittenCells::Followed(all) if is_whole(all.block()) => {
                storage.mark_saved(all.places().iter().copied().map(place));
            }
            WrittenCells::Block(..)
            | WrittenCells::Scattered(_)
            | WrittenCells::Followed(_)
            | WrittenCells::Cleared(_)
            | WrittenCells::Styles(_) => {}
        }
    }

    /// The caller marks the readers, for all cells at once.
    fn write_arrived(
        &mut self,
        sheet: SheetHandle,
        cells: impl Iterator<Item = (Place, CellOffset)>,
        block: &CellBlock,
    ) {
        for (at, offset) in cells {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            if self.sheets[sheet].cells.is_unsaved(row, column) {
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, at, block, offset);
            self.write_one(sheet, at, cell, source, WriteMode::Arrived);
        }
    }

    fn clear_filled(&mut self, sheet: SheetHandle, filled: Vec<Place>, revision: Option<u64>) {
        self.note_results_at(sheet, filled.iter().copied());
        let mode = self.mark_runs(sheet, runs_down(filled.iter().copied()), revision);
        for at in filled {
            let cell = StyledCell {
                style: self.held_style(sheet, at),
                ..StyledCell::EMPTY
            };
            self.write_one(sheet, at, cell, None, mode);
        }
    }

    /// Marks many cells as changed with a few areas, and says how they are then written.
    /// Without runs, each cell is marked when it is written.
    fn mark_runs(
        &mut self,
        sheet: SheetHandle,
        runs: Option<Vec<DirtyRect>>,
        revision: Option<u64>,
    ) -> WriteMode {
        let Some(found) = runs else {
            return WriteMode::Edit { revision };
        };

        for run in found {
            prepare_rect_write(&mut self.sheets[sheet], run);
        }
        WriteMode::RangeEdit { revision }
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

    /// `only_known` leaves cells that aren't loaded as they are.
    fn write_each(
        &mut self,
        sheet: SheetHandle,
        cells: impl Iterator<Item = (Place, CellOffset)> + Clone,
        block: &CellBlock,
        revision: Option<u64>,
        only_known: bool,
    ) {
        let storage = &self.sheets[sheet].cells;
        let stays = |at: Place| {
            only_known && !storage.is_loaded(usize_from_u32(at.0), usize_from_u32(at.1))
        };
        let written = cells
            .clone()
            .filter(|&(at, offset)| !stays(at) && !is_not_loaded(block, offset));
        let runs = runs_down(written.map(|(at, _)| at));
        let mode = self.mark_runs(sheet, runs, revision);
        let mut not_loaded = Vec::new();

        for (at, offset) in cells {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            if only_known && !self.sheets[sheet].cells.is_loaded(row, column) {
                continue;
            }
            if is_not_loaded(block, offset) {
                not_loaded.push(at);
                continue;
            }

            let (cell, source) = self.stored_cell(sheet, at, block, offset);
            self.write_one(sheet, at, cell, source, mode);
        }

        self.unload(sheet, &not_loaded);
    }

    fn write_one(
        &mut self,
        sheet: SheetHandle,
        at: Place,
        cell: StyledCell,
        source: Option<FormulaEntry>,
        mode: WriteMode,
    ) {
        let is_written = self.replace_cell_source(CellSourceWrite {
            sheet,
            row: usize_from_u32(at.0),
            column: usize_from_u32(at.1),
            kind: cell.kind,
            payload: cell.payload,
            style: cell.style,
            source,
            mode,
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

    /// These cells weren't known before the change that is taken back. Nothing of it stays: no
    /// formula in the cell, and no result of it in the formulas that read the cell.
    fn unload(&mut self, sheet: SheetHandle, places: &[Place]) {
        if places.is_empty() {
            return;
        }

        let data = &mut self.sheets[sheet];
        for &at in places {
            let (row, column) = (usize_from_u32(at.0), usize_from_u32(at.1));
            data.cells.unload_cell(row, column);
            if let Some(key) = cell_key(row, column) {
                self.graph.replace_entry(
                    &mut data.formulas,
                    &mut self.formula_slots,
                    AbsCellKey::from_local(sheet, key),
                    None,
                );
            }
        }
        data.formulas.mark_cells_dirty(places.iter().copied());
    }
}

/// Column by column from the top down, as [`cells_of`] gives the cells.
fn offsets_of(block: &CellBlock) -> impl Iterator<Item = CellOffset> + Clone + use<> {
    let BlockSize { rows, columns } = block.size();
    (0..columns.get())
        .flat_map(move |column| (0..rows.get()).map(move |row| CellOffset { row, column }))
}

fn is_whole(block: &CellBlock) -> bool {
    block.content().is_some() && block.styles().is_some()
}

fn is_not_loaded(block: &CellBlock, offset: CellOffset) -> bool {
    let cell = block.content().and_then(|content| content.cell(offset));
    matches!(cell, Some(BlockCell::NotLoaded))
}
