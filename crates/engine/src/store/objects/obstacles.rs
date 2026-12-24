//! The merges and protected ranges, which no spill covers. Validation rules are in
//! the way too; the host still holds them, see [`CellStore::set_spill_blockers`].

use super::*;
use crate::spill::SpillRange;
use sheetwrite_base::Axis;

const OBSTACLES: [ObjectType; 2] = [ObjectType::Merge, ObjectType::ProtectedRange];

const fn rect_of(area: Area) -> DirtyRect {
    let (first, last) = (area.first(), area.last());

    DirtyRect {
        row_start: first.row.index(),
        col_start: first.col.index(),
        row_end: last.row.index(),
        col_end: last.col.index(),
    }
}

fn areas_of(object: &DocumentObject) -> Vec<Area> {
    match object {
        DocumentObject::Merge(merge) => vec![merge.area.area()],
        DocumentObject::ProtectedRange(range) => range.areas.as_slice().to_vec(),
        DocumentObject::Note(_)
        | DocumentObject::Link(_)
        | DocumentObject::SpillHolder(_)
        | DocumentObject::DefinedName(_)
        | DocumentObject::OnDemand(_) => Vec::new(),
    }
}

impl CellStore {
    /// Whether a merge or a protected range is in the way of a spill over `range`.
    /// One on the formula's own cell alone isn't.
    pub(crate) fn spill_meets_obstacle(&self, sheet: SheetHandle, range: SpillRange) -> bool {
        if range.is_anchor_only() {
            return false;
        }

        let corners = area_between(range.anchor, (range.row_end, range.col_end));
        let (Some(sheet_id), Some(cells)) = (self.tabs.id(sheet), corners) else {
            return false;
        };

        let scope = ObjectScope::Sheet(sheet_id.clone());
        let own_cell = Area::new(cells.first(), cells.first());
        let mut is_met = false;
        for object_type in OBSTACLES {
            self.objects.document.objects().areas_meeting(
                &scope,
                object_type,
                cells,
                &mut |area| is_met |= area.intersection(cells) != Some(own_cell),
            );
        }

        is_met
    }

    /// Has the spills run again whose range a merge or a protected range came to
    /// or left.
    pub(crate) fn recheck_moved_obstacles(&mut self) {
        for (sheet_id, cells) in std::mem::take(&mut self.objects.moved_obstacles) {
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
    /// Notes where the changed merges and protected ranges are, and where they
    /// were by `previous`.
    pub(super) fn note_obstacles(&mut self, previous: &ObjectChanges) {
        for (key, before) in previous.iter() {
            let ObjectScope::Sheet(sheet_id) = &key.scope else {
                continue;
            };
            if !OBSTACLES.contains(&key.object_type) {
                continue;
            }

            let now = self.document.objects().object(key);
            for area in before.into_iter().chain(now).flat_map(areas_of) {
                self.moved_obstacles.push((sheet_id.clone(), rect_of(area)));
            }
        }
    }

    /// Notes the whole sheets on which inserted or removed lines moved some.
    pub(super) fn note_shifted_obstacles(&mut self, moved: &MovedObjects) {
        let everywhere = DirtyRect {
            row_start: 0,
            col_start: 0,
            row_end: Axis::Row.length() - 1,
            col_end: Axis::Column.length() - 1,
        };
        let lists = moved.shifted.iter().flat_map(|shifted| &shifted.lists);
        let sheet_ids = lists.filter_map(|(scope, object_type)| match scope {
            ObjectScope::Sheet(id) if OBSTACLES.contains(object_type) => Some(id.clone()),
            ObjectScope::Sheet(_) | ObjectScope::Workbook => None,
        });
        self.moved_obstacles
            .extend(sheet_ids.map(|sheet_id| (sheet_id, everywhere)));
    }
}
