//! The document's objects as JSON. `record!` lists the fields once and gives the
//! type, its reader and its writer. A value that has a rule of its own is a type
//! with a checked constructor, and reads itself with [`Input::checked`].
//!
//! The first fault is kept and checked at the end. An early return at each
//! field made the WebAssembly code of all objects more than twice as large.

mod by_id;
mod choice;
mod list_order;
mod numbers;
mod patch;
mod positions;
mod shapes;
#[cfg(test)]
mod typescript;

pub use by_id::ById;
pub use by_id::ByIdChange;
pub use by_id::ByIdPatch;
pub use by_id::Keyed;
pub(crate) use choice::choice;
pub(crate) use choice::Choice;
pub use list_order::ListOrder;
pub(crate) use numbers::decimal_number;
pub(crate) use numbers::whole_number;
pub(crate) use numbers::write_number;
pub(crate) use numbers::write_whole_number;
pub(crate) use patch::are_all_fields;
pub(crate) use patch::change_between;
pub(crate) use patch::read_onto;
pub(crate) use patch::ChangedByField;
pub use patch::ChangedFields;
pub(crate) use patch::EntryChange;
pub use patch::EntryKeys;
pub use patch::FieldChange;
pub(crate) use patch::ReadFields;
pub(crate) use shapes::checked_list;
pub(crate) use shapes::checked_text;
pub(crate) use shapes::one_of;
pub(crate) use shapes::options;
#[cfg(test)]
pub(crate) use typescript::Field;
#[cfg(test)]
pub use typescript::TypeScript;

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;

use sheetwrite_base::{JsonError, JsonKind, JsonReader};

use crate::address::AddressError;

const UNKNOWN_FIELD_CHARACTERS_MAX: usize = 64;

/// A field is named by its path, such as `output.startCell.cell`. The path of
/// the whole text is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    NotJson,
    MissingField(String),
    /// The field holds a value it can't have, or occurs twice.
    InvalidField(String),
    InvalidAddress {
        field: String,
        error: AddressError,
    },
    /// The reason says what the field holds and what it can hold, as the rest of
    /// a sentence that starts with the field.
    Explained {
        field: String,
        reason: String,
    },
    TooManyEntries {
        field: String,
        count_max: usize,
    },
    UnknownField {
        field: String,
        known: Vec<&'static str>,
    },
    /// The code for an object isn't there yet. The same text can be read
    /// once it is.
    NotLoaded,
}

impl RecordError {
    /// The stable name of the reason, for programs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotJson => "not-json",
            Self::MissingField(_) => "missing-field",
            Self::InvalidField(_) | Self::Explained { .. } => "invalid-field",
            Self::InvalidAddress { .. } => "invalid-address",
            Self::TooManyEntries { .. } => "too-many-entries",
            Self::UnknownField { .. } => "unknown-field",
            Self::NotLoaded => "not-loaded",
        }
    }

    /// The path of the field.
    #[must_use]
    pub fn field(&self) -> Option<&str> {
        match self {
            Self::NotJson | Self::NotLoaded => None,
            Self::MissingField(field)
            | Self::InvalidField(field)
            | Self::InvalidAddress { field, .. }
            | Self::Explained { field, .. }
            | Self::TooManyEntries { field, .. }
            | Self::UnknownField { field, .. } => Some(field),
        }
    }
}

pub trait Record: Sized {
    /// A field that may be left out reads as `null` then.
    const CAN_BE_LEFT_OUT: bool = false;

    /// After a fault any value will do: [`from_json`] drops it.
    fn read(input: &mut Input<'_, '_>) -> Self;
    fn write(&self, out: &mut String);

    fn is_left_out(&self) -> bool {
        false
    }

    /// Reads what a patch says of this field. A list by key gets the changes of its
    /// entries; anything else is replaced.
    fn read_change(&self, input: &mut Input<'_, '_>) -> (Self, FieldChange) {
        (Self::read(input), FieldChange::Whole)
    }

    /// What a patch has to name so that it makes this value of the other one, which is not
    /// the same.
    fn change_from(&self, _other: &Self) -> FieldChange {
        FieldChange::Whole
    }

