//! Notes, links, merges and the other objects of the workbook. The document
//! holds them; the engine tells it when cells move, before it moves them.

use super::object_formulas::ObjectFormulas;
use super::*;
use crate::families::{is_loaded, request, Module};
use crate::formula_rewrite::shift_from;
use sheetwrite_base::{Area, CellPos, Cut, LineMove, LineShift, PartShift, Shift};
use sheetwrite_document::{
    change_answer, document_as_changes, from_json_with, move_answer, objects_answer,
    refusal_answer, shifted_areas, to_json, ChangeError, Document, DocumentObject, DocumentRefusal,
    MadeBy, MovedCells, MovedObjects, ObjectChange, ObjectChanges, ObjectKey, ObjectRefusal,
    OnDemandCode, RecordError, RowOrder, SheetId, SheetName, SheetVisibility, SortedRows, Tab,
    TabChange,
};

/// The host sends the names of sheets and the frozen rows and columns, until the
/// document holds the tabs and settings that people see.
#[derive(Debug, Default)]
pub(crate) struct WorkbookObjects {
    document: Document,
    /// By sheet handle; `None` for a sheet that has no name yet or is gone.
    sheet_ids: Vec<Option<SheetId>>,
    /// The frozen rows and columns by sheet handle.
    frozen: Vec<(u32, u32)>,
    last_move: LastMove,
}

fn on_demand_code() -> OnDemandCode {
    if is_loaded(Module::Objects) {
        OnDemandCode::Loaded
    } else {
        OnDemandCode::NotLoaded
    }
}

/// Has the loader fetch the code that a refused text needs.
fn request_missing_code(error: &RecordError) {
    if *error == RecordError::NotLoaded {
        request(Module::Objects);
    }
}

/// What the last edit that moved cells did to the objects.
#[derive(Debug, Default)]
enum LastMove {
    #[default]
    Untouched,
    Moved(MovedObjects),
    Refused(ChangeError),
}

/// The status of an edit that an object refuses, such as a cut through a merge.
/// [`CellStore::take_moved_objects`] says which.
pub(crate) const REFUSED_BY_OBJECT: u32 = 5;

/// How cells move, without the ids of the sheets.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ObjectMove<'a> {
    /// Inserted or removed lines, which move the edge of the frozen ones along.
    Shift(Shift),
    MoveLines(LineMove, MadeBy),
    /// Excel's Insert and Delete of cells, with the last cell of the sheet.
    ShiftPart(PartShift, CellPos),
    Cut(Cut),
    /// The rows of the area in a new order.
    Sort(Area, &'a [u32]),
}

impl CellStore {
    /// Makes a set of changes as JSON, or none of them. Returns
    /// `{"changed":[…],"undo":[…]}` or `{"refused":{"code":…}}`, see
    /// `crates/document/src/json_answers.rs`. With the code `not-loaded`, call it
    /// again when the family `objects` is there.
    pub fn change_objects(&mut self, changes: &str) -> String {
        let changed = self
            .objects
            .document
            .change_from_json_with(changes, on_demand_code());

        match changed {
            Ok(undo) => change_answer(&undo),
            Err(error) => {
                if let ChangeError::Unreadable(unreadable) = &error {
                    request_missing_code(unreadable);
                }

                refusal_answer(&error)
            }
        }
    }

