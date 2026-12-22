//! Rows or columns that move by a permutation. Excel's Sort moves the rows
//! of a rectangle: each cell keeps its value, style and source, and a
//! formula is adjusted for the move of its own row (`sort_formula`). Excel's
//! Cut and Insert Cut Cells moves whole rows or columns: every reference in
//! the workbook follows the cells it names (`LineShift::Move`).
//! Formulas are read as source text and written back through the same
//! source-replacement path that packed block writes use, so this module does
//! not depend on how the store keeps formulas.

use rustc_hash::FxHashMap;

use wasm_bindgen::prelude::*;

use crate::calc::{lines_of, rewrite_axis, AxisEdit, StructuralEdit as _};
use crate::cell_area::area_at;
use crate::cells::StyledCell;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_rewrite::sort_formula;
use crate::graph::DirtyRect;
use crate::row_order::order_targets;
use crate::sheet_handle::SheetHandle;
use crate::store::objects::REFUSED_BY_OBJECT;
use crate::store::{CellStore, RangeWriteAt, BLOCK_INVALID, BLOCK_OK, BLOCK_RESOURCE_LIMIT};
use crate::types::{cell_key, AbsCellKey, CellKey, FormulaEntry, KIND_EMPTY, KIND_FORMULA};
use sheetwrite_base::{LineMove, LineShift, Shift};

/// The cells of one moved column, read before any cell is written: their
/// storage, and the sources of their formula and reference cells keyed by
/// target cell.
pub(crate) struct MovedColumn {
    pub(crate) slots: Vec<StyledCell>,
    pub(crate) sources: FxHashMap<CellKey, FormulaEntry>,
}

/// Status of a permutation that moves part of a spill range, which Excel
/// rejects with "You can't change part of an array."
pub(crate) const PERMUTE_PARTIAL_SPILL: u32 = 4;

/// The rectangle whose rows a permutation moves.
#[derive(Clone, Copy)]
struct PermutedBlock {
    sheet: SheetHandle,
    start_row: usize,
    start_col: usize,
    rows: usize,
    columns: usize,
}

/// The source of one moved cell, read before any cell of its column is written.
enum MovedSource {
    Formula(String),
    Reference(AbsCellKey),
}