    /// With the entries of these keys as they are in `source`, or without them if they
    /// aren't there. Only a key that the patch adds brings in an entry that this list lacks.
    /// `None` for too many entries.
    fn with_entries_of(&self, source: &Self, _keys: &EntryKeys) -> Option<Self>
    where
        Self: Clone,
    {
        Some(source.clone())
    }

    /// Its type in TypeScript. The types that it is made of are declared in `types`.
    #[cfg(test)]
    fn typescript(_types: &mut TypeScript) -> String {
        panic!(
            "{} needs its type in TypeScript",
            std::any::type_name::<Self>()
        )
    }
}

/// Whether the code of `on_demand_object.rs` is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnDemandCode {
    Loaded,
    NotLoaded,
}

pub fn from_json<T: Record>(text: &str) -> Result<T, RecordError> {
    from_json_with(text, OnDemandCode::Loaded)
}

/// [`from_json`] where the code for some objects may not be loaded yet.
pub fn from_json_with<T: Record>(text: &str, code: OnDemandCode) -> Result<T, RecordError> {
    read_with(text, code, T::read)
}

pub(crate) fn read_with<T>(
    text: &str,
    code: OnDemandCode,
    read: impl FnOnce(&mut Input<'_, '_>) -> T,
) -> Result<T, RecordError> {
    let mut whole = JsonReader::new(text.as_bytes());
    if whole.skip().and_then(|()| whole.end()).is_err() {
        return Err(RecordError::NotJson);
    }

    let fault = Fault {
        first: Cell::new(None),
        code,
    };
    let value = read(&mut Input {
        json: JsonReader::new(text.as_bytes()),
        path: Path {
            parent: None,
            step: Step::Whole,
        },
        fault: &fault,
    });

    fault.first.into_inner().map_or(Ok(value), Err)
}

/// What all parts of a text share while it is read.
struct Fault {
    first: Cell<Option<RecordError>>,
    code: OnDemandCode,
}

/// Each entry of a list, or the first fault in it.
pub(crate) type ReadEntries<T> = Vec<Result<T, RecordError>>;

/// The entries of a list, each with its own first fault. The path of a field
/// starts at its entry.
pub(crate) fn entries_from_json<T>(
    text: &str,
    count_max: usize,
    mut read: impl FnMut(&mut Input<'_, '_>) -> T,
) -> Result<ReadEntries<T>, RecordError> {
    let mut list = JsonReader::new(text.as_bytes());
    if list.skip().and_then(|()| list.end()).is_err() {
        return Err(RecordError::NotJson);
    }

    list = JsonReader::new(text.as_bytes());
    if list.enter_array().is_err() {
        return Err(RecordError::InvalidField(String::new()));
    }

    let mut entries = Vec::new();
    while list.next_element() == Ok(true) {
        if entries.len() == count_max {
            return Err(RecordError::TooManyEntries {
                field: String::new(),
                count_max,
            });
        }

        let fault = Fault {
            first: Cell::new(None),
            code: OnDemandCode::Loaded,
        };
        let value = read(&mut Input {
            json: list.clone(),
            path: Path {
                parent: None,
                step: Step::Whole,
            },
            fault: &fault,
        });
        entries.push(fault.first.into_inner().map_or(Ok(value), Err));

        if list.skip().is_err() {
            break;
        }
    }

    Ok(entries)
}

#[must_use]
pub fn to_json(record: &impl Record) -> String {
    let mut out = String::new();
    record.write(&mut out);
    out
}

/// It becomes text only when there is a fault.
#[derive(Clone, Copy)]
struct Path<'p> {
    parent: Option<&'p Self>,
    step: Step<'p>,
}

#[derive(Clone, Copy)]
enum Step<'p> {
    Whole,
    Field(&'p str),
    Entry(usize),
}

impl fmt::Display for Path<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(parent) = self.parent {
            parent.fmt(formatter)?;
        }

        match self.step {
            Step::Whole => Ok(()),
            Step::Field(name) if self.is_in_the_whole() => formatter.write_str(name),
            Step::Field(name) => write!(formatter, ".{name}"),
            Step::Entry(position) => write!(formatter, "[{position}]"),
        }
    }
}

