use crate::ids::ObjectId;
use crate::object::change::ObjectKey;
use crate::object::ObjectType;

/// Why a change isn't made. A key names the object that is in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectRefusal {
    NotFound(ObjectKey),
    CellHasNote(ObjectKey),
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
}

impl ObjectRefusal {
    /// The stable name of the reason, for programs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not-found",
            Self::CellHasNote(_) => "cell-has-note",
            Self::OverlapsMerge(_) => "overlaps-merge",
            Self::TearsMerge(_) => "tears-merge",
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
        }
    }

    /// The object that is in the way; `None` when there are too many.
    #[must_use]
    pub const fn object(&self) -> Option<&ObjectKey> {
        match self {
            Self::TooMany(_) => None,
            Self::NotFound(key)
            | Self::CellHasNote(key)
            | Self::OverlapsMerge(key)
            | Self::TearsMerge(key)
            | Self::TooManyAreas(key)
            | Self::NameTaken(key)
            | Self::RelatesTableToItself(key)
            | Self::ColumnsAlreadyRelated(key)
            | Self::TablesAlreadyRelated(key)
            | Self::ClosesRelationshipCycle(key)
            | Self::OutputTableTaken(key)
            | Self::JoinsMissingQuery { query: key, .. }
            | Self::JoinsItself(key) => Some(key),
        }
    }
}
