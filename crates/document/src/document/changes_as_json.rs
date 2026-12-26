//! One list for changes of objects and of settings.

use super::DocumentChanges;
use crate::ids::SheetId;
use crate::object::change::{write_entry, ObjectChange, ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::record::{write_list_with, Fields, Input, ObjectWriter, Record};
use crate::sheet_settings::SettingsChange;
use crate::workbook_settings::WorkbookChange;

const SETTINGS: &str = "settings";
const WORKBOOK_SETTINGS: &str = "workbookSettings";

enum Entry {
    Workbook(WorkbookChange),
    Settings(SheetId, SettingsChange),
    Object(ObjectChange),
}

/// `{"type":"settings","sheetId":"s1","put":{"frozen":{"rowCount":2}}}`, the same with
/// the type `workbookSettings` and without a sheet, or a change of an object.
impl Record for Entry {
    fn read(input: &mut Input<'_, '_>) -> Self {
        match input.text_of_member("type").as_deref() {
            Some(SETTINGS) => {
                let fields = Fields::open(input, &["type", "sheetId", "put"]);
                Self::Settings(fields.field("sheetId"), fields.field("put"))
            }
            Some(WORKBOOK_SETTINGS) => {
                let fields = Fields::open(input, &["type", "put"]);
                Self::Workbook(fields.field("put"))
            }
            Some(_) | None => Self::Object(ObjectChange::read(input)),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Workbook(change) => write_workbook_settings(change, out),
            Self::Settings(sheet_id, change) => write_settings(sheet_id, change, out),
            Self::Object(change) => change.write(out),
        }
    }
}

fn write_settings(sheet_id: &SheetId, change: &SettingsChange, out: &mut String) {
    let mut entry = ObjectWriter::open(out);
    entry.field("type", &SETTINGS.to_owned());
    entry.field("sheetId", sheet_id);
    entry.field("put", change);
    entry.close();
}

fn write_workbook_settings(change: &WorkbookChange, out: &mut String) {
    let mut entry = ObjectWriter::open(out);
    entry.field("type", &WORKBOOK_SETTINGS.to_owned());
    entry.field("put", change);
    entry.close();
}

/// An [`Entry`] whose parts are elsewhere.
enum Written<'c> {
    Workbook(&'c WorkbookChange),
    Settings(&'c SheetId, &'c SettingsChange),
    Object((&'c ObjectKey, Option<&'c DocumentObject>)),
}

/// A list. Changes of tabs aren't in it, and patches of objects can't be: only edits
/// make them, which don't come through here.
impl Record for DocumentChanges {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let mut workbook = Vec::new();
        let mut settings = Vec::new();
        let mut objects = Vec::new();
        for entry in input.list(ObjectChanges::COUNT_MAX) {
            match entry {
                Entry::Workbook(change) => workbook.push(change),
                Entry::Settings(sheet_id, change) => settings.push((sheet_id, change)),
                Entry::Object(change) => objects.push(change),
            }
        }

        Self {
            workbook,
            tabs: Vec::new(),
            settings,
            objects: input.checked(ObjectChanges::new(objects), ObjectChanges::default),
            patches: Vec::new(),
        }
    }

    fn write(&self, out: &mut String) {
        debug_assert!(self.patches.is_empty(), "patches would get lost here");
        let workbook = self.workbook.iter().map(Written::Workbook);
        let settings = self
            .settings
            .iter()
            .map(|(sheet_id, change)| Written::Settings(sheet_id, change));
        let objects = self.objects.iter().map(Written::Object);

        let all = workbook.chain(settings).chain(objects);
        write_list_with(out, all, |entry, list| match entry {
            Written::Workbook(change) => write_workbook_settings(change, list),
            Written::Settings(sheet_id, change) => write_settings(sheet_id, change, list),
            Written::Object(object) => write_entry(object, list),
        });
    }
}
