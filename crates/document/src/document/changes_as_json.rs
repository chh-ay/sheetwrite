//! One list for changes of tabs, settings and objects.

use super::DocumentChanges;
use crate::ids::SheetId;
use crate::object::change::{write_entry, ObjectChange, ObjectChanges, ObjectKey};
use crate::object::DocumentObject;
use crate::record::{write_list_with, Fields, Input, ObjectWriter, Record};
use crate::sheet_settings::SettingsChange;
use crate::style::Color;
use crate::tabs::{TabChange, TabIndex};
use crate::workbook_settings::WorkbookChange;

const SETTINGS: &str = "settings";
const WORKBOOK_SETTINGS: &str = "workbookSettings";
const TAB: &str = "tab";

enum Entry {
    Workbook(WorkbookChange),
    Tab(TabChange),
    Settings(SheetId, SettingsChange),
    Object(ObjectChange),
}

/// `{"type":"settings","sheetId":"s1","put":{"frozen":{"rowCount":2}}}`, the same with
/// the type `workbookSettings` and without a sheet, a change of a [`TabChange`], or one
/// of an object.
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
            Some(TAB) => Self::Tab(read_tab(input)),
            Some(_) | None => Self::Object(ObjectChange::read(input)),
        }
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Workbook(change) => write_workbook_settings(change, out),
            Self::Tab(change) => write_tab(change, out),
            Self::Settings(sheet_id, change) => write_settings(sheet_id, change, out),
            Self::Object(change) => change.write(out),
        }
    }
}

/// `{"type":"tab","tabIndex":1,"add":{…}}` with a whole tab,
/// `{"type":"tab","remove":"s2"}`, or `{"type":"tab","sheetId":"s2","put":{"name":"Costs"}}`
/// with one of `name`, `tabIndex`, `visibility` and `tabColor`. `tabColor` is `null` for
/// none.
fn read_tab(input: &mut Input<'_, '_>) -> TabChange {
    let fields = Fields::open(
        input,
        &["type", "sheetId", "tabIndex", "add", "remove", "put"],
    );
    let [adds, removes, puts] = ["add", "remove", "put"].map(|name| fields.has(name));
    let is_one = [adds, removes, puts].into_iter().filter(|&is| is).count() == 1;
    if !is_one || fields.has("tabIndex") != adds || fields.has("sheetId") != puts {
        input.refuse();
    }

    if adds {
        TabChange::Add {
            place: place_in(&fields),
            tab: fields.field("add"),
        }
    } else if removes {
        TabChange::Remove {
            sheet_id: fields.field("remove"),
        }
    } else {
        let sheet_id = fields.field("sheetId");
        fields.read("put", |put| read_put(put, sheet_id))
    }
}

fn read_put(input: &mut Input<'_, '_>, sheet_id: SheetId) -> TabChange {
    let names = ["name", "tabIndex", "visibility", "tabColor"];
    let fields = Fields::open(input, &names);
    if names.iter().filter(|name| fields.has(name)).count() != 1 {
        input.refuse();
    }

    if fields.has("name") {
        let name = fields.field("name");
        TabChange::Rename { sheet_id, name }
    } else if fields.has("tabIndex") {
        let place = place_in(&fields);
        TabChange::Move { sheet_id, place }
    } else if fields.has("tabColor") {
        let color: Option<Color> = fields.field("tabColor");
        TabChange::Paint { sheet_id, color }
    } else {
        let visibility = fields.field("visibility");
        TabChange::Show {
            sheet_id,
            visibility,
        }
    }
}

fn place_in(fields: &Fields<'_, '_>) -> usize {
    let index: TabIndex = fields.field("tabIndex");
    index.place()
}

fn write_tab(change: &TabChange, out: &mut String) {
    let mut entry = ObjectWriter::open(out);
    entry.string("type", TAB);
    let sheet_id = match change {
        TabChange::Add { place, tab } => {
            entry.json("tabIndex", &place.to_string());
            entry.field("add", tab);
            return entry.close();
        }
        TabChange::Remove { sheet_id } => {
            entry.field("remove", sheet_id);
            return entry.close();
        }
        TabChange::Rename { sheet_id, .. }
        | TabChange::Move { sheet_id, .. }
        | TabChange::Show { sheet_id, .. }
        | TabChange::Paint { sheet_id, .. } => sheet_id,
    };

    entry.field("sheetId", sheet_id);
    entry.json("put", &tab_put(change));
    entry.close();
}

fn tab_put(change: &TabChange) -> String {
    let mut json = String::new();
    let mut put = ObjectWriter::open(&mut json);
    match change {
        TabChange::Rename { name, .. } => put.field("name", name),
        TabChange::Move { place, .. } => put.json("tabIndex", &place.to_string()),
        TabChange::Show { visibility, .. } => put.field("visibility", visibility),
        TabChange::Paint { color, .. } => put.field_always("tabColor", color),
        TabChange::Add { .. } | TabChange::Remove { .. } => {}
    }
    put.close();
    json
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
    Tab(&'c TabChange),
    Settings(&'c SheetId, &'c SettingsChange),
    Object((&'c ObjectKey, Option<&'c DocumentObject>)),
}

/// A list, with the changes of tabs in their order. It has no form for patches of objects
/// yet.
impl Record for DocumentChanges {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let mut workbook = Vec::new();
        let mut tabs = Vec::new();
        let mut settings = Vec::new();
        let mut objects = Vec::new();
        for entry in input.list(ObjectChanges::COUNT_MAX) {
            match entry {
                Entry::Workbook(change) => workbook.push(change),
                Entry::Tab(change) => tabs.push(change),
                Entry::Settings(sheet_id, change) => settings.push((sheet_id, change)),
                Entry::Object(change) => objects.push(change),
            }
        }

        Self {
            workbook,
            tabs,
            settings,
            objects: input.checked(ObjectChanges::new(objects), ObjectChanges::default),
            patches: Vec::new(),
        }
    }

    fn write(&self, out: &mut String) {
        assert!(self.patches.is_empty(), "patches would get lost here");
        let workbook = self.workbook.iter().map(Written::Workbook);
        let tabs = self.tabs.iter().map(Written::Tab);
        let settings = self
            .settings
            .iter()
            .map(|(sheet_id, change)| Written::Settings(sheet_id, change));
        let objects = self.objects.iter().map(Written::Object);

        let all = workbook.chain(tabs).chain(settings).chain(objects);
        write_list_with(out, all, |entry, list| match entry {
            Written::Workbook(change) => write_workbook_settings(change, list),
            Written::Tab(change) => write_tab(change, list),
            Written::Settings(sheet_id, change) => write_settings(sheet_id, change, list),
            Written::Object(object) => write_entry(object, list),
        });
    }
}
