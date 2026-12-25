use crate::ids::ObjectScope;
use crate::record::choice;

/// Each type says where its objects can be: `on Sheet`, `on Workbook` or
/// `on Sheet | Workbook`.
macro_rules! object_types {
    ($($variant:ident = $name:literal on $($scope:ident)|+),* $(,)?) => {
        choice! {
            #[derive(PartialOrd, Ord)]
            ObjectType {
                $($variant = $name),*
            }
        }

        impl ObjectType {
            pub(crate) const fn can_be_on(self, scope: &ObjectScope) -> bool {
                match self {
                    $(Self::$variant => {
                        matches!(scope, $(ObjectScope::$scope { .. })|+)
                    }),*
                }
            }
        }
    };
}

object_types! {
    Note = "note" on Sheet,
    Link = "link" on Sheet,
    Merge = "merge" on Sheet,
    ProtectedRange = "protectedRange" on Sheet,
    SpillHolder = "spillHolder" on Sheet,
    ValidationRule = "validationRule" on Sheet,
    ConditionalFormat = "conditionalFormat" on Sheet,
    Table = "table" on Sheet,
    DefinedName = "name" on Sheet | Workbook,
    NamedView = "namedView" on Sheet,
    Picture = "picture" on Sheet,
    SparklineGroup = "sparklineGroup" on Sheet,
    Chart = "chart" on Sheet,
    Slicer = "slicer" on Sheet,
    Timeline = "timeline" on Sheet,
    DashboardItem = "dashboardItem" on Sheet,
    Relationship = "relationship" on Workbook,
    Measure = "measure" on Workbook,
    CalculatedColumn = "calculatedColumn" on Workbook,
    DateTable = "dateTable" on Workbook,
    Hierarchy = "hierarchy" on Workbook,
    StoredTable = "storedTable" on Workbook,
    SavedQuery = "savedQuery" on Workbook,
    Pivot = "pivot" on Workbook,
    KeptPart = "keptPart" on Sheet | Workbook,
}
