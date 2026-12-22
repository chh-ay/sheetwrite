use std::rc::Rc;

use crate::record::{write_string, Input, Record};
use crate::text_rules::{is_id, is_within};

const ID_UNITS_MAX: usize = 255;

/// The id in files and between peers, not the engine's live handle.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(Rc<str>);

impl SheetId {
    /// `None` for an id that is empty, longer than 255 UTF-16 units, has white
    /// space at an end or holds a control character.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        is_id(id, ID_UNITS_MAX).then(|| Self(Rc::from(id)))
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
}

/// Where an object belongs. Its id is its own among those of its type there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ObjectScope {
    Workbook,
    Sheet(SheetId),
}

/// The id of a note, a link or another object, in files and between peers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ObjectId(Box<str>);

impl ObjectId {
    /// `None` for an id that is empty, too long, has white space at an end or
    /// holds a control character.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        is_id(id, ID_UNITS_MAX).then(|| Self(Box::from(id)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }

    /// Sorts before every id, and is none itself.
    pub(crate) fn before_all() -> Self {
        Self(Box::default())
    }

    /// `n1` becomes `n1-2`. Every peer makes the same one.
    pub(crate) fn with_number(&self, number: u32) -> Self {
        let ending = format!("-{number}");
        let mut start = self.0.to_string();
        while !is_within(&start, ID_UNITS_MAX - ending.len()) {
            start.pop();
        }

        Self((start + &ending).into_boxed_str())
    }
}

impl Record for ObjectId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let id = input.string();
        input.checked(Self::new(&id), || Self(Box::default()))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

#[cfg(test)]
mod tests;