#[wasm_bindgen]
impl CellStore {
    /// Move the rows of a rectangle: target row offset `i` gets the cells of
    /// source row offset `order[i]`, for the `columns` columns from `start_col`.
    /// `order` must be a permutation of `0..order.len()`. Status: `0`
    /// success, `1` invalid shape, bounds or order, `3` resource limit (dirty
    /// capacity, or a cell write that failed), `4` a spill range that the
    /// rectangle moves only in part, `5` an object that refuses the move.
    #[wasm_bindgen(js_name = permuteRows)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block and its order as plain arguments, without building an object per call"
    )]
    pub fn permute_rows(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        columns: usize,
        order: &[u32],
    ) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        let block = PermutedBlock {
            sheet: handle,
            start_row,
            start_col,
            rows: order.len(),
            columns,
        };
        if !self.permutation_fits(block, order) {
            return BLOCK_INVALID;
        }

        if !self.spills_move_whole(block) {
            return PERMUTE_PARTIAL_SPILL;
        }

        let revision = self.local_dirty_revision();
        if revision.is_some()
            && !self.sheets[handle]
                .cells
                .can_dirty_rect(start_row, start_col, block.rows, columns)
        {
            return BLOCK_RESOURCE_LIMIT;
        }

        let area = area_at(
            (u32_from_usize(start_row), u32_from_usize(start_col)),
            (u32_from_usize(block.rows), u32_from_usize(columns)),
        );
        if !area.is_some_and(|rows| self.objects_follow_sort(handle, rows, order)) {
            return REFUSED_BY_OBJECT;
        }

        if self.permute_block_rows(block, order, revision, true) {
            BLOCK_OK
        } else {
            self.take_back_objects();
            BLOCK_RESOURCE_LIMIT
        }
    }

    /// Move `count` whole rows from row `from`, so that the first of them is
    /// row `to` after the move, as Excel's Cut and Insert Cut Cells moves
    /// rows. Each cell keeps its value, style and formula, and every
    /// reference in the workbook follows the cells it names. Status: `0`
    /// success, `1` invalid rows, `3` resource limit (dirty capacity, or a
    /// cell write that failed), `5` an object that refuses the move.
    #[wasm_bindgen(js_name = moveRows)]
    pub fn move_rows(&mut self, sheet: u32, from: usize, count: usize, to: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        self.move_block(handle, false, (from, count, to))
    }

    /// Column counterpart of [`CellStore::move_rows`].
    #[wasm_bindgen(js_name = moveCols)]
    pub fn move_cols(&mut self, sheet: u32, from: usize, count: usize, to: usize) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        self.move_block(handle, true, (from, count, to))
    }

    /// Cells, as `[sheet, row, column]` triples at their address before the
    /// move, whose formula a move back cannot restore: a range that loses a
    /// moved row or column at its edge does not get it back. Undo restores
    /// these cells from a capture. Pass `columns` for a column move.
    #[wasm_bindgen(js_name = moveLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the move as numbers, without building an object per call"
    )]
    pub fn move_losses(
        &self,
        sheet: u32,
        columns: bool,
        from: u32,
        count: u32,
        to: u32,
    ) -> Vec<u32> {
        let Some(moved) = lines_of(columns, from, count).and_then(|lines| LineMove::new(lines, to))
        else {
            return Vec::new();
        };
        let shift = LineShift::Move(moved);
        self.formula_losses(&|_, _, _| false, &|ast, formula_sheet| {
            let edit = AxisEdit {
                shift,
                formula_sheet,
                edited_sheet: SheetHandle::from_raw(sheet),
            };
            rewrite_axis(ast, edit) && {
                rewrite_axis(ast, edit.reversed());
                true
            }
        })
    }

    /// Offsets, row-major in the rectangle before the move, of the formula
    /// cells whose adjusted text the inverse order cannot restore: a
    /// reference that leaves the sheet becomes `#REF!`. Undo restores these
    /// cells from a capture, so their order does not matter. An invalid
    /// shape or order gives no offsets.
    #[wasm_bindgen(js_name = permuteRowsLosses)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the block and its order as plain arguments, without building an object per call"
    )]
    pub fn permute_rows_losses(
        &self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        columns: usize,
        order: &[u32],
    ) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let block = PermutedBlock {
            sheet: handle,
            start_row,
            start_col,
            rows: order.len(),
            columns,
        };
        if !self.permutation_fits(block, order) {
            return Vec::new();
        }

        let mut losses = Vec::new();
        for (target, &source) in order.iter().enumerate() {
            let source_offset = source as usize;
            let row_delta = target as i32 - source_offset as i32;
            let row = start_row + source_offset;
            let lost = (0..columns).filter(|&col_offset| {
                self.loses_text_on_sort(handle, (row, start_col + col_offset), row_delta)
            });
            losses.extend(lost.map(|col_offset| (source_offset * columns + col_offset) as u32));
        }
        losses
    }

    /// Whether the formula at (`row`, `column`) of `sheet`, moved by
    /// `row_delta` rows and back, has other text than before.
    fn loses_text_on_sort(
        &self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
        row_delta: i32,
    ) -> bool {
        let Some(text) = self.formula_source(sheet.raw(), row, column) else {
            return false;
        };
        let moved = sort_formula(&text, row_delta);
        sort_formula(&moved, -row_delta) != text
    }

    /// Where each row of `order` goes: entry `i` is the new row offset of
    /// source row offset `i`, which is also the order that moves every row
    /// back. Empty when `order` is not a permutation of `0..order.len()`.
    #[wasm_bindgen(js_name = rowOrderTargets)]
    pub fn row_order_targets(&self, order: &[u32]) -> Vec<u32> {
        order_targets(order).unwrap_or_default()
    }

    /// Excel's current region around a cell, as `[top, left, bottom, right]`:
    /// the smallest rectangle that holds the cell and is bounded by empty rows
    /// and columns (cells that touch it at a corner count). The quick sort
    /// sorts this region. Empty for a cell outside the sheet.
    #[wasm_bindgen(js_name = currentRegion)]
    pub fn current_region(&self, sheet: u32, row: usize, column: usize) -> Vec<u32> {
        let handle = SheetHandle::from_raw(sheet);
        let Some(data) = self.sheets.get(handle.index()) else {
            return Vec::new();
        };
        let rows = data.cells.row_count();
        let columns = data.cells.n_cols();
        if row >= rows || column >= columns {
            return Vec::new();
        }

        let occupied = |cell_row: usize, cell_column: usize| {
            data.cells.kind_at(data.cells.index(cell_row, cell_column)) != KIND_EMPTY
        };
        let mut region = Region {
            top: row,
            left: column,
            bottom: row,
            right: column,
        };

        // Rows grow first and columns after, so a tall region checks each
        // full-height column once per round instead of once per added row.
        loop {
            let grew_rows = grow_rows(&mut region, rows, columns, &occupied);
            let grew_cols = grow_columns(&mut region, rows, columns, &occupied);
            if !grew_rows && !grew_cols {
                break;
            }
        }

        [region.top, region.left, region.bottom, region.right]
            .map(|edge| edge as u32)
            .to_vec()
    }
}

