use crate::ids::ObjectId;
use crate::object::change::ObjectKey;
use crate::object_type::ObjectType;
use crate::pivot::PivotProblem;

/// Why a change isn't made. A key names the object that is in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectRefusal {
    NotFound(ObjectKey),
    CellHasNote(ObjectKey),
    CellHasSparkline(ObjectKey),
    OverlapsMerge(ObjectKey),
    /// The edit would move only a part of the merge.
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
    /// Cells of the protected range would part from the ones that say whether they
    /// are locked. Whole rows can move.
    PartsCellsFromLock(ObjectKey),
    /// The edit would leave the object in more pieces than it can have.
    TooManyAreas(ObjectKey),
    /// The workbook can't hold one more of this type.
    TooMany(ObjectType),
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
    /// The image has to be added before the picture that shows it.
    ImageNotFound(ObjectKey),
}

impl ObjectRefusal {
    /// As [`crate::ChangeRefusal::is_same_for_everybody`].
    pub(crate) const fn is_same_for_everybody(&self) -> bool {
        match self {
            // Images come on their own way, and this one may still be on it.
            Self::ImageNotFound(_) => false,
            Self::NotFound(_)
            | Self::CellHasNote(_)
            | Self::CellHasSparkline(_)
            | Self::OverlapsMerge(_)
            | Self::TearsMerge(_)
            | Self::OverlapsTable(_)
            | Self::TearsTable(_)
            | Self::RemovesTableHeader(_)
            | Self::RemovesTableRows(_)
            | Self::TableDoesntFitItsArea(_)
            | Self::FormulaTooLong(_)
            | Self::PartsCellsFromLock(_)
            | Self::TooManyAreas(_)
            | Self::TooMany(_)
            | Self::NameTaken(_)
            | Self::RelatesTableToItself(_)
            | Self::ColumnsAlreadyRelated(_)
            | Self::TablesAlreadyRelated(_)
            | Self::ClosesRelationshipCycle(_)
            | Self::OutputTableTaken(_)
            | Self::JoinsMissingQuery { .. }
            | Self::JoinsItself(_)
            | Self::PivotHasProblem { .. }
            | Self::PivotsReadDifferentSources(_)
            | Self::OverlapsDashboardItem(_) => true,
        }
    }

    /// The stable name of the reason, for programs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not-found",
            Self::CellHasNote(_) => "cell-has-note",
            Self::CellHasSparkline(_) => "cell-has-sparkline",
            Self::OverlapsMerge(_) => "overlaps-merge",
            Self::TearsMerge(_) => "tears-merge",
            Self::OverlapsTable(_) => "overlaps-table",
            Self::TearsTable(_) => "tears-table",
            Self::RemovesTableHeader(_) => "removes-table-header",
            Self::RemovesTableRows(_) => "removes-table-rows",
            Self::TableDoesntFitItsArea(_) => "table-doesnt-fit-its-area",
            Self::FormulaTooLong(_) => "formula-too-long",
            Self::PartsCellsFromLock(_) => "parts-cells-from-lock",
            Self::TooManyAreas(_) => "too-many-areas",
            Self::TooMany(_) => "too-many-objects",
            Self::NameTaken(_) => "name-taken",
            Self::RelatesTableToItself(_) => "relates-table-to-itself",
            Self::ColumnsAlreadyRelated(_) => "columns-already-related",
            Self::TablesAlreadyRelated(_) => "tables-already-related",
            Self::ClosesRelationshipCycle(_) => "closes-relationship-cycle",
            Self::OutputTableTaken(_) => "output-table-taken",
            Self::JoinsMissingQuery { .. } => "joins-missing-query",
            Self::JoinsItself(_) => "joins-itself",
            Self::PivotHasProblem { .. } => "pivot-has-problem",
            Self::PivotsReadDifferentSources(_) => "pivots-read-different-sources",
            Self::OverlapsDashboardItem(_) => "overlaps-dashboard-item",
            Self::ImageNotFound(_) => "image-not-found",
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
            | Self::PartsCellsFromLock(key)
            | Self::TooManyAreas(key)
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
            | Self::ImageNotFound(key) => Some(key),
        }
    }
}
