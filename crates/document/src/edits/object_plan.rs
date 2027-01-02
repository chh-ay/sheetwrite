//! Edits of notes, links and the other objects of a workbook.

use sheetwrite_base::Area;

use crate::address::A1Reference;
use crate::edits::edit::{GivenObject, NamedObject};
use crate::edits::locks::allowed_change::{AllowedChange, AskedCells, EditedObject, OpenCells};
use crate::edits::new_table_plan::given_table_name;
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
use crate::table::Table;
use crate::unreadable::unreadable;

/// Where an object belongs. It has no sheet if it belongs to the workbook.
pub(super) struct ObjectPlace {
    sheet: Option<EditedSheet>,
    scope: ObjectScope,
}

impl ObjectPlace {
    pub(super) fn scope(&self) -> ObjectScope {
        self.scope.clone()
    }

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

            check_action(None, Some(&object))?;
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

        check_action(Some(&before), Some(patch.whole()))?;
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
            let is_other = |other: &DocumentObject, _: &crate::SheetArea| other.id() != id;
            self.take_cells(&cells, ObjectType::ValidationRule, is_other)?;
        }

        Ok(())
    }

    pub(super) fn remove_object(&mut self, named: NamedObject) -> Result<(), Refusal> {
        let place = self.place_of_object(named.sheet_name.as_deref(), named.object_type)?;
        let before = self.object(&place, named.object_type, named.id)?;

        check_action(Some(&before), None)?;
        self.keep_object(&place, EditedObject::Removed(before));
        Ok(())
    }

    /// Returns the cells that the object is on afterwards, none when their locks refuse it.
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

    pub(super) fn place_of_object(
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

    pub(super) fn object(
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
    pub(super) fn unreadable_object(&self, field: &str, error: &RecordError) -> Refusal {
        Box::new(unreadable(
            ProblemCode::InvalidEdit,
            &format!("edits[{}]{field}", self.list.edit_index()),
            "an object",
            error,
        ))
    }
}

/// Refuses what only an action of its own can do, because cells change along with it.
fn check_action(
    before: Option<&DocumentObject>,
    after: Option<&DocumentObject>,
) -> Result<(), Refusal> {
    let old_query = before.and_then(DocumentObject::saved_query);
    let new_query = after.and_then(DocumentObject::saved_query);
    if new_query.is_some_and(|query| query.names_other_columns(old_query)) {
        let problem = Problem::new(
            ProblemCode::InvalidEdit,
            "The columns of a query's table can't be set here.",
        );
        let hint = "Leave output.columns as it is: a refresh sets it.";
        return Err(Box::new(problem.with_hint(hint)));
    }

    let (message, hint) = match (before, after) {
        (Some(DocumentObject::Table(old)), Some(DocumentObject::Table(new))) => {
            if let Some(reason) = why_not_set(old, new) {
                reason
            } else if old.name == new.name {
                return Ok(());
            } else {
                return given_table_name(new.name.as_str()).map(|_| ());
            }
        }
        (None, Some(DocumentObject::Table(_))) => (
            "A new table writes its header cells too.",
            "Use createTable.",
        ),
        (Some(DocumentObject::Table(_)), None) => (
            "Removing a table changes the formulas that read it.",
            "Use tableToCells, or delete the cells of the table.",
        ),
        _ => return Ok(()),
    };

    Err(Box::new(
        Problem::new(ProblemCode::InvalidEdit, message).with_hint(hint),
    ))
}

/// The message and the hint if another edit has to make the change, because it changes cells
/// or formulas too.
fn why_not_set(old: &Table, new: &Table) -> Option<(&'static str, &'static str)> {
    // Every field is named, so that a new one doesn't compile until somebody decides.
    let Table {
        id: _,
        // Judged by `given_table_name`.
        name: _,
        area,
        hides_header,
        has_totals,
        had_totals,
        columns,
        last_removed_number,
        style: _,
        filter: _,
        sort_keys,
    } = old;

    if *area != new.area {
        return Some(("The area of a table can't be set here.", "Use resizeTable."));
    }
    if (*hides_header, *has_totals, *had_totals)
        != (new.hides_header, new.has_totals, new.had_totals)
    {
        return Some((
            "The header and totals rows of a table can't be set here.",
            "Use setTableRows.",
        ));
    }
    if *columns != new.columns || *last_removed_number != new.last_removed_number {
        return Some((
            "The columns of a table can't be set here.",
            "Write the header cells, or use resizeTable.",
        ));
    }
    (*sort_keys != new.sort_keys)
        .then_some(("The order of a table can't be set here.", "Use sortRows."))
}

/// An object can reach past the last cell of a sheet, as a whole column does, but it has
/// to start before it.
fn check_cells(sheet: Option<&EditedSheet>, object: &DocumentObject) -> Result<(), Refusal> {
    let Some(own) = sheet else {
        return Ok(());
    };

    let mut outside: Option<Area> = None;
    for_each_area(object, &mut |area| {
        if !own.whole.contains(area.first()) {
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
