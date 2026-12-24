//! Notes, links, merges and the other objects of the workbook. The document
//! holds them; the engine tells it when cells move, before it moves them.

use super::object_formulas::ObjectFormulas;
use super::*;
use crate::families::{is_loaded, request, Module};
use crate::formula_rewrite::shift_from;
use crate::formula_slots::FormulaBits;
use crate::spill::SpillRange;
use sheetwrite_base::{Axis, CellPos, Cut, LineMove, LineShift, PartShift, Shift};
use sheetwrite_document::{
    change_answer, document_as_changes, from_json_with, move_answer, objects_answer,
    refusal_answer, shifted_areas, to_json, ChangeError, Document, DocumentObject, DocumentRefusal,
    MadeBy, MovedCells, MovedObjects, ObjectChange, ObjectChanges, ObjectKey, ObjectRefusal,
    ObjectScope, ObjectType, OnDemandCode, RecordError, RowOrder, SheetId, SheetName,
    SheetVisibility, SortedRows, Tab, TabChange,
};

/// The host sends the names of sheets and the frozen rows and columns, until the
/// document holds the tabs and settings that people see.
#[derive(Debug, Default)]
pub(crate) struct WorkbookObjects {
    document: Document,
    /// The frozen rows and columns by sheet handle.
    frozen: Vec<(u32, u32)>,
    last_move: LastMove,
    /// Where merges and protected ranges came or went since the last calculation.
    /// The spills there run again.
    pub(in crate::store) moved_obstacles: Vec<(SheetId, DirtyRect)>,
}

/// The objects that no spill covers. Rules do it too; the host still holds them.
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

