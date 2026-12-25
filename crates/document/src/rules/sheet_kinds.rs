use crate::object_type::ObjectType;
use crate::tabs::SheetKind;

/// Whether a sheet of this kind can have such an object on it.
pub(crate) const fn can_have(kind: SheetKind, object_type: ObjectType) -> bool {
    match object_type {
        ObjectType::Chart => true,
        ObjectType::DashboardItem => matches!(kind, SheetKind::Dashboard),
        ObjectType::Note
        | ObjectType::Link
        | ObjectType::Merge
        | ObjectType::ProtectedRange
        | ObjectType::SpillHolder
        | ObjectType::Table
        | ObjectType::DefinedName
        | ObjectType::ValidationRule
        | ObjectType::ConditionalFormat
        | ObjectType::NamedView
        | ObjectType::Picture
        | ObjectType::SparklineGroup
        | ObjectType::Slicer
        | ObjectType::Timeline
        | ObjectType::Relationship
        | ObjectType::Measure
        | ObjectType::CalculatedColumn
        | ObjectType::DateTable
        | ObjectType::Hierarchy
        | ObjectType::StoredTable
        | ObjectType::SavedQuery
        | ObjectType::LinkedWorkbook
        | ObjectType::Pivot => matches!(kind, SheetKind::Worksheet),
    }
}
