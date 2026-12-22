//! Notes, links, merges and the other objects of the workbook. The document
//! holds them; the engine tells it when cells move, before it moves them.

use super::*;
use crate::formula_rewrite::shift_from;
use sheetwrite_base::{Area, Cut, LineShift, Shift};
use sheetwrite_document::{
    change_answer, document_as_changes, from_json, move_answer, objects_answer, refusal_answer,
    to_json, ChangeError, Document, DocumentObject, MovedCells, MovedObjects, ObjectChanges,
    ObjectKey, ObjectRefusal, ObjectScope, ObjectType, RowOrder, SheetId, SortedRows, WarningRule,
};

#[derive(Debug, Default)]
pub(crate) struct WorkbookObjects {
    document: Document,
    /// By sheet handle; `None` for a sheet that has no name yet or is gone.
    sheet_ids: Vec<Option<SheetId>>,
    /// The frozen rows and columns by sheet handle. The host sends them until the
    /// document holds the settings of sheets.
    frozen: Vec<(u32, u32)>,
    last_move: LastMove,
}

/// What the last edit that moved cells did to the objects.
#[derive(Debug, Default)]
enum LastMove {
    #[default]
    Untouched,
    Moved(MovedObjects),
    Refused(ChangeError),
}

#[wasm_bindgen]
impl CellStore {
    /// Makes a set of changes as JSON, or none of them. Returns
    /// `{"changed":[…],"undo":[…]}` or `{"refused":{"code":…}}`, see
    /// `crates/document/src/json_answers.rs`.
    #[wasm_bindgen(js_name = changeObjects)]
    pub fn change_objects(&mut self, changes: &str) -> String {
        match self.objects.document.change_from_json(changes) {
            Ok(undo) => {
                self.list_written_cells();
                change_answer(&undo)
            }
            Err(error) => refusal_answer(&error),
        }
    }

    /// The objects of one type on a sheet as a JSON list; `undefined` for a type
    /// or a sheet that doesn't exist.
    #[wasm_bindgen(js_name = sheetObjects)]
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        let sheet_id = self.objects.sheet_id(SheetHandle::from_raw(sheet))?;
        objects_answer(&self.objects.document, Some(sheet_id), object_type)
    }

    /// How many rows and columns of a sheet are frozen. A merge can't be drawn
    /// across their edge, so an edit that would move one there is refused.
    #[wasm_bindgen(js_name = setFrozenLines)]
    pub fn set_frozen_lines(&mut self, sheet: u32, rows: u32, columns: u32) {
        let index = SheetHandle::from_raw(sheet).index();
        let frozen = &mut self.objects.frozen;
        if frozen.len() <= index {
            frozen.resize(index + 1, (0, 0));
        }

        frozen[index] = (rows, columns);
    }

    /// What the last edit that moved cells, or that `commitSources` ended, did, as
    /// `changeObjects` answers, with `afterMovingBack`; `undefined` when it touched
    /// no object.
    #[wasm_bindgen(js_name = takeMovedObjects)]
    pub fn take_moved_objects(&mut self) -> Option<String> {
        match std::mem::take(&mut self.objects.last_move) {
            LastMove::Untouched => None,
            LastMove::Moved(moved) => Some(move_answer(&moved)),
            LastMove::Refused(error) => Some(refusal_answer(&error)),
        }
    }
}

/// Changes that an undo step holds, after a later edit of one sheet; `undefined`
/// when one of them can't be read or the edit can't exist. `edit` is what
/// `formulaAfterEdit` takes.
#[wasm_bindgen(js_name = objectChangesAfterEdit)]
#[expect(
    unreachable_pub,
    reason = "wasm_bindgen exports need `pub`, as in `formula_rewrite.rs`"
)]
pub fn object_changes_after_edit(changes: &str, sheet_id: &str, edit: &[u32]) -> Option<String> {
    let saved: ObjectChanges = from_json(changes).ok()?;
    let edited_sheet = SheetId::new(sheet_id)?;

    Some(to_json(
        &saved.after_shift(&edited_sheet, shift_from(edit)?),
    ))
}

