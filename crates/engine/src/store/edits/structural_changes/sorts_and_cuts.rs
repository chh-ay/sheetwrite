//! Rows in a new order, and cells that are cut and pasted.

use sheetwrite_base::{Area, Axis, Cut};
use sheetwrite_document::{
    BlockCells, BlockError, BlockParts, CellChange, ChangeRefusal, InPlaceChange, MadeBy,
    MoveChange, MovePart, ObjectChanges, RowSort, SheetId,
};

use super::back_by;
use crate::cell_area::cell_at;
use crate::convert::usize_from_u32;
use crate::sheet_handle::SheetHandle;
use crate::store::blocks::BLOCK_OK;
use crate::store::edits::room::corners;
use crate::store::lost_formulas::CellBefore;
use crate::store::objects::{status_of_move, NotMoved, ObjectMove};
use crate::store::tables::WithoutTable;
use crate::store::CellStore;

impl CellStore {
    pub(super) fn make_sort(
        &mut self,
        sort: &RowSort,
        made_by: MadeBy,
    ) -> Result<MovePart, ChangeRefusal> {
        let mut parts = Vec::new();
        let mut back = back_by(MoveChange::Permute(sort.reversed()));
        for area in sort.areas() {
            let sheet = self.sheet_with(sort.sheet_id(), area)?;
            let lost = self.formulas_lost_by_sort(sheet, sort, area)?;
            back.after.extend(lost.map(InPlaceChange::from));
            parts.push((sheet, area));
        }

        let rows = sort.order().as_slice();
        // The last one first, as an undo needs them.
        let mut objects = Vec::new();
        for (index, &(sheet, area)) in parts.iter().enumerate() {
            // Whoever plans a sort refuses one that takes a spill apart. Here it is
            // decided already, perhaps by someone who saw no spill.
            let status = self.reorder_rows(sheet, area, rows, made_by);
            if status != BLOCK_OK {
                let refusal = self.why_not_moved(status);
                self.take_back_sorted(sort, &parts[..index], &objects);
                return Err(refusal);
            }
            objects.splice(0..0, self.objects_back(&back.moved));
        }

        back.after.splice(0..0, objects);
        Ok(back)
    }

    /// The parts that were sorted before another one couldn't be. Whoever makes the sort
    /// has the formulas as they were.
    fn take_back_sorted(
        &mut self,
        sort: &RowSort,
        sorted: &[(SheetHandle, Area)],
        objects: &[InPlaceChange],
    ) {
        let back = sort.order().reversed();
        for &(sheet, area) in sorted {
            let status = self.reorder_rows(sheet, area, back.as_slice(), MadeBy::TakingBack);
            assert_eq!(status, BLOCK_OK, "a sort that was made goes back");
            _ = self.take_moved_objects();
        }
        self.write_in_place_back(objects, WithoutTable::Nothing);
    }

    /// The formulas that the order back would leave different, where they are now.
    fn formulas_lost_by_sort(
        &self,
        sheet: SheetHandle,
        sort: &RowSort,
        area: Area,
    ) -> Result<Option<CellChange>, ChangeRefusal> {
        let rows = sort.order().as_slice();
        let first = area.first();
        let columns = area.lines(Axis::Column);
        let lost = self.permute_rows_losses(
            sheet.raw(),
            usize_from_u32(first.row.index()),
            usize_from_u32(first.col.index()),
            usize_from_u32(columns.count()),
            rows,
        );
        if lost.is_empty() {
            return Ok(None);
        }

        let places = lost.into_iter().filter_map(|offset| {
            cell_at(
                first.row.index() + offset.div_euclid(columns.count()),
                first.col.index() + offset % columns.count(),
            )
        });
        let cells = self.scattered_before(sheet, places.collect(), BlockParts::Content)?;
        Ok(Some(CellChange::FollowedFormulas {
            sheet: sort.sheet_id().clone(),
            cells,
        }))
    }

    pub(super) fn make_cut(
        &mut self,
        source: &SheetId,
        target: &SheetId,
        cut: Cut,
        objects: &ObjectChanges,
        made_by: MadeBy,
    ) -> Result<MovePart, ChangeRefusal> {
        let from = self.sheet_with(source, cut.source())?;
        let to = self.sheet_with(target, cut.target())?;
        let edit = self
            .cell_move(from, cut.source(), to, cut.target().first(), false)
            .ok_or(ChangeRefusal::Fault("the cells of a cut"))?;

        let mut back = back_by(MoveChange::cut_between(target, source, cut.reversed()));
        // In this order: where the two areas overlap, both hold the same.
        for (sheet_id, sheet, area) in [(target, to, cut.target()), (source, from, cut.source())] {
            let before = self.area_before(sheet_id, sheet, area)?;
            back.after.push(before.into());
        }
        let losses = self.losses_of(&edit);
        back.after.extend(self.formulas_before(&losses)?);

        let moved = self.make_cell_move(&edit, ObjectMove::Cut(cut, objects), made_by);
        self.finish_with_lost(moved, back)
    }

    /// `moved` has the formulas that the move back doesn't restore.
    pub(super) fn finish_with_lost(
        &mut self,
        moved: Result<Vec<CellBefore>, NotMoved>,
        mut back: MovePart,
    ) -> Result<MovePart, ChangeRefusal> {
        let lost = moved.map_err(|reason| self.why_not_moved(status_of_move(Err(reason))))?;
        back.after.extend(self.formulas_back(lost)?);
        self.finish_move(BLOCK_OK, back)
    }

    pub(super) fn area_before(
        &self,
        sheet_id: &SheetId,
        sheet: SheetHandle,
        area: Area,
    ) -> Result<CellChange, ChangeRefusal> {
        let block = self.block_before(sheet, area, BlockParts::ContentAndStyles)?;
        let cells = BlockCells::new(area, block).ok_or(BlockError::OutsideBlock)?;
        Ok(CellChange::Block {
            sheet: sheet_id.clone(),
            cells,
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
        mut back: MovePart,
    ) -> Result<MovePart, ChangeRefusal> {
        if status != BLOCK_OK {
            return Err(self.why_not_moved(status));
        }

        // First, so that the move back can be made together with them, and because formulas name
        // a table's columns as they were.
        let objects = self.objects_back(&back.moved);
        back.after.splice(0..0, objects);
        Ok(back)
    }
}
