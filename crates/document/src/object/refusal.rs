use crate::ids::ObjectId;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::pivot::PivotProblem;
use crate::problem::ProblemCode;

/// Why a change isn't made. A key names the object that is in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectRefusal {
    NotFound(ObjectKey),
    CellHasNote(ObjectKey),
    CellHasSparkline(ObjectKey),
    OverlapsMerge(ObjectKey),
    /// The edit would move or clear only a part of the merge.
    TearsMerge(ObjectKey),
    OverlapsTable(ObjectKey),
    /// The edit would move only a part of a table's rows or columns.
    TearsTable(ObjectKey),
    /// The edit would remove the header, but not the whole table.
    RemovesTableHeader(ObjectKey),
    /// The edit would remove every row between the header and the totals.
    /// [`crate::Document::rows_to_remove`] tells which ones to leave.
    RemovesTableRows(ObjectKey),
    /// The table has more or fewer columns than its area, or no row for data.
    TableDoesntFitItsArea(ObjectKey),
    /// With the references after the edit, a formula would be longer than Excel's
    /// longest.
    FormulaTooLong(ObjectKey),
    /// Only the engine knows the language of formulas, so it asks for this refusal.
    FormulaUnreadable(ObjectKey),
    /// Cells of the protected range would part from the ones that say whether they
    /// are locked. Whole rows can move.
    PartsCellsFromLock(ObjectKey),
    /// The edit would leave the object in more pieces than it can have.
    TooManyAreas(ObjectKey),
    /// The workbook can't hold one more of this type.
    TooMany(ObjectType),
    /// A list of the object is full, because somebody else has added to it meanwhile.
    TooManyEntries(ObjectKey),
    NameTaken(ObjectKey),
    RelatesTableToItself(ObjectKey),
    ColumnsAlreadyRelated(ObjectKey),
    /// Two tables have one active relationship at most.
    TablesAlreadyRelated(ObjectKey),
    ClosesRelationshipCycle(ObjectKey),
    /// The query loads to the same table.
    OutputTableTaken(ObjectKey),
    JoinsMissingQuery {
        query: ObjectKey,
        missing_id: ObjectId,
    },
    JoinsItself(ObjectKey),
    PivotHasProblem {
        pivot: ObjectKey,
        problem: PivotProblem,
    },
    /// The slicer or timeline filters pivots that don't belong together.
    PivotsReadDifferentSources(ObjectKey),
    OverlapsDashboardItem(ObjectKey),
    /// A dashboard item is only on a dashboard, and a table only on a worksheet.
    WrongKindOfSheet(ObjectKey),
    /// The image has to be added before the picture that shows it.
    ImageNotFound(ObjectKey),
}

impl ObjectRefusal {
    #[must_use]
    pub const fn code(&self) -> ProblemCode {
        match self {
            Self::NotFound(_) => ProblemCode::ObjectNotFound,
            Self::CellHasNote(_) => ProblemCode::CellHasNote,
            Self::CellHasSparkline(_) => ProblemCode::CellHasSparkline,
            Self::OverlapsMerge(_) => ProblemCode::OverlapsMerge,
            Self::TearsMerge(_) => ProblemCode::SplitsMerge,
            Self::OverlapsTable(_) => ProblemCode::OverlapsTable,
            Self::TearsTable(_) => ProblemCode::SplitsTable,
            Self::RemovesTableHeader(_) => ProblemCode::RemovesTableHeader,
            Self::RemovesTableRows(_) => ProblemCode::RemovesTableRows,
            Self::TableDoesntFitItsArea(_) => ProblemCode::TableDoesntFitItsArea,
            Self::FormulaTooLong(_) => ProblemCode::FormulaTooLong,
            Self::FormulaUnreadable(_) => ProblemCode::FormulaSyntax,
            Self::PartsCellsFromLock(_) => ProblemCode::PartsCellsFromLock,
            Self::TooManyAreas(_) => ProblemCode::TooManyAreas,
            Self::TooMany(_) => ProblemCode::TooManyObjects,
            Self::TooManyEntries(_) => ProblemCode::TooManyEntries,
            Self::NameTaken(_) => ProblemCode::NameTaken,
            Self::RelatesTableToItself(_) => ProblemCode::RelatesTableToItself,
            Self::ColumnsAlreadyRelated(_) => ProblemCode::ColumnsAlreadyRelated,
            Self::TablesAlreadyRelated(_) => ProblemCode::TablesAlreadyRelated,
            Self::ClosesRelationshipCycle(_) => ProblemCode::ClosesRelationshipCycle,
            Self::OutputTableTaken(_) => ProblemCode::OutputTableTaken,
            Self::JoinsMissingQuery { .. } => ProblemCode::JoinsMissingQuery,
            Self::JoinsItself(_) => ProblemCode::JoinsItself,
            Self::PivotHasProblem { .. } => ProblemCode::PivotHasProblem,
            Self::PivotsReadDifferentSources(_) => ProblemCode::PivotsReadDifferentSources,
            Self::OverlapsDashboardItem(_) => ProblemCode::OverlapsDashboardItem,
            Self::WrongKindOfSheet(_) => ProblemCode::WrongKindOfSheet,
            Self::ImageNotFound(_) => ProblemCode::ImageNotFound,
        }
    }

