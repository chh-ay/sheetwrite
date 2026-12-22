use crate::record::{write_string, Input, Record};

const ID_UNITS_MAX: usize = 128;

/// The id of a note, a link or another object on a sheet, in files and between
/// peers. Objects of one type on one sheet have different ids.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SheetObjectId(Box<str>);

impl SheetObjectId {
    /// `None` for an id that is empty, too long, has white space at an end or
    /// holds a control character.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        let is_valid = !id.is_empty()
            && id.trim() == id
            && !id.contains(char::is_control)
            && is_within(id, ID_UNITS_MAX);

        is_valid.then(|| Self(Box::from(id)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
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

/// Lengths count UTF-16 units, as JavaScript and Excel do.
pub(crate) fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}

impl Record for SheetObjectId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(&input.string()).unwrap_or_else(|| {
            input.refuse();
            Self(Box::from("refused"))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

#[cfg(test)]
mod tests;