/// How far a sort moves the row from source offset `source` to target
/// offset `target`, when its formulas are adjusted for the move.
const fn sorted_row_delta(adjust: bool, target: usize, source: u32) -> i32 {
    if adjust {
        target as i32 - source as i32
    } else {
        0
    }
}

impl CellStore {
    /// Whether the rectangle lies on the sheet and `order` names each of its
    /// rows exactly once.
    fn permutation_fits(&self, block: PermutedBlock, order: &[u32]) -> bool {
        let Some(data) = self.sheets.get(block.sheet.index()) else {
            return false;
        };
        let fits = block.rows > 0
            && block.columns > 0
            && i32::try_from(block.rows).is_ok()
            && block
                .start_row
                .checked_add(block.rows)
                .is_some_and(|end| end <= data.cells.row_count())
            && block
                .start_col
                .checked_add(block.columns)
                .is_some_and(|end| end <= data.cells.n_cols());
        fits && order_targets(order).is_some()
    }

    /// Excel moves a spill range only with its anchor, and only when the
    /// spill stays inside one row. A spill that covers more rows of the
    /// rectangle, or whose anchor lies outside it, cannot move.
    fn spills_move_whole(&self, block: PermutedBlock) -> bool {
        let Some(rect) = DirtyRect::new(
            block.start_row,
            block.start_col,
            block.start_row + block.rows - 1,
            block.start_col + block.columns - 1,
        ) else {
            return false;
        };

        let spill = &self.sheets[block.sheet].spill;
        let mut whole = true;
        spill.for_each_anchor_intersecting(&[rect], |anchor| {
            let Some(range) = spill.installed(anchor) else {
                return;
            };
            let anchor_inside = anchor.0 >= rect.row_start
                && anchor.0 <= rect.row_end
                && anchor.1 >= rect.col_start
                && anchor.1 <= rect.col_end;
            if !anchor_inside || range.row_end != anchor.0 {
                whole = false;
            }
        });
        whole
    }

    /// Move the rows of `block` by `order`, column by column. With `adjust`,
    /// a moved formula is adjusted for the move of its own row, as a sort
    /// does; without it, its text is kept. Returns false when the store
    /// cannot take a write.
    fn permute_block_rows(
        &mut self,
        block: PermutedBlock,
        order: &[u32],
        revision: Option<u64>,
        adjust: bool,
    ) -> bool {
        let mut moved = MovedColumn {
            slots: Vec::with_capacity(block.rows),
            sources: FxHashMap::default(),
        };
        for column in block.start_col..block.start_col + block.columns {
            moved.slots.clear();
            for (target, &source) in order.iter().enumerate() {
                let row_delta = sorted_row_delta(adjust, target, source);
                self.read_moved_cell(
                    block.sheet,
                    [
                        (block.start_row + source as usize, column),
                        (block.start_row + target, column),
                    ],
                    row_delta,
                    &mut moved,
                );
            }
            let at = RangeWriteAt {
                sheet: block.sheet,
                start: (block.start_row, column),
                revision,
            };
            if !self.write_moved_column(at, std::mem::take(&mut moved.sources), &moved.slots) {
                return false;
            }
        }
        true
    }