    /// As a sentence.
    #[must_use]
    pub const fn message(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "There is no such object any more.",
            Self::CellHasNote(_) => "The cell has a note already.",
            Self::CellHasSparkline(_) => "The cell has a sparkline already.",
            Self::OverlapsMerge(_) => "Some of the cells are merged already.",
            Self::TearsMerge(_) => "The edit has only a part of the merged cells.",
            Self::OverlapsTable(_) => "Some of the cells are in a table.",
            Self::TearsTable(_) => "Only a part of the table would move.",
            Self::RemovesTableHeader(_) => "The table would lose its header.",
            Self::RemovesTableRows(_) => "The table would lose all its rows.",
            Self::TableDoesntFitItsArea(_) => {
                "The table has more or fewer columns than its area, or no row for data."
            }
            Self::FormulaTooLong(_) => "A formula would be longer than Excel's longest.",
            Self::FormulaUnreadable(_) => {
                "The formula can't be read, or it names a sheet that doesn't exist."
            }
            Self::PartsCellsFromLock(_) => {
                "Cells would part from the ones that say whether they are locked."
            }
            Self::TooManyAreas(_) => "The object would be in more pieces than it can have.",
            Self::TooMany(_) => "The workbook can't hold one more of this type.",
            Self::TooManyEntries(_) => "A list of the object can't hold one more entry.",
            Self::NameTaken(_) => "The name is taken.",
            Self::RelatesTableToItself(_) => "A table would be related to itself.",
            Self::ColumnsAlreadyRelated(_) => "These columns are related already.",
            Self::TablesAlreadyRelated(_) => "These tables have an active relationship already.",
            Self::ClosesRelationshipCycle(_) => "The relationships would form a circle.",
            Self::OutputTableTaken(_) => "Another query loads to the same table.",
            Self::JoinsMissingQuery { .. } => "The query joins one that doesn't exist.",
            Self::JoinsItself(_) => "The query would join itself.",
            Self::PivotHasProblem { .. } => "The pivot table can't be made this way.",
            Self::PivotsReadDifferentSources(_) => "The pivot tables don't have the same source.",
            Self::OverlapsDashboardItem(_) => "Another item is in that place.",
            Self::WrongKindOfSheet(_) => "A sheet of this kind can't have it.",
            Self::ImageNotFound(_) => "The image isn't in the workbook.",
        }
    }

    /// The object that is in the way; `None` when there are too many.
    #[must_use]
    pub const fn object(&self) -> Option<&ObjectKey> {
        match self {
            Self::TooMany(_) => None,
            Self::NotFound(key)
            | Self::CellHasNote(key)
            | Self::CellHasSparkline(key)
            | Self::OverlapsMerge(key)
            | Self::TearsMerge(key)
            | Self::OverlapsTable(key)
            | Self::TearsTable(key)
            | Self::RemovesTableHeader(key)
            | Self::RemovesTableRows(key)
            | Self::TableDoesntFitItsArea(key)
            | Self::FormulaTooLong(key)
            | Self::FormulaUnreadable(key)
            | Self::PartsCellsFromLock(key)
            | Self::TooManyAreas(key)
            | Self::TooManyEntries(key)
            | Self::NameTaken(key)
            | Self::RelatesTableToItself(key)
            | Self::ColumnsAlreadyRelated(key)
            | Self::TablesAlreadyRelated(key)
            | Self::ClosesRelationshipCycle(key)
            | Self::OutputTableTaken(key)
            | Self::JoinsMissingQuery { query: key, .. }
            | Self::JoinsItself(key)
            | Self::PivotHasProblem { pivot: key, .. }
            | Self::PivotsReadDifferentSources(key)
            | Self::OverlapsDashboardItem(key)
            | Self::WrongKindOfSheet(key)
            | Self::ImageNotFound(key) => Some(key),
        }
    }
}