impl Path<'_> {
    fn is_in_the_whole(&self) -> bool {
        self.parent
            .is_none_or(|parent| matches!(parent.step, Step::Whole))
    }
}

/// Where a value of the text starts. The text is known to be JSON, so a read
/// fails only when the value has another type.
pub struct Input<'a, 'f> {
    json: JsonReader<'a>,
    path: Path<'f>,
    fault: &'f Fault,
}

impl fmt::Debug for Input<'_, '_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Input at \"{}\"", self.path)
    }
}

impl<'a> Input<'a, '_> {
    /// Refuses the text when there is no value. The stand-in is never seen.
    pub(crate) fn checked<T>(&self, value: Option<T>, stand_in: impl FnOnce() -> T) -> T {
        value.unwrap_or_else(|| {
            self.refuse();
            stand_in()
        })
    }

    pub(crate) fn refuse(&self) {
        keep_first(self.fault, || {
            RecordError::InvalidField(self.path.to_string())
        });
    }

    pub(crate) fn refuse_address(&self, error: AddressError) {
        keep_first(self.fault, || RecordError::InvalidAddress {
            field: self.path.to_string(),
            error,
        });
    }

    pub(crate) fn explain(&self, reason: impl FnOnce() -> String) {
        keep_first(self.fault, || RecordError::Explained {
            field: self.path.to_string(),
            reason: reason(),
        });
    }

    pub(crate) fn has_fault(&self) -> bool {
        let fault = self.fault.first.take();
        let has_fault = fault.is_some();
        self.fault.first.set(fault);
        has_fault
    }

    /// Reads from the same place on its own.
    pub(crate) fn copy(&self) -> Self {
        Self {
            json: self.json.clone(),
            path: self.path,
            fault: self.fault,
        }
    }

    pub(crate) fn skip(&mut self) {
        let skipped = self.json.skip();
        self.or_refuse(skipped);
    }

    /// The text in one member of the object that is read next, without reading
    /// the object.
    pub(crate) fn text_of_member(&self, name: &str) -> Option<Cow<'a, str>> {
        let mut json = self.json.clone();
        json.enter_object().ok()?;

        while let Some(key) = json.next_key().ok()? {
            if key == name {
                return json.string().ok();
            }

            json.skip().ok()?;
        }

        None
    }

    /// The text of an object that is read later.
    pub(crate) fn raw_object(&mut self) -> Box<str> {
        let is_object = self.kind() == Some(JsonKind::Object);
        let raw = self.json.raw().ok().filter(|_| is_object);
        Box::from(self.checked(raw, || "{}"))
    }

    pub(crate) fn kind(&mut self) -> Option<JsonKind> {
        self.json.kind().ok()
    }

    pub(crate) fn is_null(&mut self) -> bool {
        self.json.kind() == Ok(JsonKind::Null)
    }

    pub(crate) fn string(&mut self) -> Cow<'a, str> {
        let read = self.json.string();
        self.or_refuse(read)
    }

    /// The place of the word that is read here; 0 after a fault.
    #[inline(never)]
    pub(crate) fn place_in(&mut self, words: &[&str]) -> usize {
        let word = self.string();
        let place = words.iter().position(|known| *known == word);
        self.checked(place, || 0)
    }

    /// A list of more than `count_max` entries is refused.
    pub(crate) fn list<T: Record>(&mut self, count_max: usize) -> Vec<T> {
        let mut entries = Vec::new();
        self.each_entry(count_max, |entry| entries.push(T::read(entry)));

        entries
    }

    /// `read` is no `dyn`: the engine's modules are split by direct calls, so a
    /// reader behind a pointer would put its whole type in the first module.
    pub(crate) fn each_entry(
        &mut self,
        count_max: usize,
        mut read: impl FnMut(&mut Input<'a, '_>),
    ) {
        if self.json.enter_array().is_err() {
            self.refuse();
            return;
        }

        let mut count = 0;
        while self.has_entry(count, count_max) {
            let mut entry = Input {
                json: self.json.clone(),
                path: Path {
                    parent: Some(&self.path),
                    step: Step::Entry(count),
                },
                fault: self.fault,
            };
            let is_null = entry.is_null();
            read(&mut entry);
            count += 1;

            // Reading `null` as "left out" leaves it unread.
            if is_null {
                let skipped = self.json.skip();
                self.or_refuse(skipped);
            } else {
                self.json = entry.json;
            }
        }
    }

    /// As [`Self::each_entry`], for an object whose names the caller chose.
    pub(crate) fn each_member(
        &mut self,
        count_max: usize,
        mut read: impl FnMut(&str, &mut Input<'a, '_>),
    ) {
        if self.json.enter_object().is_err() {
            self.refuse();
            return;
        }

        let mut count = 0;
        while let Ok(Some(name)) = self.json.next_key() {
            if count == count_max {
                keep_first(self.fault, || RecordError::TooManyEntries {
                    field: self.path.to_string(),
                    count_max,
                });
                return;
            }

            let mut member = Input {
                json: self.json.clone(),
                path: Path {
                    parent: Some(&self.path),
                    step: Step::Field(&name),
                },
                fault: self.fault,
            };
            read(&name, &mut member);
            count += 1;

            let skipped = self.json.skip();
            self.or_refuse(skipped);
        }
    }

    /// Whether another entry follows the `count` before it. Exists once, not
    /// again for each type of entry.
    #[inline(never)]
    fn has_entry(&mut self, count: usize, count_max: usize) -> bool {
        match self.json.next_element() {
            Ok(true) if count < count_max => true,
            Ok(true) => {
                keep_first(self.fault, || RecordError::TooManyEntries {
                    field: self.path.to_string(),
                    count_max,
                });
                false
            }
            Ok(false) => false,
            // The entry before wasn't read to its end, as it had the wrong type.
            Err(_) => {
                self.refuse();
                false
            }
        }
    }

    fn or_refuse<T: Default>(&self, read: Result<T, JsonError>) -> T {
        self.checked(read.ok(), T::default)
    }
}

