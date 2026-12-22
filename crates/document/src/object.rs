pub(crate) mod change;
pub(crate) mod id;
pub(crate) mod refusal;

use crate::link::Link;
use crate::merge::Merge;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells};
use crate::note::Note;
use crate::object::id::{ObjectId, ObjectScope};
use crate::protected_range::ProtectedRange;
use crate::record::{write_string, Fields, Input, ObjectWriter, Record};

/// Each type is a `record!` with a field `id: ObjectId`, and implements
/// `FollowsCells`.
macro_rules! document_objects {
    ($($variant:ident = $name:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum ObjectType {
            $($variant),*
        }

        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($variant)),*
        }

        impl ObjectType {
            const ALL: &[Self] = &[$(Self::$variant),*];

            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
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
}

impl Record for ObjectType {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let name = input.string();
        let found = Self::ALL.iter().find(|known| known.name() == name);

        input.checked(found.copied(), || Self::Note)
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.name());
    }
}
