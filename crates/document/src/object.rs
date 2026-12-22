pub(crate) mod change;
pub(crate) mod id;
pub(crate) mod refusal;

use crate::data_model::{
    CalculatedColumn, DateTable, Hierarchy, Measure, Relationship, StoredTable,
};
use crate::link::Link;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::note::Note;
use crate::object::id::{ObjectId, ObjectScope};
use crate::protected_range::ProtectedRange;
use crate::record::{choice, Fields, ObjectWriter};
use crate::saved_query::SavedQuery;

/// Each type is a `record!` with a field `id: ObjectId`, and implements
/// `FollowsCells`.
macro_rules! document_objects {
    ($($variant:ident = $name:literal),* $(,)?) => {
        choice! {
            #[derive(PartialOrd, Ord)]
            ObjectType {
                $($variant = $name),*
            }
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($variant)),*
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

document_objects! {
    Note = "note",
    Link = "link",
    Merge = "merge",
    ProtectedRange = "protectedRange",
    Relationship = "relationship",
    Measure = "measure",
    CalculatedColumn = "calculatedColumn",
    DateTable = "dateTable",
    Hierarchy = "hierarchy",
    StoredTable = "storedTable",
    SavedQuery = "savedQuery",
}
