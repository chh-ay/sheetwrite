//! Where others wrote, on the sheets that a step applies to next.

use sheetwrite_base::{Area, CellPos, LineShift};

use crate::ids::SheetId;
use crate::sheet_area::SheetArea;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OthersCells(pub(super) Vec<AreasOnSheet>);

pub(super) type AreasOnSheet = (SheetId, SortedAreas);

/// Areas from the top. Someone may write the same cells for hours, so each area
/// is in it once.
///
/// They are kept in chunks, none of them empty: an area above all others then
/// moves one chunk instead of the whole list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SortedAreas(pub(super) Vec<Vec<Area>>);

const CHUNK_HALF: usize = 256;
const CHUNK_MAX: usize = CHUNK_HALF * 2;

impl OthersCells {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn sheets(&self) -> impl Iterator<Item = &SheetId> {
        self.0.iter().map(|(sheet, _)| sheet)
    }

    /// From the top.
    pub fn on_sheet<'c>(&'c self, sheet: &'c SheetId) -> impl Iterator<Item = Area> + 'c {
        let own = self.0.iter().filter(move |(own, _)| own == sheet);
        own.flat_map(|(_, areas)| areas.iter())
    }

    pub(crate) fn area_count(&self) -> usize {
        let on_sheets = self.0.iter();
        on_sheets.map(|(_, areas)| areas.area_count()).sum()
    }

    pub(crate) fn byte_length(&self) -> usize {
        self.area_count() * size_of::<Area>()
    }

    /// Sheet by sheet.
    pub(crate) fn areas(&self) -> Vec<SheetArea> {
        let on_sheets = self.sheets().flat_map(|sheet| {
            let areas = self.on_sheet(sheet);
            areas.map(|area| SheetArea {
                sheet_id: sheet.clone(),
                area,
            })
        });
        on_sheets.collect()
    }

    pub(crate) fn add(&mut self, sheet: SheetId, area: Area) {
        if let Some((_, areas)) = self.0.iter_mut().find(|(own, _)| *own == sheet) {
            areas.insert(area);
            return;
        }

        self.0.push((sheet, SortedAreas(vec![vec![area]])));
    }

    pub(crate) fn follow_lines(&mut self, sheet: &SheetId, edits: &[LineShift]) {
        let Some((_, areas)) = self.0.iter_mut().find(|(own, _)| own == sheet) else {
            return;
        };

        for edit in edits {
            let before = std::mem::take(areas);
            for (_, after) in before.iter().flat_map(|area| edit.split(area)) {
                areas.insert(after);
            }
        }

        self.0.retain(|(_, left)| !left.0.is_empty());
    }
}

impl FromIterator<SheetArea> for OthersCells {
    fn from_iter<I: IntoIterator<Item = SheetArea>>(areas: I) -> Self {
        let mut all = Self::default();
        for SheetArea { sheet_id, area } in areas {
            all.add(sheet_id, area);
        }
        all
    }
}

impl SortedAreas {
    fn area_count(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }

    fn iter(&self) -> impl Iterator<Item = Area> + '_ {
        self.0.iter().flatten().copied()
    }

    fn insert(&mut self, area: Area) {
        let key = corners(area);
        let is_from_here =
            |chunk: &Vec<Area>| chunk.first().is_some_and(|&own| corners(own) <= key);
        let at = self.0.partition_point(is_from_here).saturating_sub(1);
        let Some(chunk) = self.0.get_mut(at) else {
            self.0.push(vec![area]);
            return;
        };

        if let Err(place) = chunk.binary_search_by_key(&key, |own| corners(*own)) {
            chunk.insert(place, area);
        }

        if chunk.len() > CHUNK_MAX {
            let rest = chunk.split_off(CHUNK_HALF);
            self.0.insert(at + 1, rest);
        }
    }
}

const fn corners(area: Area) -> (CellPos, CellPos) {
    (area.first(), area.last())
}

#[cfg(test)]
mod tests;
