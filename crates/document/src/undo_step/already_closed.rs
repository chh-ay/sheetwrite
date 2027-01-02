//! What stopped the way back already when an edit was just made.

use sheetwrite_base::{Area, LineShift};

use super::marks::MarkedAreas;
use crate::change::on_sheet;
use crate::formula::ReferenceFromCell;
use crate::ids::{ObjectId, SheetId};
use crate::sheet_protection::SheetAction;
use crate::undo_steps::others_cells::OthersCells;

/// Who keeps a person from changing cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Closer {
    Range(ObjectId),
    /// The range itself, for people without its permission.
    PermissionOf(ObjectId),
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
    by_closer: Vec<(Closer, OthersCells)>,
    /// Content that others have written since the edit. What a lock says because of it, the
    /// edit hasn't closed itself.
    written_since: MarkedAreas,
}

impl AlreadyClosed {
    pub(crate) fn add(&mut self, closer: &Closer, sheet_id: &SheetId, areas: &[Area]) {
        let known = self.by_closer.iter().position(|(own, _)| own == closer);
        let place = known.unwrap_or_else(|| {
            self.by_closer
                .push((closer.clone(), OthersCells::default()));
            self.by_closer.len() - 1
        });
        for &area in areas {
            self.by_closer[place].1.add(sheet_id.clone(), area);
        }
    }

    pub(super) fn note_written_since(&mut self, content: &MarkedAreas) {
        if !self.by_closer.is_empty() {
            self.written_since = content.clone();
        }
    }

    /// The cells whose lock reads what others have written since.
    pub(crate) fn closed_by_others(
        &self,
        sheet_id: &SheetId,
        cells: Area,
        lock: &[ReferenceFromCell],
    ) -> Vec<Area> {
        let mut found: Vec<Area> = Vec::new();
        for reference in lock {
            let Some(area) = reference.read_from(cells) else {
                continue;
            };
            let read = on_sheet(reference.sheet_id.as_ref().unwrap_or(sheet_id), area);
            for written in self.written_since.among(&read) {
                let readers = reference.readers_of(written, cells);
                let new: Vec<_> = readers
                    .into_iter()
                    .flat_map(|own| own.without_all(&found))
                    .collect();
                found.extend(new);
            }
        }
        found
    }

    /// The parts of the areas that the closer hasn't closed already.
    pub(crate) fn others_of(
        &self,
        closer: &Closer,
        sheet_id: &SheetId,
        areas: &[Area],
    ) -> Vec<Area> {
        let Some((_, own)) = self.by_closer.iter().find(|(own, _)| own == closer) else {
            return areas.to_vec();
        };
        let known: Vec<Area> = own.on_sheet(sheet_id).collect();
        if matches!(closer, Closer::ForbiddenAction(_)) && !known.is_empty() {
            return Vec::new();
        }

        let parts = areas.iter().flat_map(|area| area.without_all(&known));
        parts.collect()
    }

    pub(crate) fn byte_length(&self) -> usize {
        let areas = self.by_closer.iter().map(|(_, cells)| cells.area_count());
        areas.sum::<usize>() * size_of::<Area>()
    }

    pub(crate) fn follow_lines(&mut self, sheet_id: &SheetId, edit: LineShift) {
        for (closer, cells) in &mut self.by_closer {
            if !matches!(closer, Closer::ForbiddenAction(_)) {
                cells.follow_lines(sheet_id, &[edit]);
            }
        }
    }
}
