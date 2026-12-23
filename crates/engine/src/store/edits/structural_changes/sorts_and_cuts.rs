//! Rows in a new order, and cells that are cut and pasted.

use sheetwrite_base::{Area, Axis, Cut, Shift};
use sheetwrite_document::{BlockParts, Change, ChangeRefusal, RowOrder, SheetArea, SheetId};

use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::blocks::BLOCK_OK;
use crate::store::edits::made_changes::no_memory;
use crate::store::edits::undo_record::cell_at;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn make_sort(
        &mut self,
        area: &SheetArea,
        order: &RowOrder,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let sheet = self.sheet_with(&area.sheet_id, area.area)?;
        let row_count = area.area.lines(Axis::Row).count();
        if usize_from_u32(row_count) != order.as_slice().len() {
            return Err(ChangeRefusal::NotMadeHere);
        }

        let (row, column) = first_of(area.area);
        let column_count = usize_from_u32(area.area.lines(Axis::Column).count());
        let rows = order.as_slice();
        let mut undo = vec![Change::Permute {
            area: area.clone(),
            order: order.reversed(),
        }];
        undo.extend(self.formulas_lost_by_sort(sheet, area, rows)?);

        // Whoever plans a sort refuses one that takes a spill apart. Here it is
        // decided already, perhaps by someone who saw no spill.
        let status = self.permute_rows(sheet.raw(), row, column, column_count, rows, true);
        self.finish_move(status, undo)
    }

    /// The formulas that the order back would leave different, where they are now.
    fn formulas_lost_by_sort(
        &self,
        sheet: SheetHandle,
        area: &SheetArea,
        rows: &[u32],
    ) -> Result<Option<Change>, ChangeRefusal> {
        let (row, column) = first_of(area.area);
        let columns = area.area.lines(Axis::Column);
        let column_count = usize_from_u32(columns.count());
        let lost = self.permute_rows_losses(sheet.raw(), row, column, column_count, rows);
        if lost.is_empty() {
            return Ok(None);
        }

        let first = area.area.first();
        let places = lost.into_iter().filter_map(|offset| {
            cell_at(
                first.row.index() + offset.div_euclid(columns.count()),
                first.col.index() + offset % columns.count(),
            )
        });
        let cells = self
            .scattered_before(sheet, places.collect(), BlockParts::Content)
            .map_err(no_memory)?;
        Ok(Some(Change::ScatteredCells {
            sheet: area.sheet_id.clone(),
            cells,
        }))
    }

    pub(super) fn make_cut(
        &mut self,
        source: &SheetId,
        target: &SheetId,
        cut: Cut,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let from = self.sheet_with(source, cut.source())?;
        let to = self.sheet_with(target, cut.target())?;

        let mut undo = vec![cut_between(target, source, cut.reversed())];
        // In this order: where the two areas overlap, both hold the same.
        undo.push(self.area_before(target, to, cut.target())?);
        undo.push(self.area_before(source, from, cut.source())?);

        let [(row, column), (to_row, to_column)] = [cut.source(), cut.target()].map(first_of);
        let [row_count, column_count] =
            [Axis::Row, Axis::Column].map(|axis| usize_from_u32(cut.source().lines(axis).count()));
        let (from_handle, to_handle) = (from.raw(), to.raw());
        let losses = self.move_cells_losses(
            from_handle,
            row,
            column,
            row_count,
            column_count,
            to_handle,
            to_row,
            to_column,
            false,
        );
        undo.extend(self.formulas_before(&losses)?);

        let status = self.move_cells(
            from_handle,
            row,
            column,
            row_count,
            column_count,
            to_handle,
            to_row,
            to_column,
            false,
        );
        self.finish_move(status, undo)
    }

    fn area_before(
        &self,
        sheet_id: &SheetId,
        sheet: SheetHandle,
        area: Area,
    ) -> Result<Change, ChangeRefusal> {
        let block = self
            .block_before(sheet, area, BlockParts::ContentAndStyles)
            .map_err(no_memory)?;
        Ok(Change::Cells {
            sheet: sheet_id.clone(),
            first: area.first(),
            block: Box::new(block),
        })
    }

    fn sheet_with(&self, sheet_id: &SheetId, area: Area) -> Result<SheetHandle, ChangeRefusal> {
        self.check_inside(sheet_id, area)?;
        self.tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))
    }

    /// Adds the objects that the move back doesn't restore, or says why nothing moved.
    fn finish_move(
        &mut self,
        status: u32,
        mut undo: Vec<Change>,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        if status != BLOCK_OK {
            return Err(self.why_not_moved());
        }

        undo.extend(self.objects_back());
        Ok(undo)
    }
}

fn cut_between(source: &SheetId, target: &SheetId, cut: Cut) -> Change {
    if source == target {
        Change::Shift {
            sheet: source.clone(),
            shift: Shift::Cut(cut),
        }
    } else {
        Change::CutToSheet {
            source: source.clone(),
            target: target.clone(),
            cut,
        }
    }
}

const fn first_of(area: Area) -> (usize, usize) {
    let first = area.first();
    (
        usize_from_u32(first.row.index()),
        usize_from_u32(first.col.index()),
    )
}
