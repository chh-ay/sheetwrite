//! Items as JSON. `record!` lists an item's fields once and gives the type, its
//! reader and its writer.
//!
//! The first fault is kept and checked at the end. An early return at each
//! field made the WebAssembly code of all items more than twice as large.

mod finite_number;
mod positions;
mod shapes;

use std::borrow::Cow;
use std::cell::Cell;
use std::fmt;

use sheetwrite_base::{JsonError, JsonKind, JsonReader};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    NotJson,
    MissingField(&'static str),
    /// The field holds a value it can't have, or occurs twice.
    InvalidField(&'static str),
    UnknownField(String),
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
}

pub fn from_json<T: Record>(text: &str) -> Result<T, RecordError> {
    let mut whole = JsonReader::new(text.as_bytes());
    if whole.skip().and_then(|()| whole.end()).is_err() {
        return Err(RecordError::NotJson);
    }

    let fault = Cell::new(None);
    let value = T::read(&mut Input {
        json: JsonReader::new(text.as_bytes()),
        field: "",
        fault: &fault,
    });

    fault.into_inner().map_or(Ok(value), Err)
}

#[must_use]
pub fn to_json(record: &impl Record) -> String {
    let mut out = String::new();
    record.write(&mut out);
    out
}

/// Where a value of the text starts. The text is known to be JSON, so a read
/// fails only when the value has another type.
pub struct Input<'a, 'f> {
    json: JsonReader<'a>,
    field: &'static str,
    fault: &'f Cell<Option<RecordError>>,
}

impl fmt::Debug for Input<'_, '_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Input")
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}

impl<'a> Input<'a, '_> {
    pub(crate) fn refuse(&self) {
        keep_first(self.fault, RecordError::InvalidField(self.field));
    }

    pub(crate) fn kind(&mut self) -> Option<JsonKind> {
        self.json.kind().ok()
    }

    pub(crate) fn string(&mut self) -> Cow<'a, str> {
        let read = self.json.string();
        self.or_refuse(read)
    }

    fn or_refuse<T: Default>(&self, read: Result<T, JsonError>) -> T {
        read.unwrap_or_else(|JsonError| {
            self.refuse();
            T::default()
        })
    }
}

fn keep_first(fault: &Cell<Option<RecordError>>, error: RecordError) {
    let first = fault.take().unwrap_or(error);
    fault.set(Some(first));
}

/// The members of one object, by the names its record knows.
pub(crate) struct Fields<'a, 'f> {
    values: Vec<(&'static str, JsonReader<'a>)>,
    fault: &'f Cell<Option<RecordError>>,
}

impl<'a, 'f> Fields<'a, 'f> {
    pub(crate) fn open(input: &mut Input<'a, 'f>, names: &[&'static str]) -> Self {
        let mut fields = Self {
            values: Vec::with_capacity(names.len()),
            fault: input.fault,
        };

        if input.json.enter_object().is_err() {
            input.refuse();
            return fields;
        }

        while let Ok(Some(key)) = input.json.next_key() {
            match names.iter().find(|&&name| name == key) {
                Some(&name) if fields.value(name).is_some() => {
                    keep_first(input.fault, RecordError::InvalidField(name));
                }
                Some(&name) => fields.values.push((name, input.json.clone())),
                None => keep_first(input.fault, RecordError::UnknownField(key.into_owned())),
            }

            if input.json.skip().is_err() {
                break;
            }
        }

        fields
    }

    pub(crate) fn field<T: Record>(&self, name: &'static str) -> T {
        let json = self.value(name).unwrap_or_else(|| {
            if !T::CAN_BE_LEFT_OUT {
                keep_first(self.fault, RecordError::MissingField(name));
            }

            JsonReader::new(b"null")
        });

        T::read(&mut Input {
            json,
            field: name,
            fault: self.fault,
        })
    }

    fn value(&self, name: &str) -> Option<JsonReader<'a>> {
        let (_, json) = self.values.iter().find(|(known, _)| *known == name)?;
        Some(json.clone())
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
            self.name(name);
            value.write(self.out);
        }
    }

    pub(crate) fn string(&mut self, name: &str, text: &str) {
        self.name(name);
        write_string(self.out, text);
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
}

/// Every flag is named so that `false` is the usual case, which is left out.
impl Record for bool {
    const CAN_BE_LEFT_OUT: Self = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.json.kind() == Ok(JsonKind::Null) {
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
}

impl Record for u32 {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let read = input.json.u32();
        input.or_refuse(read)
    }

    fn write(&self, out: &mut String) {
        out.push_str(&self.to_string());
    }
}

impl<T: Record> Record for Option<T> {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        (input.json.kind() != Ok(JsonKind::Null)).then(|| T::read(input))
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
}

impl<T: Record> Record for Vec<T> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let mut values = Self::new();
        if input.json.enter_array().is_err() {
            input.refuse();
            return values;
        }

        // A value of the wrong type stays unread, which ends the list.
        while input.json.next_element() == Ok(true) {
            values.push(T::read(input));
        }

        values
    }

    fn write(&self, out: &mut String) {
        out.push('[');
        for (position, value) in self.iter().enumerate() {
            if position > 0 {
                out.push(',');
            }

            value.write(out);
        }

        out.push(']');
    }
}

macro_rules! record {
    ($(#[$attribute:meta])* $record:ident {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty = $name:literal),* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $record {
            $($(#[$field_attribute])* pub $field: $type),*
        }

        impl $crate::record::Record for $record {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let fields = $crate::record::Fields::open(input, &[$($name),*]);
                Self { $($field: fields.field($name)),* }
            }

            fn write(&self, out: &mut String) {
                let mut object = $crate::record::ObjectWriter::open(out);
                $(object.field($name, &self.$field);)*
                object.close();
            }
        }
    };
}
pub(crate) use record;
pub(crate) use shapes::{checked_list, checked_text, one_of, words};

pub use finite_number::FiniteNumber;

#[cfg(test)]
mod tests;