    /// Move whole columns from `start`: target column offset `i` gets the
    /// cells of source column offset `order[i]`. Every moved column is read
    /// before any is written, since a column can be the target of another.
    fn permute_columns(
        &mut self,
        sheet: SheetHandle,
        start: usize,
        order: &[u32],
        revision: Option<u64>,
    ) -> bool {
        let rows = self.sheets[sheet].cells.row_count();
        let mut columns = Vec::with_capacity(order.len());
        for (target, &source) in order.iter().enumerate() {
            let mut column = MovedColumn {
                slots: Vec::with_capacity(rows),
                sources: FxHashMap::default(),
            };
            for row in 0..rows {
                self.read_moved_cell(
                    sheet,
                    [(row, start + source as usize), (row, start + target)],
                    0,
                    &mut column,
                );
            }
            columns.push(column);
        }

        columns.into_iter().enumerate().all(|(offset, column)| {
            let at = RangeWriteAt {
                sheet,
                start: (0, start + offset),
                revision,
            };
            self.write_moved_column(at, column.sources, &column.slots)
        })
    }

    /// Write the moved cells of one column from `at`: `slots` holds their
    /// storage and `sources` their formulas. One writer serves row, column and
    /// cell moves, so the block writer is compiled once for them.
    pub(crate) fn write_moved_column(
        &mut self,
        at: RangeWriteAt,
        sources: FxHashMap<CellKey, FormulaEntry>,
        slots: &[StyledCell],
    ) -> bool {
        self.replace_range_sources(at, (slots.len(), 1), sources, |row, _| slots[row])
    }

    /// Read the cell at the first address that moves to the second: its
    /// storage goes to the column's slots, and the source of a formula or
    /// reference cell, adjusted for a sort that moves its row by
    /// `row_delta`, to its sources.
    fn read_moved_cell(
        &self,
        sheet: SheetHandle,
        [(source_row, source_col), (target_row, target_col)]: [(usize, usize); 2],
        row_delta: i32,
        column: &mut MovedColumn,
    ) {
        let MovedColumn { slots, sources } = column;
        let data = &self.sheets[sheet];
        let index = data.cells.index(source_row, source_col);
        let kind = data.cells.source_kind_at(index);
        let style = data.cells.style_at(index);
        if kind != KIND_FORMULA {
            slots.push(StyledCell {
                kind,
                payload: data.cells.source_payload_at(index),
                style,
            });
            return;
        }

        let moved = self.moved_source(sheet, source_row, source_col, row_delta);
        let (Some(found), Some(key)) = (moved, cell_key(target_row, target_col)) else {
            slots.push(StyledCell::empty(style));
            return;
        };
        slots.push(StyledCell::formula(style));
        sources.insert(key, self.source_entry(sheet, key, found));
    }

    fn moved_source(
        &self,
        sheet: SheetHandle,
        row: usize,
        column: usize,
        row_delta: i32,
    ) -> Option<MovedSource> {
        if let Some(text) = self.formula_source(sheet.raw(), row, column) {
            let shifted_text = if row_delta == 0 {
                text
            } else {
                sort_formula(&text, row_delta)
            };
            return Some(MovedSource::Formula(shifted_text));
        }

        let target = self.reference_target(sheet.raw(), row, column)?;
        Some(MovedSource::Reference(AbsCellKey {
            sheet: SheetHandle::from_raw(target[0]),
            row: target[1],
            column: target[2],
        }))
    }

