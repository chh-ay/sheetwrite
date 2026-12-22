/// Record and field, from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProblemKind {
    /// Became U+FFFD.
    InvalidCharacter,

    /// The field keeps the text.
    TextAfterQuote,

    /// The field took the rest of the file.
    UnclosedQuote,

    /// Against the first record that has fields.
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Occurrences {
    pub count: usize,
    pub places: Vec<Place>,
}

impl Occurrences {
    /// Enough to see a pattern; a broken file can have one a field.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub rows_max: usize,
    pub columns_max: usize,

    /// UTF-8 bytes of one field, without its quotes.
    pub field_bytes_max: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Rows,
    Columns,
    FieldBytes {
        /// An open quote is the usual cause of an endless field.
        is_quoted: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError<E> {
    TooLarge { limit: Limit, place: Place },
    Refused(E),
}
