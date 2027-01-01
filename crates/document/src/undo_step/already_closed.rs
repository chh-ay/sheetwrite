//! What stopped the way back already when an edit was just made.

use sheetwrite_base::{Area, LineShift};

use crate::ids::{ObjectId, SheetId};
use crate::sheet_area::SheetArea;
use crate::sheet_protection::SheetAction;
use crate::undo_steps::others_cells::OthersCells;

/// Who keeps a person from changing cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Closer {
    Range(ObjectId),
    /// Its lock reads cells that would be parted from the ones that it locks.
    PartOfRange(ObjectId),
    /// The cells are locked, and their sheet is protected.
    ProtectedSheet,
    /// The sheet is protected and forbids this in all of its cells.
    ForbiddenAction(SheetAction),
    Pivot,
    Spill,
    /// Cells that aren't blank would leave the sheet.
    EndOfSheet,
}

/// Without it, undos on a protected sheet were refused although nobody had changed anything:
/// an edit can close cells itself. Only what isn't in it stops an undo. Nearly always empty.
#[derive(Clone, Debug, Default)]
pub struct AlreadyClosed {
    closers: Vec<(Closer, OthersCells)>,
    /// Closed by the edit itself, on any sheet, because it moved what a lock reads. The undo
    /// may open them again.
    closed_by_own_move: OthersCells,
}

impl AlreadyClosed {
    pub(crate) fn add(&mut self, closer: &Closer, sheet_id: &SheetId, areas: &[Area]) {
        let known = self.closers.iter().position(|(own, _)| own == closer);
        let place = known.unwrap_or_else(|| {
            self.closers.push((closer.clone(), OthersCells::default()));
            self.closers.len() - 1
        });
        for &area in areas {
            self.closers[place].1.add(sheet_id.clone(), area);
        }
    }

    /// The parts of the areas that the closer hasn't closed already.
    pub(crate) fn others_of(
        &self,
        closer: &Closer,
        sheet_id: &SheetId,
        areas: &[Area],
    ) -> Vec<Area> {
        let Some((_, own)) = self.closers.iter().find(|(own, _)| own == closer) else {
            return areas.to_vec();
        };
        let known: Vec<Area> = own.on_sheet(sheet_id).collect();
        if matches!(closer, Closer::ForbiddenAction(_)) && !known.is_empty() {
            return Vec::new();
        }

        let parts = areas.iter().flat_map(|area| area.without_all(&known));
        parts.collect()
    }

    pub fn add_closed_by_own_move(&mut self, cells: &[SheetArea]) {
        for SheetArea { sheet_id, area } in cells {
            self.closed_by_own_move.add(sheet_id.clone(), *area);
        }
    }

    /// Gives up the cells that others have written or moved since. Those can be closed for
    /// another reason by now.
    pub(super) fn forget_own_move(&mut self, by_others: impl Fn(&SheetArea) -> Vec<Area>) {
        for cells in std::mem::take(&mut self.closed_by_own_move).areas() {
            for left in cells.area.without_all(&by_others(&cells)) {
                self.closed_by_own_move.add(cells.sheet_id.clone(), left);
            }
        }
    }

    pub(crate) fn closed_by_own_move(&self) -> Vec<SheetArea> {
        self.closed_by_own_move.areas()
    }

    pub(crate) fn byte_length(&self) -> usize {
        let by_closers = self.closers.iter().map(|(_, cells)| cells.area_count());
        let areas = by_closers.sum::<usize>() + self.closed_by_own_move.area_count();
        areas * size_of::<Area>()
    }

    pub(crate) fn follow_lines(&mut self, sheet_id: &SheetId, edit: LineShift) {
        self.closed_by_own_move.follow_lines(sheet_id, &[edit]);
        for (closer, cells) in &mut self.closers {
            if !matches!(closer, Closer::ForbiddenAction(_)) {
                cells.follow_lines(sheet_id, &[edit]);
            }
        }
    }
}
