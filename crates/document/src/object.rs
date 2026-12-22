pub(crate) mod change;
pub(crate) mod refusal;

use crate::areas::Areas;
use crate::chart::Chart;
use crate::conditional_format::ConditionalFormat;
use crate::dashboard_item::DashboardItem;
use crate::data_model::{
    CalculatedColumn, DateTable, Hierarchy, Measure, Relationship, StoredTable,
};
use crate::defined_name::DefinedName;
use crate::formula::FormulaChange;
use crate::ids::{ObjectId, ObjectScope};
use crate::images::ImageId;
use crate::link::Link;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::named_view::NamedView;
use crate::note::Note;
use crate::picture::Picture;
use crate::pivot::Pivot;
use crate::protected_range::ProtectedRange;
use crate::record::{choice, Fields, ObjectWriter};
use crate::saved_query::SavedQuery;
use crate::slicer::{Slicer, Timeline};
use crate::sparkline::SparklineGroup;
use crate::table::Table;
use crate::tabs::Tabs;
use crate::validation_rule::ValidationRule;

/// Each type is a `record!` with a field `id: ObjectId`, implements
/// `FollowsCells` and says where its objects can be: `on Sheet`, `on Workbook`
/// or `on Sheet | Workbook`. A large type of which a workbook has few is in a
/// `Box`, because every note and merge takes the space of the largest variant.
macro_rules! document_objects {
    ($($variant:ident($object:ty) = $name:literal on $($scope:ident)|+),* $(,)?) => {
        choice! {
            #[derive(PartialOrd, Ord)]
            ObjectType {
                $($variant = $name),*
            }
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($object)),*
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

        impl DocumentObject {
            #[must_use]
            pub const fn object_type(&self) -> ObjectType {
                match self {
                    $(Self::$variant(_) => ObjectType::$variant),*
                }
            }

            #[must_use]
            pub const fn id(&self) -> &ObjectId {
                match self {
                    $(Self::$variant(object) => &object.id),*
                }
            }

            pub(crate) fn set_id(&mut self, id: ObjectId) {
                match self {
                    $(Self::$variant(object) => object.id = id),*
                }
            }

            pub(crate) fn after_move(
                &self,
                scope: &ObjectScope,
                moved: &MovedCells<'_>,
            ) -> AfterMove<Self> {
                match self {
                    $(Self::$variant(object) => {
                        object.after_move(scope, moved).map(Self::$variant)
                    }),*
                }
            }

            pub(crate) fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
                match self {
                    $(Self::$variant(object) => {
                        object.without_missing_sheets(tabs).map(Self::$variant)
                    }),*
                }
            }

            pub(crate) fn rule_areas(&self) -> Option<&Areas> {
                match self {
                    $(Self::$variant(object) => object.rule_areas()),*
                }
            }

            pub(crate) fn with_formulas(
                &self,
                areas: Option<Areas>,
                change: &mut FormulaChange<'_>,
            ) -> Option<Self> {
                match self {
                    $(Self::$variant(object) => {
                        object.with_formulas(areas, change).map(Self::$variant)
                    }),*
                }
            }

            /// The object that these two were before a cut took a part of it to
            /// another sheet; `None` when they are not two parts of one.
            pub(crate) fn joined_with(&self, part: &Self) -> Option<Self> {
                match (self, part) {
                    $((Self::$variant(object), Self::$variant(other)) => {
                        object.joined_with(other).map(Self::$variant)
                    })*
                    _ => None,
                }
            }

            pub(crate) fn read_field(
                fields: &Fields<'_, '_>,
                object_type: ObjectType,
                name: &'static str,
            ) -> Self {
                match object_type {
                    $(ObjectType::$variant => Self::$variant(fields.field(name))),*
                }
            }

            pub(crate) fn write_field(&self, writer: &mut ObjectWriter<'_>, name: &str) {
                match self {
                    $(Self::$variant(object) => writer.field(name, object)),*
                }
            }
        }
    };
}

impl DocumentObject {
    /// The image that is needed to show it.
    pub(crate) const fn image_id(&self) -> Option<ImageId> {
        if let Self::Picture(picture) = self {
            Some(picture.image_id)
        } else {
            None
        }
    }
}

document_objects! {
    Note(Note) = "note" on Sheet,
    Link(Link) = "link" on Sheet,
    Merge(Merge) = "merge" on Sheet,
    ProtectedRange(ProtectedRange) = "protectedRange" on Sheet,
    ValidationRule(Box<ValidationRule>) = "validationRule" on Sheet,
    ConditionalFormat(Box<ConditionalFormat>) = "conditionalFormat" on Sheet,
    Table(Box<Table>) = "table" on Sheet,
    DefinedName(Box<DefinedName>) = "name" on Sheet | Workbook,
    NamedView(NamedView) = "namedView" on Sheet,
    Picture(Box<Picture>) = "picture" on Sheet,
    SparklineGroup(Box<SparklineGroup>) = "sparklineGroup" on Sheet,
    Chart(Box<Chart>) = "chart" on Sheet,
    Slicer(Box<Slicer>) = "slicer" on Sheet,
    Timeline(Box<Timeline>) = "timeline" on Sheet,
    DashboardItem(Box<DashboardItem>) = "dashboardItem" on Sheet,
    Relationship(Relationship) = "relationship" on Workbook,
    Measure(Measure) = "measure" on Workbook,
    CalculatedColumn(CalculatedColumn) = "calculatedColumn" on Workbook,
    DateTable(DateTable) = "dateTable" on Workbook,
    Hierarchy(Hierarchy) = "hierarchy" on Workbook,
    StoredTable(StoredTable) = "storedTable" on Workbook,
    SavedQuery(Box<SavedQuery>) = "savedQuery" on Workbook,
    Pivot(Box<Pivot>) = "pivot" on Workbook,
}

#[cfg(test)]
mod rule_json_tests;
