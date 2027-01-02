//! A whole document without its cells, as JSON: what is there, not what was changed. Every
//! document comes in through it, whoever has read the file.

mod missing_targets;
mod named_cells;

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{Area, Axis, CellPos, JsonReader};

use crate::address::A1Reference;
use crate::document::DocumentChanges;
use crate::ids::{ObjectScope, SheetId};
use crate::line_runs::LineRuns;
use crate::line_settings::RowSettings;
use crate::object::change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::problem::{Problem, ProblemCode};
use crate::record::{
    from_json_with, record, write_list, Fields, Input, ObjectWriter, OnDemandCode, Record,
};
use crate::sheet_name::SheetName;
use crate::sheet_settings::SheetSettings;
use crate::style::{Color, Style, StyleId, StyleTable};
use crate::tabs::{SheetKind, SheetVisibility, Tab, TabChange, TabRefusal, Tabs};
use crate::unreadable::unreadable;
use crate::workbook_settings::WorkbookSettings;

/// Raise it after a release with every new field. A writer then gives each document the lowest
/// version that can read it.
pub const DOCUMENT_VERSION: u32 = 1;

const FORM: &str = "an object such as {\"version\":1,\"sheets\":[…]}";

record! {
    DocumentHead {
        version: u32 = "version",
        settings: WorkbookSettings = "settings",
        /// The first is the plain one. Cells, in their blocks, name them by their place here,
        /// counted from 1; 0 is for none. See [`Self::take_styles`].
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
        /// A worksheet without it.
        kind: Option<SheetKind> = "kind",
        tab_color: Option<Color> = "tabColor",
        /// Only chooses the storage. Nothing is reserved by it: a file can say anything.
        filled_cells: Option<u32> = "filledCells",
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
    RowRange {
        first: u32 = "firstIndex",
        last: u32 = "lastIndex",
    }
}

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

record! {
    /// An object of a list that comes apart from the head.
    PlacedObject {
        /// `None` for one of the workbook itself.
        sheet_id: Option<SheetId> = "sheetId",
        object: StatedObject = "object",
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
        head.check_objects()?;
        Ok(head)
    }

    /// Takes the objects of a list that came apart, such as `[{"sheetId":"s1","object":{…}}]`.
    /// `place` says which one it is, for a problem. [`Self::check_objects`] comes after the last.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in the text, and a sheet that the head doesn't have.
    pub fn add_objects(
        &mut self,
        text: &str,
        place: u32,
        code: OnDemandCode,
    ) -> Result<(), Box<Problem>> {
        let name = format!("objects {place}");
        let form = "a list such as [{\"sheetId\":\"s1\",\"object\":{\"type\":\"note\",…}}]";
        let list: Several<PlacedObject> = from_json_with(text, code).map_err(|error| {
            let problem = unreadable(ProblemCode::InvalidDocument, &name, form, &error);
            Box::new(problem)
        })?;

        let sheets = self.sheets.0.iter().enumerate();
        let places: BTreeMap<SheetId, usize> = sheets
            .map(|(sheet_place, sheet)| (sheet.sheet_id.clone(), sheet_place))
            .collect();
        for PlacedObject { sheet_id, object } in list.0 {
            let objects = match &sheet_id {
                None => Some(&mut self.objects),
                Some(id) => places.get(id).map(|&own| &mut self.sheets.0[own].objects),
            };
            let Some(of_place) = objects else {
                let id = sheet_id.as_ref().map_or("", SheetId::as_str);
                let message = format!("{name}: the document has no sheet \"{id}\".");
                return Err(Box::new(Problem::new(
                    ProblemCode::InvalidDocument,
                    message,
                )));
            };
            of_place.0.push(object);
        }
        Ok(())
    }

    /// # Errors
    ///
    /// An object that is there twice, or where its kind can't be.
    pub fn check_objects(&self) -> Result<(), Box<Problem>> {
        match self.fault() {
            None => Ok(()),
            Some(fault) => Err(Box::new(Problem::new(ProblemCode::InvalidDocument, fault))),
        }
    }

    /// The styles, and for each style number of a block the one that it has in the table. Equal
    /// styles have one number there, so the place in the list isn't it.
    pub fn take_styles(&mut self) -> (StyleTable, Vec<StyleId>) {
        let mut table = StyleTable::default();
        let mut ids = vec![StyleId::NOT_LISTED];
        let mut styles = std::mem::take(&mut self.styles).0.into_iter();
        if let Some(plain) = styles.next() {
            table.set_plain(plain);
            ids.push(StyleId::PLAIN);
        }
        ids.extend(styles.map(|style| table.add(style)));
        (table, ids)
    }