    /// Adds the notes of a sheet that is opened, see [`Document::open_notes`].
    #[expect(
        clippy::too_many_arguments,
        reason = "takes its JavaScript export's flat arguments"
    )]
    pub fn open_notes(
        &mut self,
        sheet: u32,
        first_id: u32,
        cells: &[u32],
        texts: &str,
        shown: &[u32],
    ) -> bool {
        let Some(sheet_id) = self.objects.sheet_id(SheetHandle::from_raw(sheet)).cloned() else {
            return false;
        };

        self.objects
            .document
            .open_notes(&sheet_id, first_id, cells, texts, shown)
    }

    /// Adds the merges of a sheet that is opened, see [`Document::open_merges`].
    pub fn open_merges(&mut self, sheet: u32, first_id: u32, areas: &[u32]) -> bool {
        let Some(sheet_id) = self.objects.sheet_id(SheetHandle::from_raw(sheet)).cloned() else {
            return false;
        };

        self.objects
            .document
            .open_merges(&sheet_id, first_id, areas)
    }

    /// The objects of one type on a sheet as a JSON list; `None` for a type or a
    /// sheet that doesn't exist.
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        let sheet_id = self.objects.sheet_id(SheetHandle::from_raw(sheet))?;
        objects_answer(&self.objects.document, Some(sheet_id), object_type)
    }

    /// Where the objects of a list are after an edit that only shifted them, four
    /// numbers each: first row and column, last row and column. `None` when they
    /// need more than that; [`Self::sheet_objects`] has everything.
    #[must_use]
    pub fn sheet_object_areas(&self, sheet: u32, object_type: &str) -> Option<Vec<u32>> {
        let sheet_id = self.objects.sheet_id(SheetHandle::from_raw(sheet))?;
        shifted_areas(&self.objects.document, sheet_id, object_type)
    }

    /// How many rows and columns of a sheet are frozen. A merge can't be drawn
    /// across their edge, so an edit that would move one there is refused.
    pub fn set_frozen_lines(&mut self, sheet: u32, rows: u32, columns: u32) {
        let index = SheetHandle::from_raw(sheet).index();
        let frozen = &mut self.objects.frozen;
        if frozen.len() <= index {
            frozen.resize(index + 1, (0, 0));
        }

        frozen[index] = (rows, columns);
    }

    /// What the last edit that moved cells did, as [`Self::change_objects`]
    /// answers, with `afterMovingBack`; `None` when it touched no object.
    pub fn take_moved_objects(&mut self) -> Option<String> {
        match std::mem::take(&mut self.objects.last_move) {
            LastMove::Untouched => None,
            LastMove::Moved(moved) => (!moved.is_empty()).then(|| move_answer(&moved)),
            LastMove::Refused(error) => Some(refusal_answer(&error)),
        }
    }

    /// Follows cells that move from the first sheet to the second, or on one
    /// sheet. Returns `false`, changing nothing, when an object refuses the edit;
    /// the cells must stay then.
    pub(crate) fn objects_follow(
        &mut self,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
    ) -> bool {
        self.objects
            .follow(sheets, cells, &self.sheet_lookup, &self.sheet_names)
    }

    /// Puts the objects back when their cells couldn't move after all.
    pub(crate) fn take_back_objects(&mut self) {
        if let LastMove::Moved(moved) = std::mem::take(&mut self.objects.last_move) {
            self.objects.document.take_back_objects(moved);
        }
    }
}

/// Changes that an undo step holds, after a later edit of one sheet; `None` when
/// one of them can't be read, for want of the family `objects` for example, or
/// the edit can't exist. `edit` is what
/// [`crate::formula_after_edit`] takes.
#[must_use]
pub fn object_changes_after_edit(changes: &str, sheet_id: &str, edit: &[u32]) -> Option<String> {
    let saved: ObjectChanges = from_json_with(changes, on_demand_code())
        .inspect_err(request_missing_code)
        .ok()?;
    let edited_sheet = SheetId::new(sheet_id)?;

    Some(to_json(
        &saved.after_shift(&edited_sheet, shift_from(edit)?),
    ))
}

impl CellStore {
    /// The references in a rule's formula, read the way they follow moved cells.
    pub(super) fn object_formulas(&self) -> ObjectFormulas<'_> {
        ObjectFormulas {
            sheet_by_name: &self.sheet_lookup,
            sheet_names: &self.sheet_names,
            sheet_ids: &self.objects.sheet_ids,
        }
    }
}

impl WorkbookObjects {
    pub(super) fn sheet_id(&self, sheet: SheetHandle) -> Option<&SheetId> {
        self.sheet_ids.get(sheet.index())?.as_ref()
    }

    /// Gives a sheet its id and name. Returns `false`, changing nothing, for ones
    /// that another sheet has.
    pub(crate) fn name_sheet(&mut self, sheet: SheetHandle, id: &str, name: &str) -> bool {
        let Some(sheet_id) = SheetId::new(id) else {
            return false;
        };
        let sheet_name = SheetName::kept(name);

        let tabs = self.document.tabs();
        let mut changes = Vec::new();
        if tabs.tab(&sheet_id).is_some() {
            changes.push(TabChange::Rename {
                sheet_id: sheet_id.clone(),
                name: sheet_name,
            });
        } else {
            let mut place = tabs.as_slice().len();
            if let Some(earlier) = self.sheet_id(sheet) {
                place -= 1;
                changes.push(TabChange::Remove {
                    sheet_id: earlier.clone(),
                });
            }

            changes.push(TabChange::Add {
                place,
                tab: Tab {
                    sheet_id: sheet_id.clone(),
                    name: sheet_name,
                    visibility: SheetVisibility::Visible,
                },
            });
        }

        if self.change_tabs(changes).is_err() {
            return false;
        }

        let index = sheet.index();
        if self.sheet_ids.len() <= index {
            self.sheet_ids.resize(index + 1, None);
        }

        self.sheet_ids[index] = Some(sheet_id);
        true
    }

    /// Returns the changes that undo what this did to objects.
    fn change_tabs(&mut self, tabs: Vec<TabChange>) -> Result<ObjectChanges, DocumentRefusal> {
        let (_, undo) = self
            .document
            .change_tabs_and_objects(tabs, ObjectChanges::default())?;
        Ok(undo)
    }

    /// The objects for another instance of the engine, see `store/transfer.rs`.
    pub(crate) fn as_transfer(&self) -> String {
        document_as_changes(&self.document)
    }

