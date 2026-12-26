//! The objects that a sheet can be shown and edited without. Their code can be
//! loaded later, when one is first read.
//!
//! The other code gets there through [`OnDemand`] and through functions whose
//! name ends in `_family`. An object comes only from [`read_family`], so whoever
//! holds one has the code too.

use std::fmt;

use crate::anchor::Anchor;
use crate::areas::Areas;
use crate::contents::ContentId;
use crate::formula::FormulaChange;
use crate::ids::{ObjectId, ObjectScope};
use crate::kept_frame::{Original, SealedFrame};
use crate::kept_part::{KeptPart, SealedPiece};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, OwnFormulas, WithoutMissingSheets};
use crate::object_type::{object_kinds, ObjectType};
use crate::record::{
    read_onto, ChangedByField, FieldSet, Fields, ObjectWriter, ReadFields, Record, RecordError,
};
use crate::tabs::Tabs;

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
    fn read_onto(&self, text: &str) -> Result<ReadFields<BoxedOnDemandObject>, RecordError>;
    fn with_fields_of(
        &self,
        other: &OnDemandObject,
        fields: FieldSet,
    ) -> Option<BoxedOnDemandObject>;
    fn fields_unlike(&self, other: &OnDemandObject) -> Option<FieldSet>;
    fn with_dependent_fields(&self, fields: FieldSet) -> FieldSet;
    fn have_its_place(&self, fields: FieldSet) -> bool;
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

macro_rules! on_demand_objects {
    (
        resident { $($resident:ident($resident_object:ty) = $resident_name:literal on $($resident_scope:ident)|+, moved by $resident_edits:ident),* $(,)? }
        on_demand { $($variant:ident($object:ty) = $later_name:literal on $($later_scope:ident)|+, moved by $later_edits:ident),* $(,)? }
    ) => {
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

            fn read_onto(
                &self,
                text: &str,
            ) -> Result<ReadFields<BoxedOnDemandObject>, RecordError> {
                let read = match self {
                    $(Self::$variant(object) => read_onto(object, text)
                        .map(|read| read.map(Self::$variant))?),*
                };

                Ok(read.map(BoxedOnDemandObject::new))
            }

            fn with_fields_of(
                &self,
                other: &OnDemandObject,
                fields: FieldSet,
            ) -> Option<BoxedOnDemandObject> {
                let after = match (self, other) {
                    $((Self::$variant(object), Self::$variant(source)) => {
                        Self::$variant(object.with_fields_of(source, fields))
                    })*
                    _ => return None,
                };

                Some(BoxedOnDemandObject::new(after))
            }

            fn fields_unlike(&self, other: &OnDemandObject) -> Option<FieldSet> {
                match (self, other) {
                    $((Self::$variant(object), Self::$variant(source)) => {
                        Some(object.fields_unlike(source))
                    })*
                    _ => None,
                }
            }

            fn with_dependent_fields(&self, fields: FieldSet) -> FieldSet {
                match self {
                    $(Self::$variant(object) => object.with_dependent_fields(fields)),*
                }
            }

            fn have_its_place(&self, fields: FieldSet) -> bool {
                match self {
                    $(Self::$variant(object) => object.have_its_place(fields)),*
                }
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
                    $(Self::$variant(object) => {
                        object.rule_areas()
                    }),*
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
                    $(Self::$variant(object) => object.with_formulas(areas, change).map(Self::$variant)),*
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
                $(ObjectType::$resident)|* => return None,
            };

            Some(BoxedOnDemandObject::new(object))
        }
    };
}

object_kinds!(on_demand_objects);

/// What an object has from a file and nobody here reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FromFile<'o> {
    Frame(&'o SealedFrame),
    Original(&'o Original),
    Part(&'o KeptPart),
}

impl<'o> FromFile<'o> {
    pub(crate) const fn piece(self) -> &'o SealedPiece {
        match self {
            Self::Frame(frame) => &frame.piece,
            Self::Original(original) => &original.frame.piece,
            Self::Part(part) => &part.piece,
        }
    }
}

/// The bytes that a saved file needs.
fn content_ids(object: &OnDemandObject) -> Vec<ContentId> {
    let kept = object.from_file().map(FromFile::piece);
    let of_piece = kept.into_iter().flat_map(SealedPiece::content_ids);
    of_piece.chain(object.image_id()).collect()
}

impl OnDemandObject {
    /// A type that keeps something says so here, or its bytes are lost and any edit could bring
    /// them.
    pub(crate) fn from_file(&self) -> Option<FromFile<'_>> {
        match self {
            Self::Picture(picture) => picture.original.as_deref().map(FromFile::Original),
            Self::KeptFrame(kept) => Some(FromFile::Frame(&kept.frame)),
            Self::KeptPart(part) => Some(FromFile::Part(part)),
            Self::ValidationRule(_)
            | Self::ConditionalFormat(_)
            | Self::NamedView(_)
            | Self::SparklineGroup(_)
            | Self::Chart(_)
            | Self::Slicer(_)
            | Self::Timeline(_)
            | Self::DashboardItem(_)
            | Self::Relationship(_)
            | Self::Measure(_)
            | Self::CalculatedColumn(_)
            | Self::DateTable(_)
            | Self::Hierarchy(_)
            | Self::StoredTable(_)
            | Self::SavedQuery(_)
            | Self::Pivot(_) => None,
        }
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

    pub(crate) fn read_onto(&self, text: &str) -> Result<ReadFields<Self>, RecordError> {
        self.0.read_onto(text)
    }

    pub(crate) fn with_fields_of(&self, other: &Self, fields: FieldSet) -> Option<Self> {
        self.0.with_fields_of(other.object(), fields)
    }

    pub(crate) fn fields_unlike(&self, other: &Self) -> Option<FieldSet> {
        self.0.fields_unlike(other.object())
    }

    pub(crate) fn with_dependent_fields(&self, fields: FieldSet) -> FieldSet {
        self.0.with_dependent_fields(fields)
    }

    pub(crate) fn have_its_place(&self, fields: FieldSet) -> bool {
        self.0.have_its_place(fields)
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
