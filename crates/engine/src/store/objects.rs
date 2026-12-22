//! Notes, links, merges and the other objects of the workbook. The document
//! holds them; the engine tells it when cells move, before it moves them.

use super::*;
use sheetwrite_base::{Area, Cut, Shift};
use sheetwrite_document::{
    change_answer, document_as_changes, objects_answer, refusal_answer, ChangeError, Document,
    MovedCells, MovedObjects, RowOrder, SheetId, SortedRows,
};

#[derive(Debug, Default)]
pub(crate) struct WorkbookObjects {
    document: Document,
    /// By sheet handle; `None` for a sheet that has no name yet or is gone.
    sheet_ids: Vec<Option<SheetId>>,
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
            Ok(undo) => change_answer(&undo, &undo),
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

    /// The answer, as from `changeObjects`, of the last edit that moved cells;
    /// `undefined` when it touched no object.
    #[wasm_bindgen(js_name = takeMovedObjects)]
    pub fn take_moved_objects(&mut self) -> Option<String> {
        match std::mem::take(&mut self.objects.last_move) {
            LastMove::Untouched => None,
            LastMove::Moved(moved) => Some(change_answer(
                &moved.previous,
                &moved.not_restored_by_moving_back,
            )),
            LastMove::Refused(error) => Some(refusal_answer(&error)),
        }
    }
}

/// How cells move, without the ids of the sheets.
#[derive(Debug)]
enum ObjectMove<'a> {
    Shift(Shift),
    Cut(Cut),
    Sort(&'a SortedRows),
}

impl CellStore {
    /// Follows cells that move on one sheet, and then makes `changes`, a JSON
    /// list or an empty text. Returns `false`, changing nothing, when an object
    /// or a change refuses the edit; the cells must stay then.
    pub(crate) fn objects_follow_shift(
        &mut self,
        sheet: SheetHandle,
        shift: Shift,
        changes: &str,
    ) -> bool {
        self.objects
            .follow([sheet; 2], &ObjectMove::Shift(shift), changes)
    }

    /// [`Self::objects_follow_shift`] for a block that is cut and pasted.
    pub(crate) fn objects_follow_cut(
        &mut self,
        source_and_target: [SheetHandle; 2],
        cut: Cut,
        changes: &str,
    ) -> bool {
        self.objects
            .follow(source_and_target, &ObjectMove::Cut(cut), changes)
    }

    /// [`Self::objects_follow_shift`] for the rows of `area` in a new order.
    pub(crate) fn objects_follow_sort(
        &mut self,
        sheet: SheetHandle,
        area: Area,
        order: &[u32],
        changes: &str,
    ) -> bool {
        let sorted = RowOrder::from_permutation(order.to_vec())
            .and_then(|row_order| SortedRows::new(area, &row_order));

        sorted.is_some_and(|rows| {
            self.objects
                .follow([sheet; 2], &ObjectMove::Sort(&rows), changes)
        })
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
            }),
            Err(refusal) => LastMove::Refused(refusal.into()),
        };
    }

    fn follow(&mut self, sheets: [SheetHandle; 2], cells: &ObjectMove<'_>, changes: &str) -> bool {
        self.last_move = LastMove::Untouched;

        // A sheet without an id has no objects.
        let ids = sheets.map(|sheet| self.sheet_id(sheet).cloned());
        let [Some(source), Some(target)] = &ids else {
            return changes.is_empty();
        };

        let moved = match *cells {
            ObjectMove::Shift(shift) => MovedCells::on_sheet(source, shift),
            ObjectMove::Cut(cut) => MovedCells::cut(source, target, cut),
            ObjectMove::Sort(rows) => MovedCells::sort(source, rows),
        };

        match self.document.move_cells_with_json(&moved, changes) {
            Ok(objects) => {
                let is_untouched =
                    objects.previous.is_empty() && objects.not_restored_by_moving_back.is_empty();
                if !is_untouched {
                    self.last_move = LastMove::Moved(objects);
                }

                true
            }
            Err(error) => {
                self.last_move = LastMove::Refused(error);
                false
            }
        }
    }
}
