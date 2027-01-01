//! Merging cells, with the result that Excel gives.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::allowed_change::{AskedCells, EditedObject, WritableCells};
use crate::edits::edit::EditAction;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{allowed, check_no_cell_twice, no_answer, without_unused_lines, Planner};
use crate::edits::target::{sheet_of, Refusal, Target};
use crate::edits::workbook::EditedSheet;
use crate::ids::SheetId;
use crate::merge::{Merge, MergeArea};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::{Problem, ProblemCode};

impl Planner<'_> {
    pub(super) fn merge_cells(&mut self, address: &A1Reference) -> Result<(), Refusal> {
        let sheet = sheet_of(self.workbook, address)?;
        check_no_cell_twice(address)?;

        // Two areas can grow from the same merge. Then they become one.
        let mut grown: Vec<GrownArea> = Vec::new();
        for &named in address.areas() {
            if !sheet.whole.covers(named) {
                let message = format!("{address} reaches past the end of the sheet.");
                let problem = Problem::new(ProblemCode::OutsideSheet, message);
                return Err(Box::new(problem.at(address.clone())));
            }

            let mut merges = self.merges_grown_from(&sheet.sheet_id, named);
            while let Some(met) = grown
                .iter()
                .position(|other| other.area.intersects(merges.area))
            {
                let joined = merges.area.around(grown.remove(met).area);
                merges = self.merges_grown_from(&sheet.sheet_id, joined);
            }
            grown.push(merges);
        }

        for merges in grown {
            let is_merged = |merge: &Merge| merge.area.area() == merges.area;
            match MergeArea::new(merges.area) {
                Some(merged) if !merges.inside.iter().any(is_merged) => {
                    self.merge(&sheet, merged, merges.inside)?;
                }
                _ => {
                    let message = format!("There is nothing to merge in {address}.");
                    self.report(Problem::new(ProblemCode::NoChange, message).at(address.clone()));
                }
            }
        }

        Ok(())
    }

    /// A merge that sticks out of the area makes it larger, and can then meet others.
    fn merges_grown_from(&self, sheet_id: &SheetId, named: Area) -> GrownArea {
        let mut area = named;
        let mut inside: Vec<Merge> = Vec::new();
        // Only the added cells are asked: many merges in a staircase make it larger one by one.
        let mut asked: Option<Area> = None;
        let mut added = vec![named];
        while !added.is_empty() {
            let known = inside.len();
            let on_added = self
                .workbook
                .objects_on(sheet_id, ObjectType::Merge, &added);
            let is_new = |own: &Merge| asked.is_none_or(|all| !own.area.area().intersects(all));
            inside.extend(on_added.into_iter().filter_map(merge).filter(is_new));

            let grown = inside[known..]
                .iter()
                .fold(area, |all, own| all.around(own.area.area()));
            added = grown.without(area);
            asked = Some(area);
            area = grown;
        }

        GrownArea { area, inside }
    }

    fn merge(
        &mut self,
        sheet: &EditedSheet,
        merged: MergeArea,
        merges_inside: Vec<Merge>,
    ) -> Result<(), Refusal> {
        let area = merged.area();
        let target = Target { sheet, area };
        self.check_size(&target)?;

        let open = self.ask_locks(&target).open();
        if !open.iter().any(|cells| cells.area() == area) {
            // Only a part could be merged. The refusal is reported already.
            return Ok(());
        }

        let place = ObjectPlace::on_sheet(sheet.clone());
        for cells in self.writable(&target, open)? {
            self.check_loaded(&target, cells.open().cells())?;
            for old in &merges_inside {
                self.keep_object(
                    &place,
                    EditedObject::Removed(DocumentObject::Merge(old.clone())),
                );
            }
            self.leave_one_cell(&target, &place, merged, &cells)?;
        }

        let id = self.workbook.new_object_id();
        let new = Merge { id, area: merged };
        self.keep_object(&place, EditedObject::New(DocumentObject::Merge(new)));
        Ok(())
    }

    /// Everything is decided on the cells as they are, so the others go first, and then the
    /// content that stays moves to the corner.
    fn leave_one_cell(
        &mut self,
        target: &Target<'_>,
        place: &ObjectPlace,
        merged: MergeArea,
        cells: &WritableCells,
    ) -> Result<(), Refusal> {
        let corner = merged.first();
        let sheet_id = &target.sheet.sheet_id;
        let at_corner = Area::new(corner, corner);
        // Recorded in Excel: a note in the corner counts as content, so nothing moves there.
        let corner_notes = self
            .workbook
            .objects_on(sheet_id, ObjectType::Note, &[at_corner]);
        let first_content = self.workbook.first_content(cells.open().cells());
        let kept = if corner_notes.is_empty() {
            first_content.unwrap_or(corner)
        } else {
            corner
        };
        let reference = target.reference(merged.area());
        let staying = [corner, kept].map(|at| Area::new(at, at));
        let covered = merged.area().without_all(&staying);
        let parts_of = |areas: &[Area]| {
            let parts = areas.iter();
            parts
                .map(|&area| allowed(cells.part(area), &reference))
                .collect::<Result<Vec<_>, _>>()
        };
        let parts = parts_of(&covered)?;

        // A note never moves along.
        let beside_corner = merged.area().without(at_corner);
        self.remove_objects_on(target.sheet, place, ObjectType::Note, &beside_corner);
        let open: Vec<_> = parts
            .iter()
            .map(|part| AskedCells::Content(part.open()))
            .collect();
        for object_type in [ObjectType::ValidationRule, ObjectType::ConditionalFormat] {
            self.take_cells(&open, object_type, |_| false)?;
        }
        // One that is on other cells of the merge too leaves the corner as well.
        self.take_cells(
            &[AskedCells::Content(cells.open())],
            ObjectType::Link,
            |link| {
                let mut is_covered = false;
                for_each_area(link, &mut |own| {
                    is_covered |= covered.iter().any(|area| area.intersects(own));
                });
                !is_covered
            },
        )?;

        // Objects can be on cells of a whole row that the sheet doesn't store, but no content.
        let stored = without_unused_lines(merged.area(), target.sheet.stored);
        let mut is_written = false;
        for part in parts_of(&stored.without_all(&staying))? {
            let styles = self
                .workbook
                .styles_after(part.open().cells(), None)
                .map_err(|reason| no_answer(EditAction::MergeCells, reason))?;
            if !styles.changes_nothing() {
                let plain = allowed(part.restyle_along(styles), &reference)?;
                self.list.changes.push(plain);
                is_written = true;
            }
            if self.workbook.first_content(part.open().cells()).is_some() {
                self.list.changes.push(part.clear());
                is_written = true;
            }
        }

        if kept != corner {
            let moved = allowed(cells.move_cell(kept, corner), &reference)?;
            self.list.changes.push(moved);
            is_written = true;
        }
        if is_written {
            self.list.written_cells.push(reference);
        }
        Ok(())
    }

    /// For objects that go whole, also when only some of their cells are named. Returns whether
    /// there was one.
    pub(super) fn remove_objects_on(
        &mut self,
        sheet: &EditedSheet,
        place: &ObjectPlace,
        object_type: ObjectType,
        cells: &[Area],
    ) -> bool {
        let objects = self
            .workbook
            .objects_on(&sheet.sheet_id, object_type, cells);
        let has_objects = !objects.is_empty();
        for object in objects {
            self.keep_object(place, EditedObject::Removed(object));
        }

        has_objects
    }
}

/// An area that no merge sticks out of, with the merges in it.
struct GrownArea {
    area: Area,
    inside: Vec<Merge>,
}

fn merge(object: DocumentObject) -> Option<Merge> {
    if let DocumentObject::Merge(own) = object {
        Some(own)
    } else {
        None
    }
}
