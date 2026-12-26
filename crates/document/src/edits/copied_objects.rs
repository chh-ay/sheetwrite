//! What a copy of cells does with the objects on them, as recorded in Excel.

use sheetwrite_base::{Area, Axis};

use crate::ids::ObjectScope;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::objects::Objects;

pub(super) enum InCopy {
    /// Its formula makes it anew.
    ComesAlong,
    /// Until objects are edits, too. With the word for several of them.
    StaysBehind(&'static str),
    NotOfCells,
}

impl InCopy {
    pub(super) const fn of(object_type: ObjectType) -> Self {
        match object_type {
            ObjectType::SpillHolder => Self::ComesAlong,
            ObjectType::Note => Self::StaysBehind("notes"),
            ObjectType::Link => Self::StaysBehind("links"),
            ObjectType::Merge => Self::StaysBehind("merged cells"),
            ObjectType::ValidationRule => Self::StaysBehind("validation rules"),
            ObjectType::ConditionalFormat => Self::StaysBehind("conditional formats"),
            ObjectType::SparklineGroup => Self::StaysBehind("sparklines"),
            // A copied table that covers another one removes it in Excel, and references to
            // that one become `#REF!`. Its removal has to say so once tables are copied.
            ObjectType::Table => Self::StaysBehind("tables"),
            ObjectType::Picture => Self::StaysBehind("pictures"),
            ObjectType::Chart => Self::StaysBehind("charts"),
            ObjectType::Slicer => Self::StaysBehind("slicers"),
            ObjectType::Timeline => Self::StaysBehind("timelines"),
            ObjectType::ProtectedRange
            | ObjectType::DefinedName
            | ObjectType::NamedView
            | ObjectType::DashboardItem
            | ObjectType::Relationship
            | ObjectType::Measure
            | ObjectType::CalculatedColumn
            | ObjectType::DateTable
            | ObjectType::Hierarchy
            | ObjectType::StoredTable
            | ObjectType::SavedQuery
            | ObjectType::Pivot => Self::NotOfCells,
        }
    }
}

impl Objects {
    /// Whether an object of this type goes with the cells: one on some of them, a table
    /// that has all its cells there, or a drawing that would move with them.
    #[must_use]
    pub fn go_with(&self, scope: &ObjectScope, object_type: ObjectType, cells: Area) -> bool {
        if object_type == ObjectType::Table {
            let mut tables = self.meeting(scope, object_type, &[cells]).into_iter();
            return tables.any(
                |object| matches!(object, DocumentObject::Table(table) if cells.covers(table.area)),
            );
        }

        // Either all objects of a type have an anchor or none.
        let lines = [Axis::Row, Axis::Column].map(|axis| cells.lines(axis));
        self.are_on(scope, object_type, cells)
            || self
                .of_types(&[object_type])
                .filter(|(own_scope, _)| *own_scope == scope)
                .map_while(|(_, object)| object.anchor())
                .any(|anchor| anchor.follows_cut(&lines))
    }
}