    /// Reads what [`Self::as_transfer`] wrote, once all sheets have their names.
    /// Returns `false` for another text.
    pub(crate) fn read_transfer(&mut self, objects: &str) -> bool {
        self.document
            .change_from_json_with(objects, on_demand_code())
            .is_ok()
    }

    /// Removes the sheet with its objects. [`CellStore::take_moved_objects`]
    /// gives the undo.
    pub(crate) fn remove_sheet(&mut self, sheet: SheetHandle) {
        let removed = self.sheet_ids.get_mut(sheet.index()).and_then(Option::take);
        let Some(sheet_id) = removed else {
            return;
        };

        self.last_move = match self.change_tabs(vec![TabChange::Remove { sheet_id }]) {
            Ok(undo) => LastMove::Moved(MovedObjects {
                previous: undo.clone(),
                not_restored_by_moving_back: undo,
                ..MovedObjects::default()
            }),
            Err(refusal) => LastMove::Refused(refusal.into()),
        };
    }

    fn merges_across_frozen_lines(
        &self,
        moved: &MovedObjects,
        sheets: [SheetHandle; 2],
    ) -> Vec<ObjectKey> {
        let crosses = |key: &ObjectKey| {
            let Some(DocumentObject::Merge(merge)) = self.document.objects().object(key) else {
                return false;
            };

            sheets.into_iter().any(|sheet| {
                let is_there = self.sheet_id(sheet).is_some_and(|id| key.is_on(id));
                let frozen = self.frozen.get(sheet.index());
                is_there && frozen.is_some_and(|&lines| is_across(merge.area.area(), lines))
            })
        };

        let changed = moved.previous.iter().map(|(key, _)| key);
        changed.filter(|key| crosses(key)).cloned().collect()
    }

    fn follow(
        &mut self,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        sheet_by_name: &FxHashMap<String, SheetHandle>,
        sheet_names: &[String],
    ) -> bool {
        self.last_move = LastMove::Untouched;

        let followed = self.with_moved_cells(sheets, cells, |objects, moved| {
            let formulas = ObjectFormulas {
                sheet_by_name,
                sheet_names,
                sheet_ids: &objects.sheet_ids,
            };
            let outcome =
                objects
                    .document
                    .move_objects(moved, ObjectChanges::default(), &formulas)?;
            if matches!(cells, ObjectMove::Shift(_)) {
                return Ok(outcome);
            }

            let mut across = objects.merges_across_frozen_lines(&outcome, sheets);
            let Some(merge) = across.pop() else {
                return Ok(outcome);
            };

            objects.document.take_back_objects(outcome);
            if !matches!(cells, ObjectMove::MoveLines(_, MadeBy::Peer)) {
                return Err(DocumentRefusal::Object(ObjectRefusal::TearsMerge(merge)));
            }

            across.push(merge);
            let removed = across.into_iter().map(ObjectChange::Remove).collect();
            let formulas = ObjectFormulas {
                sheet_by_name,
                sheet_names,
                sheet_ids: &objects.sheet_ids,
            };
            objects.document.move_objects(
                moved,
                ObjectChanges::new(removed).unwrap_or_default(),
                &formulas,
            )
        });

        match followed {
            // A sheet without an id has no objects.
            None => true,
            Some(Ok(outcome)) => {
                self.last_move = LastMove::Moved(outcome);
                true
            }
            Some(Err(refusal)) => {
                self.last_move = LastMove::Refused(refusal.into());
                false
            }
        }
    }

    /// `None` when a sheet has no id, or for an order that isn't one of the rows.
    fn with_moved_cells<T>(
        &mut self,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        act: impl FnOnce(&mut Self, &MovedCells<'_>) -> T,
    ) -> Option<T> {
        let source = self.sheet_id(sheets[0])?.clone();
        let target = self.sheet_id(sheets[1])?.clone();

        Some(match cells {
            ObjectMove::Shift(shift) => act(self, &MovedCells::on_sheet(&source, shift)),
            ObjectMove::MoveLines(moved, made_by) => {
                let shift = Shift::Lines(LineShift::Move(moved));
                act(self, &MovedCells::on_sheet(&source, shift).made_by(made_by))
            }
            ObjectMove::ShiftPart(part, last_cell) => {
                let moved = MovedCells::on_sheet(&source, Shift::Part(part));
                act(self, &moved.ending_at(last_cell))
            }
            ObjectMove::Cut(cut) => act(self, &MovedCells::cut(&source, &target, cut)),
            ObjectMove::Sort(area, order) => {
                let rows = SortedRows::new(area, &RowOrder::from_permutation(order.to_vec())?)?;
                act(self, &MovedCells::sort(&source, &rows))
            }
        })
    }
}

const fn is_across(area: Area, (frozen_rows, frozen_columns): (u32, u32)) -> bool {
    let (first, last) = (area.first(), area.last());
    let crosses_rows = first.row.index() < frozen_rows && frozen_rows <= last.row.index();
    let crosses_columns = first.col.index() < frozen_columns && frozen_columns <= last.col.index();

    crosses_rows || crosses_columns
}