/// The status of an edit that an object refuses, such as a cut through a merge.
/// `takeMovedObjects` says which.
pub(crate) const REFUSED_BY_OBJECT: u32 = 5;

/// How cells move, without the ids of the sheets.
#[derive(Debug)]
enum ObjectMove<'a> {
    Shift(Shift),
    Cut(Cut),
    Sort(&'a SortedRows),
}

impl CellStore {
    /// Follows cells that move on one sheet. Returns `false`, changing nothing,
    /// when an object refuses the edit; the cells must stay then.
    pub(crate) fn objects_follow_shift(&mut self, sheet: SheetHandle, shift: Shift) -> bool {
        self.objects.follow([sheet; 2], &ObjectMove::Shift(shift))
    }

    /// [`Self::objects_follow_shift`] for a block that is cut and pasted.
    pub(crate) fn objects_follow_cut(
        &mut self,
        source_and_target: [SheetHandle; 2],
        cut: Cut,
    ) -> bool {
        self.objects
            .follow(source_and_target, &ObjectMove::Cut(cut))
    }

    /// [`Self::objects_follow_shift`] for the rows of `area` in a new order.
    pub(crate) fn objects_follow_sort(
        &mut self,
        sheet: SheetHandle,
        area: Area,
        order: &[u32],
    ) -> bool {
        let sorted = RowOrder::from_permutation(order.to_vec())
            .and_then(|row_order| SortedRows::new(area, &row_order));

        sorted.is_some_and(|rows| self.objects.follow([sheet; 2], &ObjectMove::Sort(&rows)))
    }

    /// Which sheets have to list the cells an edit writes.
    pub(crate) fn list_written_cells(&mut self) {
        let objects = &self.objects;
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let is_needed = objects
                .sheet_id(sheet)
                .is_some_and(|id| objects.document.ignores_warnings(id));
            data.written.list(is_needed);
        }
    }

    /// Ends the ignoring of warnings on the cells that the edit wrote. A page
    /// that loads brings the content the warnings were ignored for.
    pub(crate) fn objects_follow_writes(&mut self, is_page_load: bool) {
        let mut is_changed = false;
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let written = data.written.take();
            if is_page_load || written.is_empty() {
                continue;
            }

            let Some(sheet_id) = self.objects.sheet_id(sheet).cloned() else {
                continue;
            };

            let undo = self.objects.document.cells_written(&sheet_id, &written);
            is_changed |= !undo.is_empty();
            self.objects.add_to_last_move(undo);
        }

        if is_changed {
            self.list_written_cells();
        }
    }

    /// Puts the objects back when their cells couldn't move after all.
    pub(crate) fn take_back_objects(&mut self) {
        if let LastMove::Moved(moved) = std::mem::take(&mut self.objects.last_move) {
            self.objects.document.take_back(moved);
        }
    }
}

impl WorkbookObjects {
    fn sheet_id(&self, sheet: SheetHandle) -> Option<&SheetId> {
        self.sheet_ids.get(sheet.index())?.as_ref()
    }

    /// Returns `false`, changing nothing, for an id that no sheet can have.
    pub(crate) fn name_sheet(&mut self, sheet: SheetHandle, id: &str) -> bool {
        let Some(sheet_id) = SheetId::new(id) else {
            return false;
        };

        let index = sheet.index();
        if self.sheet_ids.len() <= index {
            self.sheet_ids.resize(index + 1, None);
        }

        self.sheet_ids[index] = Some(sheet_id);
        true
    }

    /// The objects for another instance of the engine, see `store/transfer.rs`.
    pub(crate) fn as_transfer(&self) -> String {
        document_as_changes(&self.document)
    }