pub(crate) fn write_list<'r, T: Record + 'r>(
    out: &mut String,
    entries: impl IntoIterator<Item = &'r T>,
) {
    write_list_with(out, entries, Record::write);
}

pub(crate) fn write_list_with<T>(
    out: &mut String,
    entries: impl IntoIterator<Item = T>,
    write: impl Fn(T, &mut String),
) {
    out.push('[');
    for (position, entry) in entries.into_iter().enumerate() {
        if position > 0 {
            out.push(',');
        }

        write(entry, out);
    }

    out.push(']');
}

fn keep_first(fault: &Fault, error: impl FnOnce() -> RecordError) {
    let first = fault.first.take().unwrap_or_else(error);
    fault.first.set(Some(first));
}

/// The members of one object, by the names its record knows.
pub(crate) struct Fields<'a, 'f> {
    values: Vec<(&'static str, JsonReader<'a>)>,
    path: Path<'f>,
    fault: &'f Fault,
}

impl<'a, 'f> Fields<'a, 'f> {
    pub(crate) fn open(input: &mut Input<'a, 'f>, names: &[&'static str]) -> Self {
        let mut fields = Self {
            values: Vec::with_capacity(names.len()),
            path: input.path,
            fault: input.fault,
        };

        if input.json.enter_object().is_err() {
            input.refuse();
            return fields;
        }

        while let Ok(Some(key)) = input.json.next_key() {
            match names.iter().find(|&&name| name == key) {
                Some(&name) if fields.has(name) => keep_first(input.fault, || {
                    RecordError::InvalidField(fields.path_of(name).to_string())
                }),
                Some(&name) => fields.values.push((name, input.json.clone())),
                None => fields.refuse_unknown(&key, names),
            }

            if input.json.skip().is_err() {
                break;
            }
        }

        fields
    }

    fn refuse_unknown(&self, key: &str, names: &[&'static str]) {
        keep_first(self.fault, || {
            let shown: String = key.chars().take(UNKNOWN_FIELD_CHARACTERS_MAX).collect();
            let path = self.path.to_string();
            let separator = if path.is_empty() { "" } else { "." };

            RecordError::UnknownField {
                field: format!("{path}{separator}{shown}"),
                known: names.to_vec(),
            }
        });
    }

    pub(crate) fn field<T: Record>(&self, name: &'static str) -> T {
        T::read(&mut self.input_of(name, T::CAN_BE_LEFT_OUT))
    }

    /// The field after a patch, and what the patch changes in it.
    pub(crate) fn changed<T: Record + Clone>(
        &self,
        name: &'static str,
        before: &T,
    ) -> (T, FieldChange) {
        if !self.has(name) {
            return (before.clone(), FieldChange::Nothing);
        }

        before.read_change(&mut self.input_of(name, T::CAN_BE_LEFT_OUT))
    }

    /// For a value that is only read. It can't be left out.
    pub(crate) fn read<T>(
        &self,
        name: &'static str,
        read: impl FnOnce(&mut Input<'a, '_>) -> T,
    ) -> T {
        read(&mut self.input_of(name, false))
    }

    /// Apart from [`Self::field`], so that this code exists once and not for
    /// every type of field.
    #[inline(never)]
    fn input_of(&self, name: &'static str, can_be_left_out: bool) -> Input<'a, '_> {
        let path = self.path_of(name);
        let json = self.value(name).unwrap_or_else(|| {
            if !can_be_left_out {
                keep_first(self.fault, || RecordError::MissingField(path.to_string()));
            }

            JsonReader::new(b"null")
        });

        Input {
            json,
            path,
            fault: self.fault,
        }
    }

    pub(crate) fn refuse(&self, name: &'static str) {
        keep_first(self.fault, || {
            RecordError::InvalidField(self.path_of(name).to_string())
        });
    }

    /// Refuses the text when the code isn't there.
    pub(crate) fn has_on_demand_code(&self) -> bool {
        let is_loaded = self.fault.code == OnDemandCode::Loaded;
        if !is_loaded {
            keep_first(self.fault, || RecordError::NotLoaded);
        }

        is_loaded
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.values.iter().any(|(known, _)| *known == name)
    }

    fn value(&self, name: &str) -> Option<JsonReader<'a>> {
        let (_, json) = self.values.iter().find(|(known, _)| *known == name)?;
        Some(json.clone())
    }

    const fn path_of(&self, name: &'static str) -> Path<'_> {
        Path {
            parent: Some(&self.path),
            step: Step::Field(name),
        }
    }
}

pub(crate) struct ObjectWriter<'o> {
    out: &'o mut String,
    is_empty: bool,
}

impl<'o> ObjectWriter<'o> {
    pub(crate) fn open(out: &'o mut String) -> Self {
        out.push('{');
        Self {
            out,
            is_empty: true,
        }
    }

