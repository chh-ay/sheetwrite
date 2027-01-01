use std::cell::Cell;
use std::rc::Rc;

use crate::record::{write_string, Input, Record};
use crate::text_rules::is_within;

/// Of an id that is made here.
const ID_UNITS_MAX: usize = 255;

/// The id in files and between peers, not the engine's live handle.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(Rc<str>);

impl SheetId {
    /// `None` for an empty one. A file can have any other: apps make them.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        (!id.is_empty()).then(|| Self(Rc::from(id)))
    }

    pub(crate) fn stand_in() -> Self {
        Self(Rc::from(""))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for SheetId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let id = input.string();
        input.checked(Self::new(&id), Self::stand_in)
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}

/// Where an object belongs. Its id is its own among those of its type there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectScope {
    Workbook,
    Sheet(SheetId),
}

/// The id of a note, a link or another object, in files and between peers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(Rc<str>);

impl ObjectId {
    /// `None` for an empty one. A file can have any other: apps make them.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        (!id.is_empty()).then(|| Self(Rc::from(id)))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Every peer makes the same one for a name that it adds.
    pub(crate) fn of_name(name: &str) -> Self {
        Self(Rc::from(name.to_lowercase()))
    }

    /// This id, or the one with the lowest number that is free. Every peer makes the same one.
    pub(crate) fn first_free(self, is_taken: impl Fn(&Self) -> bool) -> Self {
        let mut id = self.clone();
        for number in 2.. {
            if !is_taken(&id) {
                break;
            }

            id = self.with_number(number);
        }

        id
    }

    /// `n1` becomes `n1-2`. Every peer makes the same one.
    pub(crate) fn with_number(&self, number: u32) -> Self {
        let ending = format!("-{number}");
        let mut start = self.0.to_string();
        while !is_within(&start, ID_UNITS_MAX - ending.len()) {
            start.pop();
        }

        Self(Rc::from(start + &ending))
    }
}

/// Ids for objects and sheets that a person makes. Nobody else who edits the same workbook gets one of
/// them, and later ones come after earlier ones.
#[derive(Debug)]
pub struct NewIds {
    start: String,
    given_count: Cell<u32>,
}

impl NewIds {
    /// `random` is another number each time that a workbook is opened, also when it is opened
    /// from the same bytes again. So it can't come from them.
    #[must_use]
    pub fn new(random: u64) -> Self {
        Self {
            start: format!("n{random:016x}"),
            given_count: Cell::new(0),
        }
    }

    pub fn next(&self) -> ObjectId {
        ObjectId(self.next_text())
    }

    pub fn next_of_sheet(&self) -> SheetId {
        SheetId(self.next_text())
    }

    fn next_text(&self) -> Rc<str> {
        let number = self.given_count.get() + 1;
        self.given_count.set(number);
        Rc::from(format!("{}-{number:010}", self.start))
    }
}

impl Record for ObjectId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let id = input.string();
        input.checked(Self::new(&id), || Self(Rc::from("")))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}

#[cfg(test)]
mod tests;
