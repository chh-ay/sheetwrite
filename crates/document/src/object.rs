pub(crate) mod change;
pub(crate) mod patch;
pub(crate) mod refusal;
pub(crate) mod shared;
pub(crate) mod shifted;

use crate::anchor::Anchor;
use crate::areas::Areas;
use crate::formula::FormulaChange;
use crate::ids::{ObjectId, ObjectScope};
use crate::images::ImageId;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, OwnFormulas, WithoutMissingSheets};
use crate::object_type::{object_kinds, ObjectType};
use crate::on_demand_object::{read_family, BoxedOnDemandObject, OnDemandObject};
use crate::record::{
    read_onto, read_with, to_json, ChangedByField, ChangedFields, Fields, ObjectWriter,
    OnDemandCode, ReadFields, Record, RecordError,
};
use crate::saved_query::SavedQuery;
use crate::tabs::Tabs;

macro_rules! resident_objects {
    (
        resident { $($variant:ident($object:ty) = $name:literal on $($scope:ident)|+, moved by $edits:ident),* $(,)? }
        on_demand { $($later:ident($later_object:ty) = $later_name:literal on $($later_scope:ident)|+, moved by $later_edits:ident),* $(,)? }
    ) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum DocumentObject {
            $($variant($object),)*
            OnDemand(BoxedOnDemandObject),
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

            /// Reads the fields that a text names, and says which they are.
            pub(crate) fn read_onto(&self, text: &str) -> Result<ReadFields<Self>, RecordError> {
                match self {
                    $(Self::$variant(object) => read_onto(object, text)
                        .map(|read| read.map(Self::$variant)),)*
                    Self::OnDemand(object) => object
                        .read_onto(text)
                        .map(|read| read.map(Self::OnDemand)),
                }
            }

            /// `None` when a list would have too many entries, and for objects of two types.
            pub(crate) fn with_fields_of(
                &self,
                other: &Self,
                fields: &ChangedFields,
            ) -> Option<Self> {
                match (self, other) {
                    $((Self::$variant(object), Self::$variant(source)) => {
                        object.with_fields_of(source, fields).map(Self::$variant)
                    })*
                    (Self::OnDemand(object), Self::OnDemand(source)) => {
                        object.with_fields_of(source, fields).map(Self::OnDemand)
                    }
                    _ => None,
                }
            }

            /// `None` for objects of two types.
            pub(crate) fn fields_unlike(&self, other: &Self) -> Option<ChangedFields> {
                match (self, other) {
                    $((Self::$variant(object), Self::$variant(source)) => {
                        Some(object.fields_unlike(source))
                    })*
                    (Self::OnDemand(object), Self::OnDemand(source)) => {
                        object.fields_unlike(source)
                    }
                    _ => None,
                }
            }

            /// With the fields that only change together with one of these.
            pub(crate) fn with_dependent_fields(&self, fields: ChangedFields) -> ChangedFields {
                match self {
                    $(Self::$variant(object) => object.with_dependent_fields(fields),)*
                    Self::OnDemand(object) => object.with_dependent_fields(fields),
                }
            }

            /// Whether one of these fields says on which cells the object is.
            pub(crate) fn have_its_place(&self, fields: &ChangedFields) -> bool {
                match self {
                    $(Self::$variant(object) => object.have_its_place(fields),)*
                    Self::OnDemand(object) => object.have_its_place(fields),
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
                    $(Self::$variant(object) => {
                        object.rule_areas()
                    })*
                    Self::OnDemand(object) => object.rule_areas(),
                }
            }

            pub(crate) fn with_formulas(
                &self,
                areas: Option<Areas>,
                change: &mut FormulaChange<'_>,
            ) -> Option<Self> {
                match self {
                    $(Self::$variant(object) => object.with_formulas(areas, change).map(Self::$variant),)*
                    Self::OnDemand(object) => {
                        object.with_formulas(areas, change).map(Self::OnDemand)
                    }
                }
            }

            /// As [`Self::with_formulas`], also for the names that a chart or a sparkline reads
            /// cells by. For new spellings only: where such an object goes, its names don't say.
            pub(crate) fn with_spellings(&self, change: &mut FormulaChange<'_>) -> Option<Self> {
                let with_formulas = self.with_formulas(None, change);
                let with_names = match with_formulas.as_ref().unwrap_or(self) {
                    $(Self::$variant(object) => object.with_names(change).map(Self::$variant),)*
                    Self::OnDemand(object) => object.with_names(change).map(Self::OnDemand),
                };
                with_names.or(with_formulas)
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

object_kinds!(resident_objects);

impl From<OnDemandObject> for DocumentObject {
    fn from(object: OnDemandObject) -> Self {
        Self::OnDemand(BoxedOnDemandObject::new(object))
    }
}

impl DocumentObject {
    /// Reads an object whose text doesn't have an id yet. `members` is a JSON object.
    pub(crate) fn read_new(
        object_type: ObjectType,
        id: &ObjectId,
        members: &str,
    ) -> Result<Self, RecordError> {
        let whole = members.trim_start();
        let own = whole.strip_prefix('{').unwrap_or(whole).trim_start();
        let separator = if own.starts_with('}') { "" } else { "," };
        let text = format!("{{\"object\":{{\"id\":{}{separator}{own}}}", to_json(id));

        read_with(&text, OnDemandCode::Loaded, |input| {
            let fields = Fields::open(input, &["object"]);
            Self::read_field(&fields, object_type, "object")
        })
    }

    #[must_use]
    pub fn on_demand(&self) -> Option<&OnDemandObject> {
        if let Self::OnDemand(object) = self {
            Some(object.object())
        } else {
            None
        }
    }

    pub(crate) fn saved_query(&self) -> Option<&SavedQuery> {
        if let Some(OnDemandObject::SavedQuery(query)) = self.on_demand() {
            Some(query)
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
    pub(crate) fn follows_on_demand(&self) -> bool {
        match self {
            Self::OnDemand(_) => true,
            Self::ProtectedRange(range) => range.locked_when.is_some(),
            Self::DefinedName(name) => name.target.formula_that_moves().is_some(),
            Self::Table(table) => table.has_formulas(),
            Self::Note(_) | Self::Link(_) | Self::Merge(_) | Self::SpillHolder(_) => false,
        }
    }
}

#[cfg(test)]
mod rule_json_tests;
