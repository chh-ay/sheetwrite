//! A whole document without its cells, as JSON: what is there, not what was changed. Every
//! document comes in through it, whoever has read the file.

use std::collections::BTreeSet;

use sheetwrite_base::{Area, Axis, CellPos, JsonReader};

use crate::address::A1Reference;
use crate::document::DocumentChanges;
use crate::ids::{ObjectScope, SheetId};
use crate::object::change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::{
    decimal_number, from_json_with, record, whole_number, write_list, Fields, Input, ObjectWriter,
    OnDemandCode, Record,
};
use crate::sheet_name::SheetName;
use crate::sheet_settings::SheetSettings;
use crate::style::Style;
use crate::tabs::{SheetVisibility, Tab, TabChange};
use crate::unreadable::unreadable;

/// Raise it after a release with every new field. A writer then gives each document the lowest
/// version that can read it.
pub const DOCUMENT_VERSION: u32 = 1;

const FORM: &str = "an object such as {\"version\":1,\"sheets\":[…]}";

record! {
    DocumentHead {
        version: u32 = "version",
        /// Without it, circular formulas aren't calculated.
        calculation: Option<CircularCalculation> = "calculation",
        /// The first is the plain one. Cells name them by [`crate::StyleId`].
        styles: Several<Style> = "styles",
        /// In the order of their tabs.
        sheets: Several<SheetHead> = "sheets",
        /// Those of the workbook itself, such as its names.
        objects: Several<StatedObject> = "objects",
        /// How many lists of objects come apart from this one.
        object_pieces: Option<u32> = "objectPieces",
        /// Entries of the file that a reader may pass over when it doesn't know them.
        optional: Several<String> = "optional",
    }
}

record! {
    SheetHead {
        sheet_id: SheetId = "sheetId",
        name: SheetName = "name",
        /// Visible without it.
        visibility: Option<SheetVisibility> = "visibility",
        rows: RowCount = "rows",
        columns: ColumnCount = "columns",
        /// Only chooses the storage. Nothing is reserved by it: a file can say anything.
        filled_cells: u32 = "filledCells",
        /// The first cell of each block that has to come.
        cells: Several<CellPos> = "cells",
        /// Rows that the app's source has and the document hasn't. A block can lie in them: its
        /// cells are known, and the rest of their rows isn't.
        rows_to_come: Several<RowRange> = "rowsToCome",
        settings: SheetSettings = "settings",
        objects: Several<StatedObject> = "objects",
    }
}

record! {
    CircularCalculation {
        iterations_max: IterationsMax = "iterationsMax",
        change_max: ChangeMax = "changeMax",
    }
}

record! {
    RowRange {
        first: u32 = "firstIndex",
        last: u32 = "lastIndex",
    }
}

whole_number! { IterationsMax(u16), 1..=32_767 }
decimal_number! { ChangeMax, 0.0..=f64::MAX }
whole_number! { RowCount(u32), 1..=1_048_576 }
whole_number! { ColumnCount(u32), 1..=16_384 }

const _: () = assert!(
    Axis::Row.length() == 1_048_576 && Axis::Column.length() == 16_384,
    "a sheet can have Excel's size"
);

/// A list that is left out when it's empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Several<T>(pub Vec<T>);

impl<T> Default for Several<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Record> Record for Several<T> {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }
        Self(input.list(ObjectChanges::COUNT_MAX))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }

    fn is_left_out(&self) -> bool {
        self.0.is_empty()
    }
}

/// `{"type":"note","object":{…}}`. Its sheet is the one that lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatedObject(pub DocumentObject);

impl Record for StatedObject {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["type", "object"]);
        let object_type: ObjectType = fields.field("type");
        Self(DocumentObject::read_field(&fields, object_type, "object"))
    }

    fn write(&self, out: &mut String) {
        let mut writer = ObjectWriter::open(out);
        writer.field("type", &self.0.object_type());
        self.0.write_field(&mut writer, "object");
        writer.close();
    }
}

impl DocumentHead {
    /// # Errors
    ///
    /// The first thing that is wrong, with its place in the text.
    pub fn from_json(text: &str, code: OnDemandCode) -> Result<Self, Box<Problem>> {
        // Before anything else: a newer document can have fields that nobody knows here.
        if version_in(text).is_some_and(|version| version > DOCUMENT_VERSION) {
            let message = "The document was saved by a newer version of Sheetwrite.".to_owned();
            return Err(Box::new(Problem::new(ProblemCode::NewerDocument, message)));
        }

        let head: Self = from_json_with(text, code).map_err(|error| {
            let place = "document";
            Box::new(unreadable(
                ProblemCode::InvalidDocument,
                place,
                FORM,
                &error,
            ))
        })?;
        match head.fault() {
            None => Ok(head),
            Some(fault) => Err(Box::new(Problem::new(ProblemCode::InvalidDocument, fault))),
        }
    }

