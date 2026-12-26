pub(crate) mod change;
pub(crate) mod refusal;
pub(crate) mod shared;
pub(crate) mod shifted;

use crate::address::areas::Areas;
use crate::cells::formula::FormulaChange;
use crate::cells::link::Link;
use crate::cells::merge::Merge;
use crate::cells::note::Note;
use crate::cells::spill_holder::SpillHolder;
use crate::document::defined_name::DefinedName;
use crate::document::defined_name::NameTarget;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::object_type::ObjectType;
use crate::document::on_demand_object::read_family;
use crate::document::on_demand_object::BoxedOnDemandObject;
use crate::document::on_demand_object::OnDemandObject;
use crate::drawing::anchor::Anchor;
use crate::drawing::images::ImageId;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::{Fields, ObjectWriter, Record};
use crate::sheet::protected_range::ProtectedRange;
use crate::sheet::tabs::Tabs;
use crate::table::Table;

/// The types whose code is always there. Each is a `record!` with a field
/// `id: ObjectId` and implements `FollowsCells`. The others are in
/// `on_demand_object.rs`. A large type is in a `Box`, because a note takes the
/// space of the largest variant.
macro_rules! resident_objects {
    ($($variant:ident($object:ty)),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($object),)*
            OnDemand(BoxedOnDemandObject),
        }

        impl ObjectType {
            pub(crate) const fn is_on_demand(self) -> bool {
                !matches!(self, $(Self::$variant)|*)
            }
        }

        impl DocumentObject {
            #[must_use]
            pub fn object_type(&self) -> ObjectType {
                match self {
                    $(Self::$variant(_) => ObjectType::$variant,)*
                    Self::OnDemand(object) => object.object_type(),
                }
            }

            #[must_use]
            pub fn id(&self) -> &ObjectId {
                match self {
                    $(Self::$variant(object) => &object.id,)*
                    Self::OnDemand(object) => object.id(),
                }
            }

            pub(crate) fn set_id(&mut self, id: ObjectId) {
                match self {
                    $(Self::$variant(object) => object.id = id,)*
                    Self::OnDemand(object) => object.set_id(id),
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
                    })*
                    Self::OnDemand(object) => object.after_move(scope, moved).map(Self::OnDemand),
                }
            }

            pub(crate) fn without_missing_sheets(&self, tabs: &Tabs) -> WithoutMissingSheets<Self> {
                match self {
                    $(Self::$variant(object) => {
                        object.without_missing_sheets(tabs).map(Self::$variant)
                    })*
                    Self::OnDemand(object) => {
                        object.without_missing_sheets(tabs).map(Self::OnDemand)
                    }
                }
            }

            pub(crate) fn rule_areas(&self) -> Option<&Areas> {
                match self {
                    $(Self::$variant(object) => object.rule_areas(),)*
                    Self::OnDemand(object) => object.rule_areas(),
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
                    })*
                    Self::OnDemand(object) => {
                        object.with_formulas(areas, change).map(Self::OnDemand)
                    }
                }
            }

            /// The object that these two were before a cut took a part of it to
            /// another sheet; `None` when they are not two parts of one.
            pub(crate) fn joined_with(&self, part: &Self) -> Option<Self> {
                match (self, part) {
                    $((Self::$variant(object), Self::$variant(other)) => {
                        object.joined_with(other).map(Self::$variant)
                    })*
                    (Self::OnDemand(object), Self::OnDemand(other)) => {
                        object.joined_with(other).map(Self::OnDemand)
                    }
                    _ => None,
                }
            }

            pub(crate) fn read_field(
                fields: &Fields<'_, '_>,
                object_type: ObjectType,
                name: &'static str,
            ) -> Self {
                let on_demand = match object_type {
                    $(ObjectType::$variant => {
                        let object = Self::$variant(fields.field(name));
                        if object.follows_on_demand() {
                            // Without the code, this refuses the text.
                            fields.has_on_demand_code();
                        }

                        return object;
                    })*
                    _ if fields.has_on_demand_code() => read_family(fields, object_type, name),
                    _ => None,
                };

                // Without the code the read has failed, and any object will do.
                on_demand.map_or_else(|| Self::Note(fields.field(name)), Self::OnDemand)
            }

            pub(crate) fn write(&self, out: &mut String) {
                match self {
                    $(Self::$variant(object) => object.write(out),)*
                    Self::OnDemand(object) => object.write(out),
                }
            }

            pub(crate) fn write_field(&self, writer: &mut ObjectWriter<'_>, name: &str) {
                match self {
                    $(Self::$variant(object) => writer.field(name, object),)*
                    Self::OnDemand(object) => object.write_field(writer, name),
                }
            }
        }
    };
}

resident_objects! {
    Note(Note),
    Link(Link),
    Merge(Merge),
    ProtectedRange(ProtectedRange),
    SpillHolder(SpillHolder),
    DefinedName(DefinedName),
    Table(Box<Table>),
}

impl From<OnDemandObject> for DocumentObject {
    fn from(object: OnDemandObject) -> Self {
        Self::OnDemand(BoxedOnDemandObject::new(object))
    }
}

impl DocumentObject {
    #[must_use]
    pub fn on_demand(&self) -> Option<&OnDemandObject> {
        if let Self::OnDemand(object) = self {
            Some(object.object())
        } else {
            None
        }
    }

    /// The image that is needed to show it.
    pub(crate) fn image_id(&self) -> Option<ImageId> {
        if let Self::OnDemand(object) = self {
            object.image_id()
        } else {
            None
        }
    }

    /// Where a drawing is; `None` for every other type.
    pub(crate) fn anchor(&self) -> Option<&Anchor> {
        if let Self::OnDemand(object) = self {
            object.anchor()
        } else {
            None
        }
    }

    /// Whether only code that is loaded on demand can say where it goes when cells
    /// move: it may have formulas, and one object can become several.
    pub(crate) const fn follows_on_demand(&self) -> bool {
        match self {
            Self::OnDemand(_) => true,
            Self::ProtectedRange(range) => range.locked_when.is_some(),
            Self::DefinedName(name) => matches!(name.target, NameTarget::Formula(_)),
            Self::Note(_)
            | Self::Link(_)
            | Self::Merge(_)
            | Self::SpillHolder(_)
            | Self::Table(_) => false,
        }
    }
}

#[cfg(test)]
mod rule_json_tests;
