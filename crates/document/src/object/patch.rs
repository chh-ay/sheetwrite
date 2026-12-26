use crate::ids::ObjectScope;
use crate::object::change::ObjectKey;
use crate::object::shared::SharedObject;
use crate::object::DocumentObject;
use crate::record::{ChangedFields, RecordError};

/// New values for some fields of an object. It never brings back an object that is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectPatch {
    scope: ObjectScope,
    /// The object that the patch was made for, with the new values. While the patch waits,
    /// in an undo for example, it follows moved cells, and the new values with it.
    whole: SharedObject,
    fields: ChangedFields,
}

impl ObjectPatch {
    /// Reads the new values, each under the name of its field.
    ///
    /// # Errors
    ///
    /// What is wrong with a field.
    pub(crate) fn read(
        scope: ObjectScope,
        object: &DocumentObject,
        new_values: &str,
    ) -> Result<Self, RecordError> {
        let read = object.read_onto(new_values)?;
        if read.record.id() != object.id() {
            return Err(RecordError::InvalidField("id".to_owned()));
        }

        Ok(Self::new(scope, read.record.into(), read.fields))
    }

    fn new(scope: ObjectScope, whole: SharedObject, changed: ChangedFields) -> Self {
        let fields = whole.with_dependent_fields(changed);

        Self {
            scope,
            whole,
            fields,
        }
    }

    /// What makes `from` into `to`, which can be nothing. `None` for objects of two types.
    pub(crate) fn between(
        scope: ObjectScope,
        from: &DocumentObject,
        to: SharedObject,
    ) -> Option<Self> {
        let changed = to.fields_unlike(from)?;
        Some(Self::new(scope, to, changed))
    }

    #[must_use]
    pub const fn scope(&self) -> &ObjectScope {
        &self.scope
    }

    #[must_use]
    pub fn key(&self) -> ObjectKey {
        ObjectKey::of(&self.whole, &self.scope)
    }

    pub(crate) const fn shared(&self) -> &SharedObject {
        &self.whole
    }

    #[must_use]
    pub fn whole(&self) -> &DocumentObject {
        &self.whole
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub(crate) const fn fields(&self) -> &ChangedFields {
        &self.fields
    }

    /// `None` if these are all.
    pub(crate) fn without_fields(self, fields: &ChangedFields) -> Option<Self> {
        let left = Self {
            fields: self.fields.without(fields),
            ..self
        };
        (!left.is_empty()).then_some(left)
    }

    pub(crate) fn changes_nothing_in(&self, object: &DocumentObject) -> bool {
        *self.whole == *object
    }

    /// `None` when a list would have too many entries, and for an object of another type.
    pub(crate) fn applied_to(&self, object: &DocumentObject) -> Option<DocumentObject> {
        object.with_fields_of(&self.whole, &self.fields)
    }

    /// Whether it says on which cells the object is.
    pub(crate) fn has_its_place(&self) -> bool {
        self.whole.have_its_place(&self.fields)
    }

    /// The same patch, for an object that has moved.
    pub(crate) fn moved_to(&self, whole: DocumentObject) -> Self {
        Self {
            whole: whole.into(),
            ..self.clone()
        }
    }
}
