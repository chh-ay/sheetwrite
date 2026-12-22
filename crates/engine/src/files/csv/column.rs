//! What each column of a file became.

use sheetwrite_delimited::{Occurrences, Place};

use super::field::{ColumnType, FieldValue};
use crate::eval::text_entry::EntryFormat;

/// What the caller asks of one column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnRequest {
    /// Each field converts by the file's rule.
    Unset,
    Typed(ColumnType),
    /// The column does not reach the sheet.
    Skip,
}

/// What a cell holds, as a column's type names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Text,
    Number,
    Date,
    Boolean,
    Error,
    Formula,
}

impl Kind {
    const COUNT: usize = 6;
    /// The kinds a column can have as its type; the rest are exceptions in it.
    const TYPES: [(Self, ColumnType); 4] = [
        (Self::Text, ColumnType::Text),
        (Self::Number, ColumnType::Number),
        (Self::Date, ColumnType::Date),
        (Self::Boolean, ColumnType::Boolean),
    ];

    const fn of(value: FieldValue) -> Self {
        match value {
            FieldValue::Text => Self::Text,
            FieldValue::Entry(entry) if entry.format.is_date() || entry.format.is_time() => {
                Self::Date
            }
            FieldValue::Entry(_) => Self::Number,
            FieldValue::Boolean(_) => Self::Boolean,
            FieldValue::Error(_) => Self::Error,
            FieldValue::Formula => Self::Formula,
        }
    }

    const fn slot(self) -> usize {
        self as usize
    }
}

/// The cells of one column, counted by what they hold.
#[derive(Clone, Debug)]
pub(crate) struct Column {
    pub(crate) request: ColumnRequest,
    /// A sampled field is an identifier, so every field stays text.
    pub(crate) holds_identifiers: bool,
    /// The place of the first of each kind below the first record, and how
    /// many there are. Blanks are not counted.
    kinds: [Occurrences; Kind::COUNT],
    /// The first record's field is text: it may name the column, so it
    /// doesn't decide the type.
    first_is_text: bool,
    format: EntryFormat,
}

/// A column's type and its exceptions.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColumnSummary {
    /// `None` for a column without a value below the first record.
    pub(crate) column_type: Option<ColumnType>,
    /// The number format of its first number or date.
    pub(crate) format: EntryFormat,
    /// Cells that hold something else than the type.
    pub(crate) others: Occurrences,
}

impl Column {
    pub(crate) fn new(request: ColumnRequest) -> Self {
        Self {
            request,
            holds_identifiers: false,
            kinds: Default::default(),
            first_is_text: false,
            format: EntryFormat::General,
        }
    }

    /// Counts a cell. A text in the first record is noted and not counted.
    #[inline]
    pub(crate) fn note(&mut self, value: FieldValue, place: Place) {
        let kind = Kind::of(value);
        if place.row == 0 && kind == Kind::Text {
            self.first_is_text = true;
            return;
        }
        if let FieldValue::Entry(entry) = value {
            if self.format == EntryFormat::General {
                self.format = entry.format;
            }
        }
        self.kinds[kind.slot()].add(place);
    }

    pub(crate) fn summary(&self) -> ColumnSummary {
        let column_type = match self.request {
            ColumnRequest::Typed(column_type) => Some(column_type),
            ColumnRequest::Unset | ColumnRequest::Skip => self.commonest_type(),
        };
        let mut others = Occurrences::default();
        for (slot, found) in self.kinds.iter().enumerate() {
            let is_type = Kind::TYPES
                .iter()
                .any(|&(kind, named)| kind.slot() == slot && Some(named) == column_type);
            if !is_type {
                others.count += found.count;
                others.places.extend_from_slice(&found.places);
            }
        }
        others.places.sort_unstable_by_key(|place| place.row);
        others.places.truncate(Occurrences::PLACES_MAX);
        ColumnSummary {
            column_type,
            format: self.format,
            others,
        }
    }

    fn commonest_type(&self) -> Option<ColumnType> {
        let mut commonest = None;
        let mut most = 0;
        for (kind, column_type) in Kind::TYPES {
            let count = self.kinds[kind.slot()].count;
            if count > most {
                commonest = Some(column_type);
                most = count;
            }
        }
        commonest.or_else(|| self.first_is_text.then_some(ColumnType::Text))
    }
}
