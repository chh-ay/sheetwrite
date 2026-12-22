use crate::ids::ObjectId;
use crate::object::change::ObjectKey;
use crate::object::ObjectType;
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
