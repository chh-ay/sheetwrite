use crate::areas::Areas;
use crate::formula::FormulaChange;
use crate::ids::ObjectScope;
use crate::moved_cells::{FollowsCells, OwnFormulas};
use crate::record::{are_all_fields, choice, ChangedByField};

/// The edits that can change objects of a type when cells move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedBy {
    ItsOwnSheet,
    /// Also those of the sheets that it names in a formula or a name. Such a type
    /// implements `OwnFormulas` itself.
    NamedSheets,
    AnySheet,
}

macro_rules! object_types {
    (
        resident { $($variant:ident($object:ty) = $name:literal on $($scope:ident)|+, moved by $edits:ident),* $(,)? }
        on_demand { $($later:ident($later_object:ty) = $later_name:literal on $($later_scope:ident)|+, moved by $later_edits:ident),* $(,)? }
    ) => {
        choice! {
            #[derive(PartialOrd, Ord)]
            ObjectType {
                $($variant = $name,)*
                $($later = $later_name),*
            }
        }

        impl ObjectType {
            pub(crate) const fn moved_by(self) -> MovedBy {
                match self {
                    $(Self::$variant => MovedBy::$edits,)*
                    $(Self::$later => MovedBy::$later_edits),*
                }
            }

            pub(crate) const fn can_be_on(self, scope: &ObjectScope) -> bool {
                match self {
                    $(Self::$variant => {
                        matches!(scope, $(ObjectScope::$scope { .. })|+)
                    })*
                    $(Self::$later => {
                        matches!(scope, $(ObjectScope::$later_scope { .. })|+)
                    }),*
                }
            }
        }
    };
}

/// Every type of object. Whoever adds one adds a line here, a `record!` with a field
/// `id: ObjectId`, and `FollowsCells` for it; the compiler then names the other places
/// that have to say something about it.
///
/// A line says where its objects can be: `on Sheet`, `on Workbook` or
/// `on Sheet | Workbook`. After `moved by`, it names the edits that can change its objects
/// when cells move, see [`MovedBy`]. The code of `resident` types is always there, see
/// `on_demand_object.rs` for the others. A large type is in a `Box`, because every object
/// of its group takes the space of the largest one.
macro_rules! object_kinds {
    ($then:ident) => {
        $then! {
            resident {
                Note(crate::note::Note) = "note" on Sheet, moved by ItsOwnSheet,
                Link(crate::link::Link) = "link" on Sheet, moved by ItsOwnSheet,
                Merge(crate::merge::Merge) = "merge" on Sheet, moved by ItsOwnSheet,
                ProtectedRange(crate::protected_range::ProtectedRange) = "protectedRange" on Sheet, moved by NamedSheets,
                SpillHolder(crate::spill_holder::SpillHolder) = "spillHolder" on Sheet, moved by ItsOwnSheet,
                Table(Box<crate::table::Table>) = "table" on Sheet, moved by NamedSheets,
                DefinedName(crate::defined_name::DefinedName) = "name" on Sheet | Workbook, moved by NamedSheets,
            }
            on_demand {
                ValidationRule(Box<crate::validation_rule::ValidationRule>) = "validationRule" on Sheet, moved by NamedSheets,
                ConditionalFormat(Box<crate::conditional_format::ConditionalFormat>) = "conditionalFormat" on Sheet, moved by NamedSheets,
                NamedView(crate::named_view::NamedView) = "namedView" on Sheet, moved by AnySheet,
                Picture(Box<crate::picture::Picture>) = "picture" on Sheet, moved by AnySheet,
                SparklineGroup(Box<crate::sparkline::SparklineGroup>) = "sparklineGroup" on Sheet, moved by AnySheet,
                Chart(Box<crate::chart::Chart>) = "chart" on Sheet, moved by AnySheet,
                Slicer(Box<crate::slicer::Slicer>) = "slicer" on Sheet, moved by AnySheet,
                Timeline(Box<crate::slicer::Timeline>) = "timeline" on Sheet, moved by AnySheet,
                DashboardItem(Box<crate::dashboard_item::DashboardItem>) = "dashboardItem" on Sheet, moved by AnySheet,
                Relationship(crate::data_model::Relationship) = "relationship" on Workbook, moved by AnySheet,
                Measure(crate::data_model::Measure) = "measure" on Workbook, moved by AnySheet,
                CalculatedColumn(crate::data_model::CalculatedColumn) = "calculatedColumn" on Workbook, moved by AnySheet,
                DateTable(crate::data_model::DateTable) = "dateTable" on Workbook, moved by AnySheet,
                Hierarchy(crate::data_model::Hierarchy) = "hierarchy" on Workbook, moved by AnySheet,
                StoredTable(crate::data_model::StoredTable) = "storedTable" on Workbook, moved by AnySheet,
                SavedQuery(Box<crate::saved_query::SavedQuery>) = "savedQuery" on Workbook, moved by AnySheet,
                Pivot(Box<crate::pivot::Pivot>) = "pivot" on Workbook, moved by AnySheet,
            }
        }
    };
}
pub(crate) use object_kinds;

