//! Where others wrote, on the sheets that a step applies to next.

use sheetwrite_base::{Area, CellPos};

use super::OthersLines;
use crate::ids::SheetId;

/// The areas of each sheet, from the top. Someone may write the same cells for
/// hours, so each area is in it once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OthersCells(pub(super) Vec<AreasOnSheet>);

pub(super) type AreasOnSheet = (SheetId, Vec<Area>);

impl OthersCells {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn sheets(&self) -> impl Iterator<Item = &SheetId> {
        self.0.iter().map(|(sheet, _)| sheet)
    }

    #[must_use]
    pub fn on_sheet(&self, sheet: &SheetId) -> &[Area] {
        let found = self.0.iter().find(|(own, _)| own == sheet);
        found.map_or(&[], |(_, areas)| areas)
    }

    pub(super) fn add(&mut self, sheet: SheetId, area: Area) {
        match self.0.iter_mut().find(|(own, _)| *own == sheet) {
            Some((_, areas)) => insert(areas, area),
            None => self.0.push((sheet, vec![area])),
        }
    }

    pub(super) fn follow_lines(&mut self, lines: &OthersLines) {
        let Some((_, areas)) = self.0.iter_mut().find(|(own, _)| *own == lines.sheet) else {
            return;
        };

        for edit in &lines.edits {
            let before = std::mem::take(areas).into_iter();
            for (_, after) in before.flat_map(|area| edit.split(area)) {
                insert(areas, after);
            }
        }

        self.0.retain(|(_, left)| !left.is_empty());
    }
}

fn insert(areas: &mut Vec<Area>, area: Area) {
    if let Err(at) = areas.binary_search_by_key(&corners(area), |own| corners(*own)) {
        areas.insert(at, area);
    }
}

const fn corners(area: Area) -> (CellPos, CellPos) {
    (area.first(), area.last())
}
