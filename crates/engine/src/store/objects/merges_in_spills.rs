//! Merged cells are in the way of a spill. As in Excel, protected ranges and
//! validation rules aren't.

use super::*;
use crate::spill::SpillRange;
use sheetwrite_base::Axis;

const fn rect_of(area: Area) -> DirtyRect {
    let (first, last) = (area.first(), area.last());

    DirtyRect {
        row_start: first.row.index(),
        col_start: first.col.index(),
        row_end: last.row.index(),
        col_end: last.col.index(),
    }
}

const fn cells_of_merge(object: &DocumentObject) -> Option<DirtyRect> {
    if let DocumentObject::Merge(merge) = object {
        Some(rect_of(merge.area.area()))
    } else {
        None
    }
}

impl CellStore {
    /// Whether a spill over `range` meets a merge, which can also be the one that its
    /// own formula is in.
    pub(crate) fn spill_meets_merge(&self, sheet: SheetHandle, range: SpillRange) -> bool {
        if range.is_anchor_only() {
            return false;
        }

        let corners = area_between(range.anchor, (range.row_end, range.col_end));
        let (Some(sheet_id), Some(cells)) = (self.tabs.id(sheet), corners) else {
            return false;
        };

        let scope = ObjectScope::Sheet(sheet_id.clone());
        let objects = self.objects.document.objects();
        objects.are_on(&scope, ObjectType::Merge, cells)
    }

    /// Has the spills run again whose range a merge came to or left.
    pub(crate) fn recheck_moved_merges(&mut self) {
        for (sheet_id, cells) in std::mem::take(&mut self.objects.moved_merges) {
            let Some(sheet) = self.tabs.with_id(&sheet_id) else {
                continue;
            };
            let data = &mut self.sheets[sheet];
            let mut anchors = Vec::new();
            data.spill
                .for_each_anchor_intersecting(&[cells], |anchor| anchors.push(anchor));
            data.formulas.mark_cells_dirty(anchors);
        }
    }
}

impl WorkbookObjects {
    /// Notes where the changed merges are, and where they were by `previous`.
    pub(super) fn note_merges(&mut self, previous: &ObjectChanges) {
        for (key, before) in previous.iter() {
            let ObjectScope::Sheet(sheet_id) = &key.scope else {
                continue;
            };

            let now = self.document.objects().object(key);
            let places = [before, now]
                .into_iter()
                .flatten()
                .filter_map(cells_of_merge);
            self.moved_merges
                .extend(places.map(|cells| (sheet_id.clone(), cells)));
        }
    }

    /// Notes the whole sheets on which inserted or removed lines moved some.
    pub(super) fn note_shifted_merges(&mut self, moved: &MovedObjects) {
        let everywhere = DirtyRect {
            row_start: 0,
            col_start: 0,
            row_end: Axis::Row.length() - 1,
            col_end: Axis::Column.length() - 1,
        };
        let lists = moved.shifted.iter().flat_map(|shifted| &shifted.lists);
        for list in lists {
            if let (ObjectScope::Sheet(sheet_id), ObjectType::Merge) = list {
                self.moved_merges.push((sheet_id.clone(), everywhere));
            }
        }
    }
}