object_kinds!(object_types);

impl ObjectType {
    /// Whether a formula can give something else when such an object changes, although nobody
    /// has written to a cell: `=SUM(Sales[Units])`, `GETPIVOTDATA`, `CUBEVALUE`.
    pub(crate) const fn is_read_by_formulas(self) -> bool {
        match self {
            Self::Table
            | Self::DefinedName
            | Self::Slicer
            | Self::Timeline
            | Self::Relationship
            | Self::Measure
            | Self::CalculatedColumn
            | Self::DateTable
            | Self::Hierarchy
            | Self::StoredTable
            | Self::Pivot => true,
            Self::Note
            | Self::Link
            | Self::Merge
            | Self::ProtectedRange
            | Self::SpillHolder
            | Self::ValidationRule
            | Self::ConditionalFormat
            | Self::NamedView
            | Self::Picture
            | Self::SparklineGroup
            | Self::Chart
            | Self::DashboardItem
            | Self::SavedQuery => false,
        }
    }
}

/// A misspelled name would quietly stand for no field.
macro_rules! kinds_with_known_fields {
    (
        resident { $($variant:ident($object:ty) = $name:literal on $($scope:ident)|+, moved by $edits:ident),* $(,)? }
        on_demand { $($later:ident($later_object:ty) = $later_name:literal on $($later_scope:ident)|+, moved by $later_edits:ident),* $(,)? }
    ) => {
        $(kinds_with_known_fields!($object);)*
        $(kinds_with_known_fields!($later_object);)*
    };
    ($object:ty) => {
        const _: () = {
            let fields = <$object as ChangedByField>::FIELDS;
            assert!(are_all_fields(<$object as FollowsCells>::PLACE_FIELDS, fields));
            assert!(are_all_fields(<$object as OwnFormulas>::CHANGED_TOGETHER, fields));
        };
    };
}

object_kinds!(kinds_with_known_fields);

macro_rules! kinds_without_formulas {
    (
        resident { $($variant:ident($object:ty) = $name:literal on $($scope:ident)|+, moved by $edits:ident),* $(,)? }
        on_demand { $($later:ident($later_object:ty) = $later_name:literal on $($later_scope:ident)|+, moved by $later_edits:ident),* $(,)? }
    ) => {
        $(kinds_without_formulas!($edits $object);)*
        $(kinds_without_formulas!($later_edits $later_object);)*
    };
    (NamedSheets $object:ty) => {};
    ($edits:ident $object:ty) => {
        impl OwnFormulas for $object {
            const CHANGED_TOGETHER: &'static [&'static str] = &[];

            fn rule_areas(&self) -> Option<&Areas> {
                None
            }

            fn with_formulas(
                &self,
                _areas: Option<Areas>,
                _change: &mut FormulaChange<'_>,
            ) -> Option<Self> {
                None
            }
        }
    };
}

object_kinds!(kinds_without_formulas);
