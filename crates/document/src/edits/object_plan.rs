//! Edits of notes, links and the other objects of a workbook.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::allowed_change::{AllowedChange, EditedObject};
use crate::edits::edit::{unreadable, GivenObject, NamedObject};
use crate::edits::plan::{area_of_sheet, Planner};
use crate::edits::target::{sheet_called, Refusal};
use crate::edits::workbook::EditedSheet;
use crate::ids::{ObjectId, ObjectScope};
use crate::object::change::ObjectKey;
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::for_each_area;
use crate::problem::{Problem, ProblemCode, ProblemObject};
use crate::record::RecordError;

/// Where an object belongs. It has no sheet if it belongs to the workbook.
struct ObjectPlace {
    sheet: Option<EditedSheet>,
    scope: ObjectScope,
}

impl Planner<'_> {
    pub(super) fn set_object(&mut self, given: GivenObject) -> Result<(), Refusal> {
        let place = self.place_of_object(given.sheet_name.as_deref(), given.object_type)?;
        let Some(id) = given.id else {
            let id = self.workbook.new_object_id();
            let object = DocumentObject::read_new(given.object_type, &id, &given.fields)
                .map_err(|error| self.unreadable_object("", &error))?;

            check_action(None, Some(&object))?;
            check_cells(place.sheet.as_ref(), &object)?;
            self.keep_object(&place, EditedObject::New(object));
            return Ok(());
        };

        let before = self.object(&place, given.object_type, id)?;
        let patch = ObjectPatch::read(place.scope.clone(), &before, &given.fields)
            .map_err(|error| self.unreadable_object(".object", &error))?;

        if patch.changes_nothing_in(&before) {
            let message = "The object already is like this.";
            self.report(Problem::new(ProblemCode::NoChange, message).about(named(&before)));
            return Ok(());
        }

        check_action(Some(&before), Some(patch.whole()))?;
        check_cells(place.sheet.as_ref(), patch.whole())?;
        self.keep_object(&place, EditedObject::Changed { before, patch });
        Ok(())
    }

    pub(super) fn remove_object(&mut self, named: NamedObject) -> Result<(), Refusal> {
        let place = self.place_of_object(named.sheet_name.as_deref(), named.object_type)?;
        let before = self.object(&place, named.object_type, named.id)?;

        check_action(Some(&before), None)?;
        self.keep_object(&place, EditedObject::Removed(before));
        Ok(())
    }

    fn keep_object(&mut self, place: &ObjectPlace, object: EditedObject) {
        let given = &self.options.permissions;
        match AllowedChange::object(place.sheet.as_ref(), object, self.workbook, given) {
            Ok(allowed) => self.list.changes.push(allowed),
            Err(problems) => self.refuse(problems),
        }
    }

    fn place_of_object(
        &self,
        sheet_name: Option<&str>,
        object_type: ObjectType,
    ) -> Result<ObjectPlace, Refusal> {
        let sheet = sheet_name
            .map(|name| sheet_called(self.workbook, name))
            .transpose()?;
        let scope = sheet.as_ref().map_or(ObjectScope::Workbook, |own| {
            ObjectScope::Sheet(own.sheet_id.clone())
        });

        if object_type.can_be_on(&scope) {
            return Ok(ObjectPlace { sheet, scope });
        }

        let (message, hint) = if sheet.is_some() {
            (
                "The object belongs to the workbook, not to a sheet.",
                "Leave out sheetName.",
            )
        } else {
            ("The object needs a sheet.", "Name its sheet in sheetName.")
        };
        Err(Box::new(
            Problem::new(ProblemCode::InvalidEdit, message).with_hint(hint),
        ))
    }

    fn object(
        &self,
        place: &ObjectPlace,
        object_type: ObjectType,
        id: ObjectId,
    ) -> Result<DocumentObject, Refusal> {
        let key = ObjectKey {
            scope: place.scope.clone(),
            object_type,
            id,
        };

        self.workbook.object(&key).ok_or_else(|| {
            let message = "There is no such object.";
            Box::new(
                Problem::new(ProblemCode::ObjectNotFound, message).about(ProblemObject {
                    object_type,
                    id: key.id,
                    name: None,
                }),
            )
        })
    }

    /// `field` leads from the edit to what was read.
    fn unreadable_object(&self, field: &str, error: &RecordError) -> Refusal {
        Box::new(unreadable(
            &format!("edits[{}]{field}", self.list.edit_index()),
            error,
        ))
    }
}

/// Refuses what only an action of its own can do, because cells change along with it.
fn check_action(
    before: Option<&DocumentObject>,
    after: Option<&DocumentObject>,
) -> Result<(), Refusal> {
    let table = |object: Option<&DocumentObject>| match object {
        Some(DocumentObject::Table(table)) => Some(table.clone()),
        _ => None,
    };

    let (message, hint) = match (table(before), table(after)) {
        (None, None) => return Ok(()),
        (None, Some(_)) => (
            "A new table writes its header cells too.",
            "Use createTable.",
        ),
        (Some(_), None) => (
            "Removing a table changes the formulas that read it.",
            "Use tableToCells, or delete the cells of the table.",
        ),
        (Some(old), Some(new)) => {
            if old.area != new.area {
                ("The area of a table can't be set here.", "Use resizeTable.")
            } else if (old.hides_header, old.has_totals) != (new.hides_header, new.has_totals) {
                (
                    "The header and totals rows of a table can't be set here.",
                    "Use setTableRows.",
                )
            } else if old.columns != new.columns {
                (
                    "The columns of a table can't be set here.",
                    "Write the header cells, or use resizeTable.",
                )
            } else if old.sort_keys != new.sort_keys {
                ("The order of a table can't be set here.", "Use sortRows.")
            } else {
                return Ok(());
            }
        }
    };

    Err(Box::new(
        Problem::new(ProblemCode::InvalidEdit, message).with_hint(hint),
    ))
}

/// An object can reach past the last cell of a sheet, as a whole column does, but it has
/// to start before it.
fn check_cells(sheet: Option<&EditedSheet>, object: &DocumentObject) -> Result<(), Refusal> {
    let Some(own) = sheet else {
        return Ok(());
    };

    let cells = area_of_sheet(own.size);
    let mut outside: Option<Area> = None;
    for_each_area(object, &mut |area| {
        if !cells.is_some_and(|all| all.contains(area.first())) {
            outside.get_or_insert(area);
        }
    });

    outside.map_or(Ok(()), |area| {
        let reference = A1Reference::new(Some(&own.name), area);
        let message = format!("{reference} is outside the sheet.");
        Err(Box::new(
            Problem::new(ProblemCode::OutsideSheet, message).at(reference),
        ))
    })
}

fn named(object: &DocumentObject) -> ProblemObject {
    ProblemObject {
        object_type: object.object_type(),
        id: object.id().clone(),
        name: None,
    }
}