    /// Move `count` rows or, with `columns`, columns from `from` to `to`:
    /// the references first, then the cells, which read the text of each
    /// moved formula with its references already moved.
    fn move_block(
        &mut self,
        sheet: SheetHandle,
        columns: bool,
        (from, count, to): (usize, usize, usize),
    ) -> u32 {
        let Some(data) = self
            .sheets
            .get(sheet.index())
            .filter(|_| self.sheet_alive[sheet])
        else {
            return BLOCK_INVALID;
        };
        let (rows, column_count) = (data.cells.row_count(), data.cells.n_cols());
        let length = if columns { column_count } else { rows };
        let fits = u32::try_from(length).is_ok()
            && from.checked_add(count).is_some_and(|end| end <= length)
            && to.checked_add(count).is_some_and(|end| end <= length);
        if !fits {
            return BLOCK_INVALID;
        }
        let Some(moved) = lines_of(columns, u32_from_usize(from), u32_from_usize(count))
            .and_then(|lines| LineMove::new(lines, u32_from_usize(to)))
        else {
            return BLOCK_INVALID;
        };
        if from == to {
            return BLOCK_OK;
        }

        let start = from.min(to);
        let span = from.max(to) + count - start;
        let (rect_start, rect_size) = if columns {
            ((0, start), (rows, span))
        } else {
            ((start, 0), (span, column_count))
        };
        let revision = self.local_dirty_revision();
        if revision.is_some()
            && !self.sheets[sheet].cells.can_dirty_rect(
                rect_start.0,
                rect_start.1,
                rect_size.0,
                rect_size.1,
            )
        {
            return BLOCK_RESOURCE_LIMIT;
        }

        if !self.objects_follow_shift(sheet, Shift::Lines(LineShift::Move(moved))) {
            return REFUSED_BY_OBJECT;
        }

        self.move_references(sheet, moved);
        let order = moved_order(start, span, LineShift::Move(moved));
        let written = rect_size.0 == 0
            || rect_size.1 == 0
            || if columns {
                self.permute_columns(sheet, start, &order, revision)
            } else {
                let rows = PermutedBlock {
                    sheet,
                    start_row: start,
                    start_col: 0,
                    rows: span,
                    columns: column_count,
                };
                self.permute_block_rows(rows, &order, revision, false)
            };
        self.graph.invalidate();
        if written {
            BLOCK_OK
        } else {
            self.take_back_objects();
            BLOCK_RESOURCE_LIMIT
        }
    }

    fn source_entry(
        &self,
        sheet: SheetHandle,
        key: (u32, u32),
        moved: MovedSource,
    ) -> FormulaEntry {
        match moved {
            MovedSource::Formula(text) => self.parse_formula_entry(&text, sheet, key.0, key.1),
            MovedSource::Reference(target) => FormulaEntry::reference(target),
        }
    }
}

/// The order that makes `shift`, a move within the `span` lines from `start`:
/// entry `i` is the source offset of target offset `i`.
fn moved_order(start: usize, span: usize, shift: LineShift) -> Vec<u32> {
    let mut order = vec![0; span];
    for (source, line) in (0..span).map(u32_from_usize).zip(u32_from_usize(start)..) {
        if let Some(target) = shift.carry_line(line) {
            order[usize_from_u32(target) - start] = source;
        }
    }
    order
}

/// A rectangle of cells, inclusive on every edge.
struct Region {
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
}

/// Add the rows above and below `region` while they hold a cell next to it.
fn grow_rows(
    region: &mut Region,
    rows: usize,
    columns: usize,
    occupied: &impl Fn(usize, usize) -> bool,
) -> bool {
    let mut grew = false;
    let left = region.left.saturating_sub(1);
    let right = (region.right + 1).min(columns - 1);

    while region.top > 0 && (left..=right).any(|column| occupied(region.top - 1, column)) {
        region.top -= 1;
        grew = true;
    }
    while region.bottom + 1 < rows
        && (left..=right).any(|column| occupied(region.bottom + 1, column))
    {
        region.bottom += 1;
        grew = true;
    }
    grew
}

/// Add the columns left and right of `region` while they hold a cell next to it.
fn grow_columns(
    region: &mut Region,
    rows: usize,
    columns: usize,
    occupied: &impl Fn(usize, usize) -> bool,
) -> bool {
    let mut grew = false;
    let top = region.top.saturating_sub(1);
    let bottom = (region.bottom + 1).min(rows - 1);

    while region.left > 0 && (top..=bottom).any(|row| occupied(row, region.left - 1)) {
        region.left -= 1;
        grew = true;
    }
    while region.right + 1 < columns && (top..=bottom).any(|row| occupied(row, region.right + 1)) {
        region.right += 1;
        grew = true;
    }
    grew
}