    /// Returns `false` for a text that [`Self::as_transfer`] didn't write.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(crate) fn read_transfer(
        &mut self,
        sheet_ids: &FxHashMap<String, SheetHandle>,
        objects: &str,
    ) -> bool {
        sheet_ids
            .iter()
            .all(|(id, &sheet)| self.name_sheet(sheet, id))
            && self.document.change_from_json(objects).is_ok()
    }

    /// Removes the objects of the sheet. `takeMovedObjects` gives the undo.
    pub(crate) fn remove_sheet(&mut self, sheet: SheetHandle) {
        let removed = self.sheet_ids.get_mut(sheet.index()).and_then(Option::take);
        let Some(sheet_id) = removed else {
            return;
        };

        self.last_move = match self.document.remove_sheet(&sheet_id) {
            Ok(previous) => LastMove::Moved(MovedObjects {
                not_restored_by_moving_back: previous.clone(),
                previous,
                after_moving_back: ObjectChanges::default(),
            }),
            Err(refusal) => LastMove::Refused(refusal.into()),
        };
    }

    fn merge_across_frozen_lines(&self, moved: &MovedObjects) -> Option<ObjectKey> {
        let crosses = |key: &ObjectKey| {
            let DocumentObject::Merge(merge) = self.document.objects().object(key)? else {
                return None;
            };
            let sheet = self
                .sheet_ids
                .iter()
                .position(|id| id.as_ref().is_some_and(|sheet_id| key.is_on(sheet_id)))?;
            let &(rows, columns) = self.frozen.get(sheet)?;
            let area = merge.area.area();
            let (first, last) = (area.first(), area.last());
            let is_across = (first.row.index() < rows && rows <= last.row.index())
                || (first.col.index() < columns && columns <= last.col.index());

            is_across.then(|| key.clone())
        };

        moved.previous.iter().find_map(|(key, _)| crosses(key))
    }

    fn add_to_last_move(&mut self, undo: ObjectChanges) {
        if undo.is_empty() {
            return;
        }

        let mut objects = match std::mem::take(&mut self.last_move) {
            LastMove::Moved(moved) => moved,
            LastMove::Untouched | LastMove::Refused(_) => MovedObjects::default(),
        };
        objects.add_unmoved(undo, self.document.objects());
        self.last_move = LastMove::Moved(objects);
    }

    /// The areas of a sheet where the user ignores the warnings of a rule.
    pub(crate) fn ignored_warnings(&self, sheet: SheetHandle) -> Vec<(WarningRule, Area)> {
        let Some(id) = self.sheet_id(sheet) else {
            return Vec::new();
        };

        let scope = ObjectScope::Sheet(id.clone());
        let objects = self.document.objects();
        objects
            .iter(&scope, ObjectType::IgnoredWarnings)
            .filter_map(|object| {
                let DocumentObject::IgnoredWarnings(ignored) = object else {
                    return None;
                };

                let rule = ignored.rule()?;
                Some(
                    ignored
                        .areas
                        .as_slice()
                        .iter()
                        .map(move |area| (rule, *area)),
                )
            })
            .flatten()
            .collect()
    }

    fn follow(&mut self, sheets: [SheetHandle; 2], cells: &ObjectMove<'_>) -> bool {
        self.last_move = LastMove::Untouched;

        // A sheet without an id has no objects.
        let ids = sheets.map(|sheet| self.sheet_id(sheet).cloned());
        let [Some(source), Some(target)] = &ids else {
            return true;
        };

        let moved = match *cells {
            ObjectMove::Shift(shift) => MovedCells::on_sheet(source, shift),
            ObjectMove::Cut(cut) => MovedCells::cut(source, target, cut),
            ObjectMove::Sort(rows) => MovedCells::sort(source, rows),
        };

        match self.document.move_cells(&moved, ObjectChanges::default()) {
            Ok(objects) => {
                // Inserted and removed lines move the edge along.
                let moves_edge = matches!(
                    *cells,
                    ObjectMove::Shift(Shift::Lines(LineShift::Insert(_) | LineShift::Remove(_)))
                );
                let across = self.merge_across_frozen_lines(&objects);
                if let Some(merge) = across.filter(|_| !moves_edge) {
                    self.document.take_back(objects);
                    self.last_move = LastMove::Refused(ObjectRefusal::TearsMerge(merge).into());
                    return false;
                }

                let is_untouched =
                    objects.previous.is_empty() && objects.not_restored_by_moving_back.is_empty();
                if !is_untouched {
                    self.last_move = LastMove::Moved(objects);
                }

                true
            }
            Err(error) => {
                self.last_move = LastMove::Refused(error.into());
                false
            }
        }
    }
}