    pub(crate) fn field(&mut self, name: &str, value: &impl Record) {
        if !value.is_left_out() {
            self.field_always(name, value);
        }
    }

    /// Writes the field also when its value can be left out.
    pub(crate) fn field_always(&mut self, name: &str, value: &impl Record) {
        self.name(name);
        value.write(self.out);
    }

    /// `json` is a whole value.
    pub(crate) fn json(&mut self, name: &str, json: &str) {
        self.name(name);
        self.out.push_str(json);
    }

    pub(crate) fn string(&mut self, name: &str, text: &str) {
        self.name(name);
        write_string(self.out, text);
    }

    pub(crate) fn list<T: Record>(&mut self, name: &str, entries: &[T]) {
        self.name(name);
        write_list(self.out, entries);
    }

    fn name(&mut self, name: &str) {
        if !self.is_empty {
            self.out.push(',');
        }

        self.is_empty = false;
        write_string(self.out, name);
        self.out.push(':');
    }

    pub(crate) fn close(self) {
        self.out.push('}');
    }
}

pub(crate) fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0'..='\u{1f}' => write_control_character(out, character),
            _ => out.push(character),
        }
    }

    out.push('"');
}

fn write_control_character(out: &mut String, character: char) {
    let code = u32::from(character);
    let hex_digit = |value| char::from_digit(value, 16).unwrap_or_default();

    out.push_str("\\u00");
    out.push(hex_digit(code >> 4));
    out.push(hex_digit(code & 0xf));
}

