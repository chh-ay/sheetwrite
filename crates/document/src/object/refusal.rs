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
