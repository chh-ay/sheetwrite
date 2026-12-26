//! Edits of notes, links and the other objects of a workbook.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::allowed_change::{AllowedChange, AskedCells, EditedObject, OpenCells};
use crate::edits::edit::{unreadable, GivenObject, NamedObject};
use crate::edits::plan::Planner;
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
pub(super) struct ObjectPlace {
    sheet: Option<EditedSheet>,
    scope: ObjectScope,
}

impl ObjectPlace {
    pub(super) fn on_sheet(sheet: EditedSheet) -> Self {
        let scope = ObjectScope::Sheet(sheet.sheet_id.clone());
        Self {
            sheet: Some(sheet),
            scope,
        }
    }
}

impl Planner<'_> {
    pub(super) fn set_object(&mut self, given: GivenObject) -> Result<(), Refusal> {
        if given.object_type == ObjectType::Merge {
            let message = "A merge also changes what its cells hold.";
            let problem = Problem::new(ProblemCode::InvalidEdit, message);
            return Err(Box::new(problem.with_hint("Use mergeCells.")));
        }

        let place = self.place_of_object(given.sheet_name.as_deref(), given.object_type)?;
        let Some(id) = given.id else {
            let id = self.workbook.new_object_id();
            let object = DocumentObject::read_new(given.object_type, &id, &given.fields)
                .map_err(|error| self.unreadable_object("", &error))?;

            check_kept_content(None, &object)?;
            check_cells(place.sheet.as_ref(), &object)?;
            return self.put_object(&place, &id, EditedObject::New(object));
        };

        let before = self.object(&place, given.object_type, id)?;
        let patch = ObjectPatch::read(place.scope.clone(), &before, &given.fields)
            .map_err(|error| self.unreadable_object(".object", &error))?;

        if patch.changes_nothing_in(&before) {
            let message = "The object already is like this.";
            self.report(Problem::new(ProblemCode::NoChange, message).about(named(&before)));
            return Ok(());
        }

        check_kept_content(Some(&before), patch.whole())?;
        check_cells(place.sheet.as_ref(), patch.whole())?;
        let id = before.id().clone();
        self.put_object(&place, &id, EditedObject::Changed { before, patch })
    }

    /// A cell has at most one validation rule, so the others lose the cells, as when it is
    /// set in Excel's dialog.
    fn put_object(
        &mut self,
        place: &ObjectPlace,
        id: &ObjectId,
        object: EditedObject,
    ) -> Result<(), Refusal> {
        let is_rule = object.object_type() == ObjectType::ValidationRule;
        let open = self.keep_object(place, object);
        if is_rule {
            let cells: Vec<_> = open.iter().map(AskedCells::Content).collect();
            self.take_cells(&cells, ObjectType::ValidationRule, |other| other.id() == id)?;
        }

        Ok(())
    }

    pub(super) fn remove_object(&mut self, named: NamedObject) -> Result<(), Refusal> {
        let place = self.place_of_object(named.sheet_name.as_deref(), named.object_type)?;
        let before = self.object(&place, named.object_type, named.id)?;

        self.keep_object(&place, EditedObject::Removed(before));
        Ok(())
    }

    /// Returns the cells of the object whose locks were asked, none when they refuse it.
    pub(super) fn keep_object(
        &mut self,
        place: &ObjectPlace,
        object: EditedObject,
    ) -> Vec<OpenCells> {
        let given = &self.options.permissions;
        match AllowedChange::object(place.sheet.as_ref(), object, self.workbook, given) {
            Ok(allowed) => {
                self.list.changes.push(allowed.change);
                allowed.open
            }
            Err(problems) => {
                self.refuse(problems);
                Vec::new()
            }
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
        let place = sheet.map_or(
            ObjectPlace {
                sheet: None,
                scope: ObjectScope::Workbook,
            },
            ObjectPlace::on_sheet,
        );

        if object_type.can_be_on(&place.scope) {
            return Ok(place);
        }

        let (message, hint) = if place.sheet.is_some() {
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

/// Nobody here can check what a file had, so no edit makes or changes it.
fn check_kept_content(
    before: Option<&DocumentObject>,
    after: &DocumentObject,
) -> Result<(), Refusal> {
    if before.and_then(DocumentObject::from_file) == after.from_file() {
        return Ok(());
    }

    let message = "Only opening a file brings content that Sheetwrite doesn't read.";
    Err(Box::new(Problem::new(ProblemCode::InvalidEdit, message)))
}

/// An object can reach past the last cell of a sheet, as a whole column does, but it has
/// to start before it.
fn check_cells(sheet: Option<&EditedSheet>, object: &DocumentObject) -> Result<(), Refusal> {
    let Some(own) = sheet else {
        return Ok(());
    };

    let mut outside: Option<Area> = None;
    for_each_area(object, &mut |area| {
        if !own.cells.contains(area.first()) {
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
