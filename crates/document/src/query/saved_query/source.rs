use super::locator::PublicLocator;
use crate::address::column_id::is_a_name;
use crate::address::column_id::ColumnId;
use crate::address::column_id::ColumnName;
use crate::record::{
    checked_list, checked_text, choice, one_of, record, write_list, write_string, Input, Record,
};
use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Axis;

pub(super) const COLUMN_COUNT_MAX: usize = usize_from_u32(Axis::Column.length());
const PATH_LENGTH_MAX: usize = 64;

checked_text! {
    /// What the host calls the source. It adds user names and passwords itself.
    SourceId: is_a_name
}

choice! {
    QueryColumnType {
        Number = "number",
        Logical = "logical",
        Text = "text",
        Date = "date",
        DateTime = "dateTime",
        /// Each value keeps its own type.
        Mixed = "mixed",
    }
}

record! {
    QueryColumn {
        id: ColumnId = "id",
        /// What the source calls it, such as a CSV header.
        name: ColumnName = "name",
        column_type: QueryColumnType = "type",
    }
}

checked_list! {
    QueryColumns of QueryColumn, up to COLUMN_COUNT_MAX, if |columns: &[QueryColumn]| {
        !columns.is_empty()
    }
}

/// One ASCII character that no quoted field or line end needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delimiter(u8);

impl Delimiter {
    pub const COMMA: Self = Self(b',');

    #[must_use]
    pub fn new(character: u8) -> Option<Self> {
        let is_free = character.is_ascii() && !matches!(character, 0 | b'"' | b'\n' | b'\r');
        is_free.then_some(Self(character))
    }

    #[must_use]
    pub const fn character(self) -> u8 {
        self.0
    }
}

impl Record for Delimiter {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        let Some(text) = Option::<String>::read(input) else {
            return Self::COMMA;
        };

        let delimiter = match text.as_bytes() {
            [character] => Self::new(*character),
            _ => None,
        };

        input.checked(delimiter, || Self::COMMA)
    }

    fn write(&self, out: &mut String) {
        write_string(out, char::from(self.0).encode_utf8(&mut [0; 4]));
    }

    fn is_left_out(&self) -> bool {
        *self == Self::COMMA
    }
}

/// Member names from the root of a JSON document to its list of records. Empty
/// when the root is the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordPath(Vec<String>);

impl RecordPath {
    #[must_use]
    pub fn new(members: Vec<String>) -> Option<Self> {
        (members.len() <= PATH_LENGTH_MAX).then_some(Self(members))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

impl Record for RecordPath {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }

        Self(input.list(PATH_LENGTH_MAX))
    }

    fn write(&self, out: &mut String) {
        write_list(out, &self.0);
    }

    fn is_left_out(&self) -> bool {
        self.0.is_empty()
    }
}

record! {
    CsvSource {
        source_id: SourceId = "sourceId",
        locator: Option<PublicLocator> = "locator",
        columns: QueryColumns = "columns",
        delimiter: Delimiter = "delimiter",
        /// The columns are then in the order of the file.
        has_no_header_row: bool = "hasNoHeaderRow",
        /// Otherwise an empty field has no value.
        keeps_empty_text: bool = "keepsEmptyText",
    }
}

record! {
    JsonSource {
        source_id: SourceId = "sourceId",
        locator: Option<PublicLocator> = "locator",
        columns: QueryColumns = "columns",
        path: RecordPath = "path",
    }
}

record! {
    /// The app hands over the columns itself.
    HostSource {
        source_id: SourceId = "sourceId",
        columns: QueryColumns = "columns",
    }
}

one_of! {
    QuerySource {
        Csv(CsvSource) = "csv",
        Json(JsonSource) = "json",
        Host(HostSource) = "host",
    }
}

impl QuerySource {
    #[must_use]
    pub const fn columns(&self) -> &QueryColumns {
        match self {
            Self::Csv(source) => &source.columns,
            Self::Json(source) => &source.columns,
            Self::Host(source) => &source.columns,
        }
    }
}
