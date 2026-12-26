//! The objects that a sheet can be shown and edited without. A browser loads
//! their code only when it first reads one.
//!
//! The other code gets there through [`OnDemand`] and through functions whose
//! name ends in `_family`. An object comes only from [`read_family`], so whoever
//! holds one has the code too.

use std::fmt;

use crate::anchor::Anchor;
use crate::areas::Areas;
use crate::chart::Chart;
use crate::conditional_format::ConditionalFormat;
use crate::contents::ContentId;
use crate::dashboard_item::DashboardItem;
use crate::data_model::{
    CalculatedColumn, DateTable, Hierarchy, Measure, Relationship, StoredTable,
};
use crate::formula::FormulaChange;
use crate::ids::{ObjectId, ObjectScope};
use crate::kept_part::KeptPart;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::named_view::NamedView;
use crate::object_type::ObjectType;
use crate::picture::Picture;
use crate::pivot::Pivot;
use crate::record::{Fields, ObjectWriter, Record};
use crate::saved_query::SavedQuery;
use crate::slicer::{Slicer, Timeline};
use crate::sparkline::SparklineGroup;
use crate::tabs::Tabs;
use crate::validation_rule::ValidationRule;

/// Not `Debug`: a trait object keeps all its functions, used or not.
trait OnDemand {
    fn object(&self) -> &OnDemandObject;
    fn object_type(&self) -> ObjectType;
    fn id(&self) -> &ObjectId;
    fn set_id(&mut self, id: ObjectId);
    fn image_id(&self) -> Option<ContentId>;
    fn content_ids(&self) -> Vec<ContentId>;
    fn boxed_clone(&self) -> BoxedOnDemandObject;
    fn equals(&self, other: &OnDemandObject) -> bool;
    fn after_move(
        &self,
        scope: &ObjectScope,
        moved: &MovedCells<'_>,
    ) -> AfterMove<BoxedOnDemandObject>;
    fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<BoxedOnDemandObject>;
    fn rule_areas(&self) -> Option<&Areas>;
    fn anchor(&self) -> Option<&Anchor>;
    fn with_formulas(
        &self,
        areas: Option<Areas>,
        change: &mut FormulaChange<'_>,
    ) -> Option<BoxedOnDemandObject>;
    fn joined_with(&self, part: &OnDemandObject) -> Option<BoxedOnDemandObject>;
    fn write(&self, out: &mut String);
    fn write_field(&self, writer: &mut ObjectWriter<'_>, name: &str);
}

/// Each type is a `record!` with a field `id: ObjectId` and implements
/// `FollowsCells`. A large type is in a `Box` of its own, because every object
/// here takes the space of the largest variant.
macro_rules! on_demand_objects {
    ($($variant:ident($object:ty)),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum OnDemandObject {
            $($variant($object)),*
        }

        impl OnDemand for OnDemandObject {
            fn object(&self) -> &OnDemandObject {
                self
            }

            fn object_type(&self) -> ObjectType {
                match self {
                    $(Self::$variant(_) => ObjectType::$variant),*
                }
            }

            fn id(&self) -> &ObjectId {
                match self {
                    $(Self::$variant(object) => &object.id),*
                }
            }

            fn set_id(&mut self, id: ObjectId) {
                match self {
                    $(Self::$variant(object) => object.id = id),*
                }
            }

            fn image_id(&self) -> Option<ContentId> {
                if let Self::Picture(picture) = self {
                    Some(picture.image_id)
                } else {
                    None
                }
            }

            fn content_ids(&self) -> Vec<ContentId> {
                content_ids(self)
            }

            fn boxed_clone(&self) -> BoxedOnDemandObject {
                BoxedOnDemandObject::new(self.clone())
            }

            fn equals(&self, other: &OnDemandObject) -> bool {
                self == other
            }

            fn after_move(
                &self,
                scope: &ObjectScope,
                moved: &MovedCells<'_>,
            ) -> AfterMove<BoxedOnDemandObject> {
                let after = match self {
                    $(Self::$variant(object) => {
                        object.after_move(scope, moved).map(Self::$variant)
                    }),*
                };

                after.map(BoxedOnDemandObject::new)
            }

            fn without_missing_sheets(
                &self,
                tabs: &Tabs,
            ) -> WithoutMissingSheets<BoxedOnDemandObject> {
                let without = match self {
                    $(Self::$variant(object) => {
                        object.without_missing_sheets(tabs).map(Self::$variant)
                    }),*
                };

                without.map(BoxedOnDemandObject::new)
            }

            fn rule_areas(&self) -> Option<&Areas> {
                match self {
                    $(Self::$variant(object) => object.rule_areas()),*
                }
            }

            fn anchor(&self) -> Option<&Anchor> {
                match self {
                    $(Self::$variant(object) => object.anchor()),*
                }
            }

            fn with_formulas(
                &self,
                areas: Option<Areas>,
                change: &mut FormulaChange<'_>,
            ) -> Option<BoxedOnDemandObject> {
                let changed = match self {
                    $(Self::$variant(object) => {
                        object.with_formulas(areas, change).map(Self::$variant)
                    }),*
                };

                changed.map(BoxedOnDemandObject::new)
            }

            fn joined_with(&self, part: &OnDemandObject) -> Option<BoxedOnDemandObject> {
                let joined = match (self, part) {
                    $((Self::$variant(object), Self::$variant(other)) => {
                        object.joined_with(other).map(Self::$variant)
                    })*
                    _ => None,
                };

                joined.map(BoxedOnDemandObject::new)
            }

            fn write(&self, out: &mut String) {
                match self {
                    $(Self::$variant(object) => object.write(out)),*
                }
            }

            fn write_field(&self, writer: &mut ObjectWriter<'_>, name: &str) {
                match self {
                    $(Self::$variant(object) => writer.field(name, object)),*
                }
            }
        }

        /// `None` for a type that isn't one of these.
        #[inline(never)]
        pub(crate) fn read_family(
            fields: &Fields<'_, '_>,
            object_type: ObjectType,
            name: &'static str,
        ) -> Option<BoxedOnDemandObject> {
            let object = match object_type {
                $(ObjectType::$variant => OnDemandObject::$variant(fields.field(name)),)*
                ObjectType::Note
                | ObjectType::Link
                | ObjectType::Merge
                | ObjectType::ProtectedRange
                | ObjectType::SpillHolder
                | ObjectType::DefinedName
                | ObjectType::Table => return None,
            };

            Some(BoxedOnDemandObject::new(object))
        }
    };
}

on_demand_objects! {
    ValidationRule(Box<ValidationRule>),
    ConditionalFormat(Box<ConditionalFormat>),
    NamedView(NamedView),
    Picture(Box<Picture>),
    SparklineGroup(Box<SparklineGroup>),
    Chart(Box<Chart>),
    Slicer(Box<Slicer>),
    Timeline(Box<Timeline>),
    DashboardItem(Box<DashboardItem>),
    Relationship(Relationship),
    Measure(Measure),
    CalculatedColumn(CalculatedColumn),
    DateTable(DateTable),
    Hierarchy(Hierarchy),
    StoredTable(StoredTable),
    SavedQuery(Box<SavedQuery>),
    Pivot(Box<Pivot>),
    KeptPart(Box<KeptPart>),
}

/// The bytes that a saved file needs. A type that names some says so here, or they are lost.
fn content_ids(object: &OnDemandObject) -> Vec<ContentId> {
    match object {
        OnDemandObject::Picture(picture) => vec![picture.image_id],
        OnDemandObject::KeptPart(part) => part.piece.content_ids().collect(),
        OnDemandObject::ValidationRule(_)
        | OnDemandObject::ConditionalFormat(_)
        | OnDemandObject::NamedView(_)
        | OnDemandObject::SparklineGroup(_)
        | OnDemandObject::Chart(_)
        | OnDemandObject::Slicer(_)
        | OnDemandObject::Timeline(_)
        | OnDemandObject::DashboardItem(_)
        | OnDemandObject::Relationship(_)
        | OnDemandObject::Measure(_)
        | OnDemandObject::CalculatedColumn(_)
        | OnDemandObject::DateTable(_)
        | OnDemandObject::Hierarchy(_)
        | OnDemandObject::StoredTable(_)
        | OnDemandObject::SavedQuery(_)
        | OnDemandObject::Pivot(_) => Vec::new(),
    }
}

pub struct BoxedOnDemandObject(Box<dyn OnDemand>);

impl fmt::Debug for BoxedOnDemandObject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.object().fmt(formatter)
    }
}