fn areas_of_obstacle(object: &DocumentObject) -> Vec<Area> {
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

const fn spill_holder_cell(object: &DocumentObject) -> Option<CellKey> {
    if let DocumentObject::SpillHolder(holder) = object {
        Some((holder.cell.row.index(), holder.cell.col.index()))
    } else {
        None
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
    /// The formulas with a [`sheetwrite_document::SpillHolder`], and the cells that
    /// have one but no formula any more.
    pub(crate) fn spill_holders(&self) -> (FormulaBits, Vec<AbsCellKey>) {
        let mut marked = FormulaBits::default();
        let mut without_formula = Vec::new();
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            let Some(id) = self.tabs.id(sheet) else {
                continue;
            };
            let scope = ObjectScope::Sheet(id.clone());
            let holders = self.objects.document.objects();
            let cells = holders
                .iter(&scope, ObjectType::SpillHolder)
                .filter_map(spill_holder_cell);
            for cell in cells {
                match data.formulas.id(cell) {
                    Some(formula) => _ = marked.insert(formula),
                    None => without_formula.push(AbsCellKey::from_local(sheet, cell)),
                }
            }
        }
        (marked, without_formula)
    }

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

    fn objects_changed(&mut self, undo: &ObjectChanges) {
        self.spill_holders_changed(undo);
        self.objects.note_obstacles(undo);
    }

    /// Has the spills run again that new or removed marks can move, given what `undo`
    /// says of them.
    #[inline(never)]
    fn spill_holders_changed(&mut self, undo: &ObjectChanges) {
        for (key, before) in undo.iter() {
            let ObjectScope::Sheet(sheet_id) = &key.scope else {
                continue;
            };
            let Some(sheet) = self.tabs.with_id(sheet_id) else {
                continue;
            };
            let data = &mut self.sheets[sheet];
            let now = self.objects.document.objects().object(key);
            let ranges = [before, now]
                .into_iter()
                .flatten()
                .filter_map(spill_holder_cell)
                .filter_map(|cell| data.spill.attempt(cell));
            for range in ranges {
                data.formulas.mark_dirty_rect(range.rect());
            }
        }
    }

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
            Ok(undo) => {
                self.objects_changed(&undo);
                change_answer(&undo)
            }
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
        let Some(sheet_id) = self.tabs.id(SheetHandle::from_raw(sheet)) else {
            return false;
        };

        self.objects
            .document
            .open_notes(sheet_id, first_id, cells, texts, shown)
    }

    /// Adds the merges of a sheet that is opened, see [`Document::open_merges`].
    pub fn open_merges(&mut self, sheet: u32, first_id: u32, areas: &[u32]) -> bool {
        let Some(sheet_id) = self.tabs.id(SheetHandle::from_raw(sheet)) else {
            return false;
        };

        self.objects.document.open_merges(sheet_id, first_id, areas)
    }

    /// Marks the holders of spills on a sheet that is opened, see [`Document::open_spill_holders`].
    pub(crate) fn open_spill_holders(&mut self, sheet: SheetHandle, cells: &[CellKey]) -> bool {
        let Some(sheet_id) = self.tabs.id(sheet) else {
            return false;
        };

        self.objects.document.open_spill_holders(sheet_id, cells)
    }

    /// The objects of one type on a sheet as a JSON list; `None` for a type or a
    /// sheet that doesn't exist.
    #[must_use]
    pub fn sheet_objects(&self, sheet: u32, object_type: &str) -> Option<String> {
        let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
        objects_answer(&self.objects.document, Some(sheet_id), object_type)
    }

    /// Where the objects of a list are after an edit that only shifted them, four
    /// numbers each: first row and column, last row and column. `None` when they
    /// need more than that; [`Self::sheet_objects`] has everything.
    #[must_use]
    pub fn sheet_object_areas(&self, sheet: u32, object_type: &str) -> Option<Vec<u32>> {
        let sheet_id = self.tabs.id(SheetHandle::from_raw(sheet))?;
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
        self.objects.follow(&self.tabs, sheets, cells)
    }

    /// Changes objects together, or none of them. Returns what undoes it.
    pub(crate) fn change_document_objects(
        &mut self,
        changes: ObjectChanges,
    ) -> Result<ObjectChanges, DocumentRefusal> {
        let undo = self.objects.document.change(changes.into())?.objects;
        self.objects_changed(&undo);
        Ok(undo)
    }

    /// The objects that moving the cells back doesn't restore after the last move;
    /// `None` when it restores all.
    pub(crate) fn take_objects_back(&mut self) -> Option<ObjectChanges> {
        match std::mem::take(&mut self.objects.last_move) {
            LastMove::Moved(moved) => {
                let objects = moved.not_restored_by_moving_back;
                (!objects.is_empty()).then_some(objects)
            }
            LastMove::Untouched | LastMove::Refused(_) => None,
        }
    }

    /// Why an object refused the last move, if one did.
    pub(crate) fn take_objects_refusal(&mut self) -> Option<DocumentRefusal> {
        match std::mem::take(&mut self.objects.last_move) {
            LastMove::Refused(ChangeError::Refused(refusal)) => Some(refusal),
            LastMove::Refused(ChangeError::Unreadable(_))
            | LastMove::Untouched
            | LastMove::Moved(_) => None,
        }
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
    pub(super) const fn object_formulas(&self) -> ObjectFormulas<'_> {
        ObjectFormulas { tabs: &self.tabs }
    }
}

impl WorkbookObjects {
    /// Notes where the changed merges and protected ranges are, and where they
    /// were by `previous`.
    fn note_obstacles(&mut self, previous: &ObjectChanges) {
        for (key, before) in previous.iter() {
            let ObjectScope::Sheet(sheet_id) = &key.scope else {
                continue;
            };
            if !OBSTACLES.contains(&key.object_type) {
                continue;
            }

            let now = self.document.objects().object(key);
            for area in before.into_iter().chain(now).flat_map(areas_of_obstacle) {
                self.moved_obstacles.push((sheet_id.clone(), rect_of(area)));
            }
        }
    }

