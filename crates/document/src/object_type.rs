use crate::ids::ObjectScope;
use crate::record::choice;

macro_rules! object_types {
    (
        resident { $($variant:ident($object:ty) = $name:literal on $($scope:ident)|+),* $(,)? }
        on_demand { $($later:ident($later_object:ty) = $later_name:literal on $($later_scope:ident)|+),* $(,)? }
    ) => {
        choice! {
            #[derive(PartialOrd, Ord)]
            ObjectType {
                $($variant = $name,)*
                $($later = $later_name),*
            }
        }

        impl ObjectType {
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
/// `on Sheet | Workbook`. The code of `resident` types is always there, see
/// `on_demand_object.rs` for the others. A large type is in a `Box`, because every object
/// of its group takes the space of the largest one.
macro_rules! object_kinds {
    ($then:ident) => {
        $then! {
            resident {
                Note(crate::note::Note) = "note" on Sheet,
                Link(crate::link::Link) = "link" on Sheet,
                Merge(crate::merge::Merge) = "merge" on Sheet,
                ProtectedRange(crate::protected_range::ProtectedRange) = "protectedRange" on Sheet,
                SpillHolder(crate::spill_holder::SpillHolder) = "spillHolder" on Sheet,
                Table(Box<crate::table::Table>) = "table" on Sheet,
                DefinedName(crate::defined_name::DefinedName) = "name" on Sheet | Workbook,
            }
            on_demand {
                ValidationRule(Box<crate::validation_rule::ValidationRule>) = "validationRule" on Sheet,
                ConditionalFormat(Box<crate::conditional_format::ConditionalFormat>) = "conditionalFormat" on Sheet,
                NamedView(crate::named_view::NamedView) = "namedView" on Sheet,
                Picture(Box<crate::picture::Picture>) = "picture" on Sheet,
                SparklineGroup(Box<crate::sparkline::SparklineGroup>) = "sparklineGroup" on Sheet,
                Chart(Box<crate::chart::Chart>) = "chart" on Sheet,
                Slicer(Box<crate::slicer::Slicer>) = "slicer" on Sheet,
                Timeline(Box<crate::slicer::Timeline>) = "timeline" on Sheet,
                DashboardItem(Box<crate::dashboard_item::DashboardItem>) = "dashboardItem" on Sheet,
                Relationship(crate::data_model::Relationship) = "relationship" on Workbook,
                Measure(crate::data_model::Measure) = "measure" on Workbook,
                CalculatedColumn(crate::data_model::CalculatedColumn) = "calculatedColumn" on Workbook,
                DateTable(crate::data_model::DateTable) = "dateTable" on Workbook,
                Hierarchy(crate::data_model::Hierarchy) = "hierarchy" on Workbook,
                StoredTable(crate::data_model::StoredTable) = "storedTable" on Workbook,
                SavedQuery(Box<crate::saved_query::SavedQuery>) = "savedQuery" on Workbook,
                Pivot(Box<crate::pivot::Pivot>) = "pivot" on Workbook,
            }
        }
    };
}
pub(crate) use object_kinds;

object_kinds!(object_types);