    /// Takes out of the head what the document holds from now on. Only an empty document can
    /// take these changes, and it checks them like any others.
    pub fn take_changes(&mut self) -> DocumentChanges {
        let mut changes = DocumentChanges::default();
        let of_workbook = std::mem::take(&mut self.objects);
        let mut objects = put_all(&ObjectScope::Workbook, of_workbook);

        for (place, sheet) in self.sheets.0.iter_mut().enumerate() {
            changes.tabs.push(TabChange::Add {
                place,
                tab: Tab {
                    sheet_id: sheet.sheet_id.clone(),
                    name: sheet.name.clone(),
                    visibility: sheet.visibility.unwrap_or(SheetVisibility::Visible),
                },
            });
            let settings = std::mem::take(&mut sheet.settings).into_changes();
            let own = settings.map(|change| (sheet.sheet_id.clone(), change));
            changes.settings.extend(own);
            let scope = ObjectScope::Sheet(sheet.sheet_id.clone());
            objects.extend(put_all(&scope, std::mem::take(&mut sheet.objects)));
        }

        changes.objects = ObjectChanges::new(objects)
            .expect("the reader has refused an object that is there twice or in a wrong place");
        changes
    }

    /// What no single field shows.
    fn fault(&self) -> Option<String> {
        if self.version == 0 {
            return Some("document.version has to be 1 or more.".to_owned());
        }

        let of_workbook = fault_in_objects(&ObjectScope::Workbook, &self.objects.0);
        let mut of_sheets = self
            .sheets
            .0
            .iter()
            .enumerate()
            .filter_map(|(place, sheet)| {
                let fault = sheet.fault()?;
                Some(format!("document.sheets[{place}].{fault}"))
            });
        let in_workbook = of_workbook.map(|fault| format!("document.{fault}"));
        in_workbook.or_else(|| of_sheets.next())
    }
}

impl SheetHead {
    /// The rest of a sentence that starts with the sheet.
    fn fault(&self) -> Option<String> {
        let is_outside = |cell: &CellPos| {
            cell.row.index() >= self.rows.get() || cell.col.index() >= self.columns.get()
        };
        let mut known = BTreeSet::new();
        for cell in &self.cells.0 {
            let reason = if is_outside(cell) {
                "is outside the sheet"
            } else if !known.insert((cell.row.index(), cell.col.index())) {
                "is there twice"
            } else {
                continue;
            };
            let name = A1Reference::new(None, Area::new(*cell, *cell));
            return Some(format!("cells: {name} {reason}."));
        }

        let ranges = &self.rows_to_come.0;
        let are_in_order = ranges.is_sorted_by(|before, next| before.last < next.first)
            && ranges.iter().all(|range| range.first <= range.last);
        if !are_in_order {
            let fault = "rowsToCome has ranges that overlap or aren't in order.";
            return Some(fault.to_owned());
        }
        if ranges
            .last()
            .is_some_and(|range| range.last >= self.rows.get())
        {
            return Some("rowsToCome has rows outside the sheet.".to_owned());
        }

        fault_in_objects(&ObjectScope::Sheet(self.sheet_id.clone()), &self.objects.0)
    }
}

fn put_all(scope: &ObjectScope, objects: Several<StatedObject>) -> Vec<ObjectChange> {
    let put = |StatedObject(object)| ObjectChange::Put {
        scope: scope.clone(),
        object,
    };
    objects.0.into_iter().map(put).collect()
}

fn fault_in_objects(scope: &ObjectScope, objects: &[StatedObject]) -> Option<String> {
    let mut known = BTreeSet::new();
    objects.iter().enumerate().find_map(|(place, own)| {
        let key = ObjectKey::of(&own.0, scope);
        let word = key.object_type.word();
        if !key.object_type.can_be_on(scope) {
            return Some(format!("objects[{place}]: a {word} can't be there."));
        }
        let id = key.id.as_str().to_owned();
        let is_new = known.insert(key);
        (!is_new).then(|| format!("objects[{place}]: the {word} \"{id}\" is there twice."))
    })
}

/// `None` also for a text that isn't JSON; the reader says what is wrong with it.
fn version_in(text: &str) -> Option<u32> {
    let mut json = JsonReader::new(text.as_bytes());
    json.enter_object().ok()?;
    while let Some(key) = json.next_key().ok()? {
        if key == "version" {
            return json.u32().ok();
        }
        json.skip().ok()?;
    }
    None
}

#[cfg(test)]
mod tests;