    /// Takes out of the head what the document holds from now on. Only an empty document can
    /// take these changes, and it checks them like any others.
    pub fn take_changes(&mut self) -> DocumentChanges {
        let mut changes = DocumentChanges {
            tabs: self.tabs_to_add(),
            ..DocumentChanges::default()
        };
        let of_workbook = std::mem::take(&mut self.objects);
        let mut objects = put_all(&ObjectScope::Workbook, of_workbook);

        for sheet in &mut self.sheets.0 {
            let mut settings = std::mem::take(&mut sheet.settings);
            hide_rows_without_height(&mut settings.rows);
            let own = settings
                .into_changes()
                .map(|change| (sheet.sheet_id.clone(), change));
            changes.settings.extend(own);
            let scope = ObjectScope::Sheet(sheet.sheet_id.clone());
            objects.extend(put_all(&scope, std::mem::take(&mut sheet.objects)));
        }

        changes.objects = ObjectChanges::new(objects)
            .expect("the reader has refused an object that is there twice or in a wrong place");
        changes
    }

    fn tabs_to_add(&self) -> Vec<TabChange> {
        let sheets = self.sheets.0.iter().enumerate();
        let add = sheets.map(|(place, sheet)| TabChange::Add {
            place,
            tab: sheet.tab(),
        });
        add.collect()
    }

    /// What no single field shows.
    fn fault(&self) -> Option<String> {
        if self.version == 0 {
            return Some("document.version has to be 1 or more.".to_owned());
        }
        if let Err(refusal) = Tabs::default().change(self.tabs_to_add()) {
            return Some(format!("document.sheets: {}.", fault_in_tabs(&refusal)));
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
    #[must_use]
    pub fn tab(&self) -> Tab {
        Tab {
            sheet_id: self.sheet_id.clone(),
            name: self.name.clone(),
            visibility: self.visibility.unwrap_or(SheetVisibility::Visible),
            kind: self.kind.unwrap_or_default(),
            color: self.tab_color,
        }
    }

    /// The rest of a sentence that starts with the sheet.
    fn fault(&self) -> Option<String> {
        let mut known = BTreeSet::new();
        let mut cells = self.cells.0.iter();
        let twice = cells.find(|cell| !known.insert((cell.row.index(), cell.col.index())));
        if let Some(&cell) = twice {
            let name = A1Reference::new(None, Area::new(cell, cell));
            return Some(format!("cells: {name} is there twice."));
        }

        let has_cells = !self.cells.0.is_empty() || !self.rows_to_come.0.is_empty();
        if has_cells && self.kind == Some(SheetKind::Dashboard) {
            return Some("cells: a dashboard has none.".to_owned());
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
            .is_some_and(|range| range.last >= Axis::Row.length())
        {
            return Some("rowsToCome has rows that no sheet has.".to_owned());
        }

        fault_in_objects(&ObjectScope::Sheet(self.sheet_id.clone()), &self.objects.0)
    }
}

/// Nobody sees a row of height 0, and only `is_hidden` says so to formulas.
fn hide_rows_without_height(rows: &mut LineRuns<RowSettings>) {
    let has_no_height = |own: &RowSettings| {
        let set = own.height.as_ref();
        set.is_some_and(|height| height.points.get() == 0.0)
    };
    if !rows.iter().any(|(_, own)| has_no_height(own)) {
        return;
    }

    let runs = rows.iter().map(|(lines, own)| {
        let mut shown = own.clone();
        if has_no_height(own) {
            shown.height = None;
            shown.is_hidden = true;
        }
        (lines, shown)
    });
    *rows = LineRuns::new(runs).expect("the rows are in the order they had");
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

/// The rest of a sentence about the list of sheets.
fn fault_in_tabs(refusal: &TabRefusal) -> String {
    let id = refusal.sheet_id().map_or("", SheetId::as_str);
    match refusal {
        TabRefusal::IdInUse(_) => format!("two sheets have the id \"{id}\""),
        TabRefusal::NameInUse(_) => {
            format!("another sheet has the name of the sheet with the id \"{id}\"")
        }
        TabRefusal::NoVisibleSheet => "at least one sheet has to be visible".to_owned(),
        TabRefusal::TooManySheets => {
            format!("a workbook has at most {} sheets", Tabs::COUNT_MAX)
        }
        TabRefusal::NotFound(_) | TabRefusal::NoSuchPlace(_) => {
            unreachable!("each sheet is added behind the last one")
        }
    }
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
