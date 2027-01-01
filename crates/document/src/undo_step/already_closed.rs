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
    /// The edit itself has closed these cells, on any sheet: it moved what a lock reads.
    OwnMove,
}

/// Without it, undos on a protected sheet were refused although nobody had changed anything:
/// an edit can close cells itself. Only what isn't in it stops an undo. Nearly always empty.
#[derive(Clone, Debug, Default)]
pub struct AlreadyClosed(Vec<(Closer, OthersCells)>);

impl AlreadyClosed {
    pub(crate) fn add(&mut self, closer: &Closer, sheet_id: &SheetId, areas: &[Area]) {
        let known = self.0.iter().position(|(own, _)| own == closer);
        let place = known.unwrap_or_else(|| {
            self.0.push((closer.clone(), OthersCells::default()));
            self.0.len() - 1
        });
        for &area in areas {
            self.0[place].1.add(sheet_id.clone(), area);
        }
    }

    /// The parts of the areas that the closer hasn't closed already.
    pub(crate) fn others_of(
        &self,
        closer: &Closer,
        sheet_id: &SheetId,
        areas: &[Area],
    ) -> Vec<Area> {
        let Some((_, own)) = self.0.iter().find(|(own, _)| own == closer) else {
            return areas.to_vec();
        };
        let known: Vec<Area> = own.on_sheet(sheet_id).collect();
        if matches!(closer, Closer::ForbiddenAction(_)) && !known.is_empty() {
            return Vec::new();
        }

        let parts = areas.iter().flat_map(|area| area.without_all(&known));
        parts.collect()
    }

    pub fn add_closed_by_locks(&mut self, cells: &[SheetArea]) {
        for SheetArea { sheet_id, area } in cells {
            self.add(&Closer::OwnMove, sheet_id, &[*area]);
        }
    }

    /// Without the cells that others have written or moved since. Those can be closed for
    /// another reason by now.
    pub(super) fn forget_by_locks(&mut self, by_others: impl Fn(&SheetArea) -> Vec<Area>) {
        let own = self.by_locks();
        self.0.retain(|(closer, _)| *closer != Closer::OwnMove);
        for cells in own {
            let left = cells.area.without_all(&by_others(&cells));
            self.add(&Closer::OwnMove, &cells.sheet_id, &left);
        }
    }

    /// Those of [`Self::add_closed_by_locks`].
    pub(crate) fn by_locks(&self) -> Vec<SheetArea> {
        let own = self.0.iter().find(|(closer, _)| *closer == Closer::OwnMove);
        own.map_or_else(Vec::new, |(_, cells)| cells.areas())
    }

    pub(crate) fn byte_length(&self) -> usize {
        let areas = self.0.iter().map(|(_, cells)| cells.area_count());
        areas.sum::<usize>() * size_of::<Area>()
    }

    pub(crate) fn follow_lines(&mut self, sheet_id: &SheetId, edit: LineShift) {
        for (closer, cells) in &mut self.0 {
            if !matches!(closer, Closer::ForbiddenAction(_)) {
                cells.follow_lines(sheet_id, &[edit]);
            }
        }
    }
}
