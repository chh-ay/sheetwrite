//! Rows or columns that move by a permutation. Excel's Sort moves the rows
//! of a rectangle: each cell keeps its value, style and source, and a
//! formula is adjusted for the move of its own row (`sort_formula`). Excel's
//! Cut and Insert Cut Cells moves whole rows or columns: every reference in
//! the workbook follows the cells it names (`LineShift::Move`).
//! Formulas are read as source text and written back through the same
//! source-replacement path that packed block writes use, so this module does
//! not depend on how the store keeps formulas.
//! Another client can move cells no page has brought here; they stay unread where they land.

use std::ops::Range;

use rustc_hash::FxHashMap;

use crate::calc::{lines_of, rewrite_axis, AxisEdit, StructuralEdit as _};
use crate::cell_area::area_at;
use crate::cells::StyledCell;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula_rewrite::sort_formula;
use crate::graph::DirtyRect;
use crate::row_order::order_targets;
use crate::sheet_handle::SheetHandle;
use crate::store::lost_formulas::MoveLosses;
use crate::store::objects::{status_of_move, ObjectMove};
use crate::store::{CellStore, RangeWriteAt, BLOCK_INVALID, BLOCK_OK, BLOCK_RESOURCE_LIMIT};
use crate::types::{cell_key, CellKey, FormulaEntry, KIND_EMPTY, KIND_FORMULA};
use sheetwrite_base::{Area, Axis, LineMove, LineShift};
use sheetwrite_document::MadeBy;

/// The cells of one moved column, read before any cell is written: their
/// storage, and the sources of their formulas keyed by target cell.
#[derive(Default)]
pub(crate) struct MovedColumn {
    pub(crate) slots: Vec<StyledCell>,
    pub(crate) sources: FxHashMap<CellKey, FormulaEntry>,
    unread: Vec<Range<usize>>,
}

impl MovedColumn {
    pub(crate) fn with_capacity(rows: usize) -> Self {
        Self {
            slots: Vec::with_capacity(rows),
            ..Self::default()
        }
    }

    pub(crate) fn blank(rows: usize) -> Self {
        Self {
            slots: vec![StyledCell::EMPTY; rows],
            ..Self::default()
        }
    }

    pub(crate) fn push_unread(&mut self) {
        let slot = self.slots.len();
        self.slots.push(StyledCell::EMPTY);
        match self.unread.last_mut() {
            Some(run) if run.end == slot => run.end += 1,
            _ => self.unread.push(slot..slot + 1),
        }
    }
}

/// Status of a permutation that moves part of a spill range, which Excel
/// rejects with "You can't change part of an array."
pub(crate) const PERMUTE_PARTIAL_SPILL: u32 = 4;

#[derive(Clone, Copy)]
struct PermutedBlock {
    sheet: SheetHandle,
    start_row: usize,
    start_col: usize,
    rows: usize,
    columns: usize,
}

impl PermutedBlock {
    fn of(sheet: SheetHandle, area: Area) -> Self {
        let count = |axis| usize_from_u32(area.lines(axis).count());
        Self {
            sheet,
            start_row: usize_from_u32(area.first().row.index()),
            start_col: usize_from_u32(area.first().col.index()),
            rows: count(Axis::Row),
            columns: count(Axis::Column),
        }
    }
}

impl CellStore {
    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn permute_rows(
        &mut self,
        sheet: u32,
        start_row: usize,
        start_col: usize,
        columns: usize,
        order: &[u32],
        takes_spills_apart: bool,
    ) -> u32 {
        let sizes = [start_row, start_col, order.len(), columns].map(u32::try_from);
        let [Ok(row), Ok(column), Ok(row_count), Ok(column_count)] = sizes else {
            return BLOCK_INVALID;
        };
        let Some(area) = area_at((row, column), (row_count, column_count)) else {
            return BLOCK_INVALID;
        };

        let handle = SheetHandle::from_raw(sheet);
        // Only someone else's sort and an undo take a spill apart.
        if takes_spills_apart {
            return self.reorder_rows(handle, area, order, MadeBy::Peer);
        }

        let block = PermutedBlock::of(handle, area);
        if self.permutation_fits(block, order) && !self.spills_cut_by(block).is_empty() {
            return PERMUTE_PARTIAL_SPILL;
        }

        self.reorder_rows(handle, area, order, MadeBy::ThisPerson)
    }