impl BoxedOnDemandObject {
    pub(crate) fn new(object: OnDemandObject) -> Self {
        Self(Box::new(object))
    }

    #[must_use]
    pub fn object(&self) -> &OnDemandObject {
        self.0.object()
    }

    pub(crate) fn object_type(&self) -> ObjectType {
        self.0.object_type()
    }

    pub(crate) fn id(&self) -> &ObjectId {
        self.0.id()
    }

    pub(crate) fn set_id(&mut self, id: ObjectId) {
        self.0.set_id(id);
    }

    pub(crate) fn image_id(&self) -> Option<ContentId> {
        self.0.image_id()
    }

    pub(crate) fn content_ids(&self) -> Vec<ContentId> {
        self.0.content_ids()
    }

    pub(crate) fn after_move(
        &self,
        scope: &ObjectScope,
        moved: &MovedCells<'_>,
    ) -> AfterMove<Self> {
        self.0.after_move(scope, moved)
    }

    pub(crate) fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
        self.0.without_missing_sheets(tabs)
    }

    pub(crate) fn rule_areas(&self) -> Option<&Areas> {
        self.0.rule_areas()
    }

    pub(crate) fn anchor(&self) -> Option<&Anchor> {
        self.0.anchor()
    }

    pub(crate) fn with_formulas(
        &self,
        areas: Option<Areas>,
        change: &mut FormulaChange<'_>,
    ) -> Option<Self> {
        self.0.with_formulas(areas, change)
    }

    pub(crate) fn joined_with(&self, part: &Self) -> Option<Self> {
        self.0.joined_with(part.object())
    }

    pub(crate) fn write(&self, out: &mut String) {
        self.0.write(out);
    }

    pub(crate) fn write_field(&self, writer: &mut ObjectWriter<'_>, name: &str) {
        self.0.write_field(writer, name);
    }
}

impl Clone for BoxedOnDemandObject {
    fn clone(&self) -> Self {
        self.0.boxed_clone()
    }
}

impl PartialEq for BoxedOnDemandObject {
    fn eq(&self, other: &Self) -> bool {
        self.0.equals(other.object())
    }
}

impl Eq for BoxedOnDemandObject {}

#[cfg(test)]
mod tests;
