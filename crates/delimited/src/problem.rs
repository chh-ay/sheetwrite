//! What a read found in a file that a person should know about, with the
//! place of each. A problem never stops a read; what stops one is a
//! [`ReadError`].

/// A field: its record and its position in the record, both from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// Bytes that are no character in the encoding became U+FFFD.
    InvalidCharacter,
    /// Text came after a field's closing quote, and the field keeps it.
    TextAfterQuote,
    /// A quote was never closed, so its field took the rest of the file.
    UnclosedQuote,
    /// A record has more or fewer fields than the first one that has any.
    UnevenRow,
}

impl ProblemKind {
    pub const ALL: [Self; 4] = [
        Self::InvalidCharacter,
        Self::TextAfterQuote,
        Self::UnclosedQuote,
        Self::UnevenRow,
    ];
}

/// The places of one kind of problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Occurrences {
    pub count: usize,
    /// The first [`Occurrences::PLACES_MAX`] places, in file order.
    pub places: Vec<Place>,
}

impl Occurrences {
    /// Enough places to find a pattern; a broken file can have one a field.
    pub const PLACES_MAX: usize = 10;

    pub fn add(&mut self, place: Place) {
        self.count += 1;
        if self.places.len() < Self::PLACES_MAX {
            self.places.push(place);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    invalid_character: Occurrences,
    text_after_quote: Occurrences,
    unclosed_quote: Occurrences,
    uneven_row: Occurrences,
}

impl Problems {
    #[must_use]
    pub const fn of(&self, kind: ProblemKind) -> &Occurrences {
        match kind {
            ProblemKind::InvalidCharacter => &self.invalid_character,
            ProblemKind::TextAfterQuote => &self.text_after_quote,
            ProblemKind::UnclosedQuote => &self.unclosed_quote,
            ProblemKind::UnevenRow => &self.uneven_row,
        }
    }

    pub(crate) fn add(&mut self, kind: ProblemKind, place: Place) {
        let occurrences = match kind {
            ProblemKind::InvalidCharacter => &mut self.invalid_character,
            ProblemKind::TextAfterQuote => &mut self.text_after_quote,
            ProblemKind::UnclosedQuote => &mut self.unclosed_quote,
            ProblemKind::UnevenRow => &mut self.uneven_row,
        };
        occurrences.add(place);
    }
}

/// The most a file may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub rows_max: usize,
    pub columns_max: usize,
    /// UTF-8 bytes of one field, without its quotes.
    pub field_bytes_max: usize,
}

/// The limit a file passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Rows,
    Columns,
    FieldBytes {
        /// The field's quote was never closed in the text read so far, the
        /// usual cause of an endless field.
        is_quoted: bool,
    },
}

/// Why a read stopped before the end of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError<E> {
    TooLarge {
        limit: Limit,
        place: Place,
    },
    /// The receiver of the records refused one.
    Refused(E),
}