    /// `order` has an entry for each row of the area. A spill that moves only in part
    /// gives way.
    pub(crate) fn reorder_rows(
        &mut self,
        handle: SheetHandle,
        area: Area,
        order: &[u32],
        made_by: MadeBy,
    ) -> u32 {
        let block = PermutedBlock::of(handle, area);
        if !self.permutation_fits(block, order) {
            return BLOCK_INVALID;
        }

        let PermutedBlock {
            start_row,
            start_col,
            columns,
            ..
        } = block;
        let cut = self.spills_cut_by(block);
        let revision = self.edit.next_cell_revision();
        if !self.reserve_block(
            handle,
            (start_row, start_col),
            (block.rows, columns),
            revision,
        ) {
            return BLOCK_RESOURCE_LIMIT;
        }

        let (sheets, cells) = ([handle; 2], ObjectMove::Sort(area, order));
        status_of_move(self.move_with_objects(sheets, cells, made_by, |store, _| {
            // Their formulas fill new ranges after the move.
            let data = &mut store.sheets[handle];
            for rect in cut {
                data.spill
                    .clear((rect.row_start, rect.col_start), &mut data.cells);
                data.formulas.mark_dirty_rect(rect);
            }

            store.permute_block_rows(block, order, revision, true);

            Some(())
        }))
    }

