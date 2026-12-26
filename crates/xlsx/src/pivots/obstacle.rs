/// Why a pivot of a file can't be read. Its cells then stay as plain values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PivotObstacle {
    Unreadable,
    NoName,
    NoCache,
    NoPlace,
    OtherSource,
    OtherWorkbook,
    UnknownSourceName,
    MissingSourceSheet,
    MissingSourceTable,
    NoSourceArea,
    OtherFields,
    MissingField,
    GroupedGroup,
    UnknownGrouping,
    CalculatedFieldOnAxis,
    UnknownItem,
    ItemsWithoutData,
    CustomSubtotals,
    UnknownSummary,
    UnknownShownAs,
    UnknownFilter,
    EverythingFiltered,
    UnknownSort,
    TooLarge,
}

impl PivotObstacle {
    /// Follows "wasn't read as a pivot, because".
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Unreadable => "its part of the file is damaged",
            Self::NoName => "it has no name",
            Self::NoCache => "the file has no cache for it",
            Self::NoPlace => "the file doesn't say where it is",
            Self::OtherSource => "its data comes from outside the workbook",
            Self::OtherWorkbook => "it reads another workbook",
            Self::UnknownSourceName => "the name of its source is neither a table nor cells",
            Self::MissingSourceSheet => "the sheet with its data is missing",
            Self::MissingSourceTable => "the table with its data is missing",
            Self::NoSourceArea => "the file doesn't say which cells it reads",
            Self::OtherFields => "its fields don't match the columns of its source",
            Self::MissingField => "it names a field that it doesn't have",
            Self::GroupedGroup => "it groups a field that is grouped already",
            Self::UnknownGrouping => "one of its groupings can't be read",
            Self::CalculatedFieldOnAxis => "it has a calculated field outside its values",
            Self::UnknownItem => "it names an item that its cache doesn't have",
            Self::ItemsWithoutData => "it shows items without data",
            Self::CustomSubtotals => "it has subtotals of its own choice",
            Self::UnknownSummary => "one of its summaries can't be read",
            Self::UnknownShownAs => "one of its values is shown in a way that can't be read",
            Self::UnknownFilter => "one of its filters can't be read",
            Self::EverythingFiltered => "its filter leaves nothing",
            Self::UnknownSort => "it is sorted by a value that can't be found",
            Self::TooLarge => "it has more fields or items than a pivot can have here",
        }
    }
}
