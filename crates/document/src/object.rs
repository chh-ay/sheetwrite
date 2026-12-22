pub(crate) mod change;
pub(crate) mod refusal;
pub(crate) mod shared;

use crate::ids::{ObjectId, ObjectScope};
use crate::ignored_warnings::IgnoredWarnings;
use crate::images::ImageId;
use crate::link::Link;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::note::Note;
use crate::object_type::ObjectType;
use crate::on_demand_object::{read_family, BoxedOnDemandObject, OnDemandObject};
use crate::protected_range::ProtectedRange;
use crate::record::{Fields, ObjectWriter, Record};
use crate::tabs::Tabs;

/// The types whose code is always there. Each is a `record!` with a field
/// `id: ObjectId` and implements `FollowsCells`. The others are in
/// `on_demand_object.rs`.
macro_rules! resident_objects {
    ($($variant:ident),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($variant),)*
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
                    $(ObjectType::$variant => return Self::$variant(fields.field(name)),)*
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
    Note,
    Link,
    Merge,
    ProtectedRange,
    IgnoredWarnings,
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
}