impl Record for String {
    fn read(input: &mut Input<'_, '_>) -> Self {
        input.string().into_owned()
    }

    fn write(&self, out: &mut String) {
        write_string(out, self);
    }

    #[cfg(test)]
    fn typescript(_types: &mut TypeScript) -> String {
        "string".to_owned()
    }
}

/// Every flag is named so that `false` is the usual case, which is left out.
impl Record for bool {
    const CAN_BE_LEFT_OUT: Self = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return false;
        }

        let read = input.json.bool();
        input.or_refuse(read)
    }

    fn write(&self, out: &mut String) {
        out.push_str(if *self { "true" } else { "false" });
    }

    fn is_left_out(&self) -> bool {
        !self
    }

    #[cfg(test)]
    fn typescript(_types: &mut TypeScript) -> String {
        "boolean".to_owned()
    }
}

impl<T: Record> Record for Option<T> {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        (!input.is_null()).then(|| T::read(input))
    }

    fn write(&self, out: &mut String) {
        match self {
            Some(value) => value.write(out),
            None => out.push_str("null"),
        }
    }

    fn is_left_out(&self) -> bool {
        self.is_none()
    }

    #[cfg(test)]
    fn typescript(types: &mut TypeScript) -> String {
        T::typescript(types)
    }
}

macro_rules! record {
    ($(#[$attribute:meta])* $record:ident changed by field {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty = $name:literal),* $(,)?
    }) => {
        $crate::record::record! {
            $(#[$attribute])*
            $record {
                $($(#[$field_attribute])* $field: $type = $name),*
            }
        }

        impl $crate::record::ChangedByField for $record {
            const FIELDS: &'static [&'static str] = &[$($name),*];

            fn with_read_fields(
                &self,
                fields: &$crate::record::Fields<'_, '_>,
            ) -> $crate::record::ReadFields<Self> {
                $(let $field = fields.changed($name, &self.$field);)*

                $crate::record::ReadFields {
                    fields: $crate::record::ChangedFields::new(vec![$($field.1),*]),
                    record: Self { $($field: $field.0),* },
                }
            }

            fn with_fields_of(
                &self,
                other: &Self,
                fields: &$crate::record::ChangedFields,
            ) -> Option<Self> {
                let mut values = fields.values();
                Some(Self { $($field: values.next(&self.$field, &other.$field)?),* })
            }

            fn fields_unlike(&self, other: &Self) -> $crate::record::ChangedFields {
                $crate::record::ChangedFields::new(vec![
                    $($crate::record::change_between(&self.$field, &other.$field)),*
                ])
            }
        }
    };

    ($(#[$attribute:meta])* $record:ident {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty = $name:literal),* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $record {
            $($(#[$field_attribute])* pub $field: $type),*
        }

        impl $crate::record::Record for $record {
            /// When every field can be left out, so can the whole record.
            const CAN_BE_LEFT_OUT: bool =
                true $(&& <$type as $crate::record::Record>::CAN_BE_LEFT_OUT)*;

            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                if Self::CAN_BE_LEFT_OUT && input.is_null() {
                    return Self { $($field: $crate::record::Record::read(input)),* };
                }

                let fields = $crate::record::Fields::open(input, &[$($name),*]);
                Self { $($field: fields.field($name)),* }
            }

            fn write(&self, out: &mut String) {
                let mut object = $crate::record::ObjectWriter::open(out);
                $(object.field($name, &self.$field);)*
                object.close();
            }

            fn is_left_out(&self) -> bool {
                Self::CAN_BE_LEFT_OUT
                    $(&& $crate::record::Record::is_left_out(&self.$field))*
            }

            #[cfg(test)]
            fn typescript(types: &mut $crate::record::TypeScript) -> String {
                types.interface(stringify!($record), |own| {
                    vec![$($crate::record::Field::of::<$type>($name, own)),*]
                })
            }
        }
    };
}
pub(crate) use record;

#[cfg(test)]
mod tests;
