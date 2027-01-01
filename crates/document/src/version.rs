use std::fmt;

use crate::record::{write_string, Input, Record};

/// Each time that a workbook is opened is another one, also from the same bytes. Its versions
/// and the ids that it gives to new objects have it in them, so neither comes twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening(u64);

impl Opening {
    /// `random` is another number each time, so it can't come from the bytes.
    #[must_use]
    pub const fn new(random: u64) -> Self {
        Self(random)
    }
}

impl fmt::Display for Opening {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:016x}", self.0)
    }
}

/// What a workbook was when somebody looked at it. Two of them are the same or not; they have
/// no order, because those of two openings have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    opening: Opening,
    /// Goes up with each change of the document, also with an undo and with somebody else's.
    /// Rows that arrive late, a calculation and the mark that cells are saved don't count: a
    /// question that waits for its answer would be refused because of them.
    edit: u64,
}

impl Version {
    #[must_use]
    pub const fn first(opening: Opening) -> Self {
        Self { opening, edit: 0 }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        Self {
            edit: self.edit + 1,
            ..self
        }
    }

    /// Apps compare the texts, so only the one that [`fmt::Display`] writes is a version.
    fn from_text(text: &str) -> Option<Self> {
        let (opening, edit) = text.split_once('-')?;
        let version = Self {
            opening: Opening(u64::from_str_radix(opening, 16).ok()?),
            edit: edit.parse().ok()?,
        };
        (version.to_string() == text).then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}", self.opening, self.edit)
    }
}

impl Record for Version {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::from_text(&text), || Self::first(Opening(0)))
    }

    fn write(&self, out: &mut String) {
        write_string(out, &self.to_string());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{Opening, Version};

    #[test]
    fn a_version_has_one_spelling() {
        let version = Version::first(Opening::new(0x6f1c_09a2)).next().next();
        let text = version.to_string();
        assert_eq!(text, "000000006f1c09a2-2");
        assert_eq!(Version::from_text(&text), Some(version));

        for other in [
            "",
            "2",
            "-2",
            "6f1c09a2-2",
            "000000006F1C09A2-2",
            "000000006f1c09a2-02",
            "000000006f1c09a2-+2",
            "000000006f1c09a2-",
            "000000006f1c09a2-2 ",
            "000000006f1c09a2-18446744073709551616",
        ] {
            assert_eq!(Version::from_text(other), None, "{other}");
        }
    }

    #[test]
    fn the_same_edit_of_another_opening_is_another_version() {
        let of = |random| Version::first(Opening::new(random)).next();
        assert_ne!(of(1), of(2));
    }
}