    /// Notes the whole sheets on which inserted or removed lines moved some.
    fn note_shifted_obstacles(&mut self, moved: &MovedObjects) {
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

    /// Gives the sheet that had the id `earlier` this id and name. Returns `false`,
    /// changing nothing, for ones that another sheet has.
    pub(crate) fn name_sheet(
        &mut self,
        sheet_id: &SheetId,
        earlier: Option<&SheetId>,
        name: &str,
    ) -> bool {
        let sheet_name = SheetName::kept(name);

        let tabs = self.document.tabs();
        let mut changes = Vec::new();
        if tabs.tab(sheet_id).is_some() {
            changes.push(TabChange::Rename {
                sheet_id: sheet_id.clone(),
                name: sheet_name,
            });
        } else {
            let mut place = tabs.as_slice().len();
            if let Some(replaced_id) = earlier {
                place -= 1;
                changes.push(TabChange::Remove {
                    sheet_id: replaced_id.clone(),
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

        self.change_tabs(changes).is_ok()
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
    pub(crate) fn remove_sheet(&mut self, sheet_id: SheetId) {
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
        tabs: &Tabs,
        moved: &MovedObjects,
        sheets: [SheetHandle; 2],
    ) -> Vec<ObjectKey> {
        let crosses = |key: &ObjectKey| {
            let Some(DocumentObject::Merge(merge)) = self.document.objects().object(key) else {
                return false;
            };

            sheets.into_iter().any(|sheet| {
                let is_there = tabs.id(sheet).is_some_and(|id| key.is_on(id));
                let frozen = self.frozen.get(sheet.index());
                is_there && frozen.is_some_and(|&lines| is_across(merge.area.area(), lines))
            })
        };

        let changed = moved.previous.iter().map(|(key, _)| key);
        changed.filter(|key| crosses(key)).cloned().collect()
    }

    fn follow(&mut self, tabs: &Tabs, sheets: [SheetHandle; 2], cells: ObjectMove<'_>) -> bool {
        self.last_move = LastMove::Untouched;

        let formulas = ObjectFormulas { tabs };
        let followed = self.with_moved_cells(tabs, sheets, cells, |objects, moved| {
            let outcome =
                objects
                    .document
                    .move_objects(moved, ObjectChanges::default(), &formulas)?;
            if matches!(cells, ObjectMove::Shift(_)) {
                return Ok(outcome);
            }

            let mut across = objects.merges_across_frozen_lines(tabs, &outcome, sheets);
            let Some(merge) = across.pop() else {
                return Ok(outcome);
            };

            objects.document.take_back_objects(outcome);
            if !matches!(cells, ObjectMove::MoveLines(_, MadeBy::Peer)) {
                return Err(DocumentRefusal::Object(ObjectRefusal::TearsMerge(merge)));
            }

            across.push(merge);
            let removed = across.into_iter().map(ObjectChange::Remove).collect();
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
                self.note_obstacles(&outcome.previous);
                self.note_shifted_obstacles(&outcome);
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
        tabs: &Tabs,
        sheets: [SheetHandle; 2],
        cells: ObjectMove<'_>,
        act: impl FnOnce(&mut Self, &MovedCells<'_>) -> T,
    ) -> Option<T> {
        let source = tabs.id(sheets[0])?;
        let target = tabs.id(sheets[1])?;

        Some(match cells {
            ObjectMove::Shift(shift) => act(self, &MovedCells::on_sheet(source, shift)),
            ObjectMove::MoveLines(moved, made_by) => {
                let shift = Shift::Lines(LineShift::Move(moved));
                act(self, &MovedCells::on_sheet(source, shift).made_by(made_by))
            }
            ObjectMove::ShiftPart(part, last_cell) => {
                let moved = MovedCells::on_sheet(source, Shift::Part(part));
                act(self, &moved.ending_at(last_cell))
            }
            ObjectMove::Cut(cut) => act(self, &MovedCells::cut(source, target, cut)),
            ObjectMove::Sort(area, order) => {
                let rows = SortedRows::new(area, &RowOrder::from_permutation(order.to_vec())?)?;
                act(self, &MovedCells::sort(source, &rows))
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