    /// For the cells of a block that moves within itself. `false` without memory, or
    /// when the sheet can't hold so many unsaved cells.
    fn reserve_block(
        &mut self,
        sheet: SheetHandle,
        (row, column): (usize, usize),
        (rows, columns): (usize, usize),
        dirty_revision: Option<u64>,
    ) -> bool {
        let block = DirtyRect::of_block(row, column, rows, columns);
        let (Some(revision), Some(rect)) = (dirty_revision, block) else {
            return true;
        };

        self.sheets[sheet]
            .cells
            .prepare_dirty_rects(&[rect], revision)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn move_rows(
        &mut self,
        sheet: u32,
        from: usize,
        count: usize,
        to: usize,
        made_by: MadeBy,
    ) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        self.move_block(handle, false, (from, count, to), made_by)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn move_cols(
        &mut self,
        sheet: u32,
        from: usize,
        count: usize,
        to: usize,
        made_by: MadeBy,
    ) -> u32 {
        let handle = SheetHandle::from_raw(sheet);
        self.move_block(handle, true, (from, count, to), made_by)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn move_losses(
        &self,
        sheet: u32,
        columns: bool,
        from: u32,
        count: u32,
        to: u32,
    ) -> MoveLosses {
        let Some(moved) = lines_of(columns, from, count).and_then(|lines| LineMove::new(lines, to))
        else {
            return MoveLosses::default();
        };
        self.shift_losses(SheetHandle::from_raw(sheet), LineShift::Move(moved))
    }

    /// Without the formulas in lines that the shift itself removes.
    pub(crate) fn shift_losses(&self, edited_sheet: SheetHandle, shift: LineShift) -> MoveLosses {
        let edit_on = |formula_sheet| AxisEdit {
            shift,
            formula_sheet,
            edited_sheet,
        };
        let is_removed = |sheet, row, column| {
            sheet == edited_sheet && edit_on(sheet).moved_cell((row, column)).is_none()
        };

        self.losses_there_and_back(&is_removed, &|ast, formula_sheet| {
            let edit = edit_on(formula_sheet);
            rewrite_axis(ast, edit);
            rewrite_axis(ast, edit.reversed());
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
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

    pub fn row_order_targets(&self, order: &[u32]) -> Vec<u32> {
        order_targets(order).unwrap_or_default()
    }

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

const fn sorted_row_delta(adjust: bool, target: usize, source: u32) -> i32 {
    if adjust {
        target as i32 - source as i32
    } else {
        0
    }
}

impl CellStore {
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

    /// The spills that the sort would take apart: a spill moves only with its
    /// anchor, and only when it stays inside one row. Each starts at its anchor.
    fn spills_cut_by(&self, block: PermutedBlock) -> Vec<DirtyRect> {
        let mut cut = Vec::new();
        let Some(rect) = DirtyRect::new(
            block.start_row,
            block.start_col,
            block.start_row + block.rows - 1,
            block.start_col + block.columns - 1,
        ) else {
            return cut;
        };

        let spill = &self.sheets[block.sheet].spill;
        spill.for_each_anchor_intersecting(&[rect], |anchor| {
            let Some(range) = spill.installed(anchor) else {
                return;
            };
            if !rect.contains(anchor) || range.row_end != anchor.0 {
                cut.push(DirtyRect {
                    row_start: anchor.0,
                    col_start: anchor.1,
                    row_end: range.row_end,
                    col_end: range.col_end,
                });
            }
        });
        cut
    }

    fn permute_block_rows(
        &mut self,
        block: PermutedBlock,
        order: &[u32],
        revision: Option<u64>,
        adjust: bool,
    ) {
        let mut moved = MovedColumn::with_capacity(block.rows);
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
            self.write_moved_column(at, &mut moved);
        }
    }

    /// Every moved column is read before any is written: one can be the target of another.
    fn permute_columns(
        &mut self,
        sheet: SheetHandle,
        start: usize,
        order: &[u32],
        revision: Option<u64>,
    ) {
        let rows = self.sheets[sheet].cells.row_count();
        let mut columns = Vec::with_capacity(order.len());
        for (target, &source) in order.iter().enumerate() {
            let mut column = MovedColumn::with_capacity(rows);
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

        for (offset, column) in columns.iter_mut().enumerate() {
            let at = RangeWriteAt {
                sheet,
                start: (0, start + offset),
                revision,
            };
            self.write_moved_column(at, column);
        }
    }

    /// One writer serves row, column and cell moves, so the block writer is compiled once for them.
    /// The caller has reserved room for the cells.
    pub(crate) fn write_moved_column(&mut self, at: RangeWriteAt, moved: &mut MovedColumn) {
        let RangeWriteAt {
            sheet,
            start: (start_row, column),
            revision,
        } = at;
        let MovedColumn {
            slots,
            sources,
            unread,
        } = moved;
        let mut read_from = 0;
        for run in std::mem::take(unread) {
            let read = read_from..run.start;
            read_from = run.end;
            let run_sources = read
                .clone()
                .filter_map(|slot| sources.remove_entry(&cell_key(start_row + slot, column)?))
                .collect();
            let run_at = RangeWriteAt {
                sheet,
                start: (start_row + read.start, column),
                revision,
            };
            let run_slots = &slots[read];
            let is_written =
                self.replace_range_sources(run_at, (run_slots.len(), 1), run_sources, |row, _| {
                    run_slots[row]
                });
            debug_assert!(is_written, "room for the block is reserved");
            self.unload_range(
                sheet.raw(),
                start_row + run.start,
                column,
                start_row + run.end - 1,
                column,
            );
        }
        let rest = &slots[read_from..];
        let rest_at = RangeWriteAt {
            sheet,
            start: (start_row + read_from, column),
            revision,
        };
        let is_written = self.replace_range_sources(
            rest_at,
            (rest.len(), 1),
            std::mem::take(sources),
            |row, _| rest[row],
        );
        debug_assert!(is_written, "room for the block is reserved");
    }

    /// Read the cell at the first address that moves to the second: its
    /// storage goes to the column's slots, and the source of a formula,
    /// adjusted for a sort that moves its row by `row_delta`, to its sources.
    fn read_moved_cell(
        &self,
        sheet: SheetHandle,
        [(source_row, source_col), (target_row, target_col)]: [(usize, usize); 2],
        row_delta: i32,
        column: &mut MovedColumn,
    ) {
        let data = &self.sheets[sheet];
        if self.edit.writes_saved_cells() && !data.cells.is_loaded(source_row, source_col) {
            column.push_unread();
            return;
        }
        let MovedColumn { slots, sources, .. } = column;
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
        sources.insert(key, self.parse_formula_entry(&found, sheet, key.0, key.1));
    }

    fn moved_source(
        &self,
        sheet: SheetHandle,
        row: usize,
        column: usize,
        row_delta: i32,
    ) -> Option<String> {
        let text = self.formula_source(sheet.raw(), row, column)?;
        Some(if row_delta == 0 {
            text
        } else {
            sort_formula(&text, row_delta)
        })
    }

    /// References move first: the cells read the text of their formulas with it.
    fn move_block(
        &mut self,
        sheet: SheetHandle,
        columns: bool,
        (from, count, to): (usize, usize, usize),
        made_by: MadeBy,
    ) -> u32 {
        let Some(data) = self
            .sheets
            .get(sheet.index())
            .filter(|_| self.tabs.is_live(sheet))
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
        let revision = self.edit.next_cell_revision();
        if !self.reserve_block(sheet, rect_start, rect_size, revision) {
            return BLOCK_RESOURCE_LIMIT;
        }

        let cells = ObjectMove::MoveLines(moved);
        status_of_move(
            self.move_with_objects([sheet; 2], cells, made_by, |store, moved_tables| {
                moved_tables.extend(store.move_references(sheet, moved));
                let order = moved_order(start, span, LineShift::Move(moved));
                let has_cells = rect_size.0 > 0 && rect_size.1 > 0;
                if has_cells && columns {
                    store.permute_columns(sheet, start, &order, revision);
                } else if has_cells {
                    let block = PermutedBlock {
                        sheet,
                        start_row: start,
                        start_col: 0,
                        rows: span,
                        columns: column_count,
                    };
                    store.permute_block_rows(block, &order, revision, false);
                } else {
                    // A sheet without columns, or without rows, has nothing to write.
                }
                store.graph.invalidate();

                Some(())
            }),
        )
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
