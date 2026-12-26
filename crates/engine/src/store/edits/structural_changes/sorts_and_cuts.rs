//! Rows in a new order, and cells that are cut and pasted.

use sheetwrite_base::{Area, Axis, CellPos, Cut};
use sheetwrite_document::{
    BlockParts, Change, ChangeRefusal, MadeBy, ObjectChanges, RowSort, SheetId,
};

use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::blocks::BLOCK_OK;
use crate::store::edits::made_changes::no_memory;
use crate::store::edits::room::corners;
use crate::store::edits::undo_record::cell_at;
use crate::store::objects::ObjectMove;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn make_sort(
        &mut self,
        sort: &RowSort,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let any = Area::new(CellPos::A1, CellPos::A1).with_lines(sort.rows());
        let areas: Vec<_> = sort
            .columns()
            .iter()
            .map(|&columns| any.with_lines(columns))
            .collect();
        let mut undo = vec![Change::Permute(sort.reversed())];
        for &area in &areas {
            let sheet = self.sheet_with(sort.sheet_id(), area)?;
            undo.extend(self.formulas_lost_by_sort(sheet, sort, area)?);
        }

        let rows = sort.order().as_slice();
        // The last one first, as an undo needs them.
        let mut objects = Vec::new();
        for (index, &area) in areas.iter().enumerate() {
            let sheet = self.sheet_with(sort.sheet_id(), area)?;
            // Whoever plans a sort refuses one that takes a spill apart. Here it is
            // decided already, perhaps by someone who saw no spill.
            let status = self.reorder_rows(sheet, area, rows, made_by);
            if status != BLOCK_OK {
                let refusal = self.why_not_moved();
                self.take_back_sorted(sort, &areas[..index], &objects);
                return Err(refusal);
            }
            objects.splice(0..0, self.objects_back());
        }

        undo.append(&mut objects);
        Ok(undo)
    }

    /// The parts that were sorted before another one couldn't be. Whoever makes the sort
    /// has the formulas as they were.
    fn take_back_sorted(&mut self, sort: &RowSort, sorted: &[Area], objects: &[Change]) {
        let back = sort.order().reversed();
        for &area in sorted {
            let Ok(sheet) = self.sheet_with(sort.sheet_id(), area) else {
                continue;
            };
            let status = self.reorder_rows(sheet, area, back.as_slice(), MadeBy::Undo);
            debug_assert_eq!(status, BLOCK_OK, "the way back of a sort that was made");
            let _restored_below = self.objects_back();
        }
        self.write_back(objects);
    }

    /// The formulas that the order back would leave different, where they are now.
    fn formulas_lost_by_sort(
        &self,
        sheet: SheetHandle,
        sort: &RowSort,
        area: Area,
    ) -> Result<Option<Change>, ChangeRefusal> {
        let rows = sort.order().as_slice();
        let (row, column) = first_of(area);
        let columns = area.lines(Axis::Column);
        let column_count = usize_from_u32(columns.count());
        let lost = self.permute_rows_losses(sheet.raw(), row, column, column_count, rows);
        if lost.is_empty() {
            return Ok(None);
        }

        let first = area.first();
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
            sheet: sort.sheet_id().clone(),
            cells,
        }))
    }

    pub(super) fn make_cut(
        &mut self,
        [source, target]: [&SheetId; 2],
        cut: Cut,
        objects: &ObjectChanges,
        made_by: MadeBy,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        let from = self.sheet_with(source, cut.source())?;
        let to = self.sheet_with(target, cut.target())?;

        let mut undo = vec![Change::cut_between(target, source, cut.reversed())];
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

        let edit = self
            .cell_move(
                [from, to],
                [row, column, row_count, column_count, to_row, to_column],
                false,
            )
            .ok_or(ChangeRefusal::NotMadeHere)?;
        let status = self.make_cell_move(&edit, ObjectMove::Cut(cut, objects), made_by);
        self.finish_move(status, undo)
    }

    pub(super) fn area_before(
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

    /// Gives the sheet room for all cells of `area`.
    pub(super) fn sheet_with(
        &mut self,
        sheet_id: &SheetId,
        area: Area,
    ) -> Result<SheetHandle, ChangeRefusal> {
        self.check_inside(sheet_id, area)?;
        let sheet = self
            .tabs
            .with_id(sheet_id)
            .ok_or_else(|| ChangeRefusal::NoSuchSheet(sheet_id.clone()))?;

        let [_, _, row, column] = corners(area);
        self.grow_to_hold(sheet, (row, column))
            .map_err(ChangeRefusal::NoRoom)?;
        Ok(sheet)
    }

    /// Adds the objects that the move back doesn't restore, or says why nothing moved.
    pub(super) fn finish_move(
        &mut self,
        status: u32,
        mut undo: Vec<Change>,
    ) -> Result<Vec<Change>, ChangeRefusal> {
        if status != BLOCK_OK {
            return Err(self.why_not_moved());
        }

        // Right behind the cut back, so that they can be made together.
        undo.splice(1..1, self.objects_back());
        Ok(undo)
    }
}

pub(super) const fn first_of(area: Area) -> (usize, usize) {
    let first = area.first();
    (
        usize_from_u32(first.row.index()),
        usize_from_u32(first.col.index()),
    )
}
