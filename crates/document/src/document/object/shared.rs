use std::ops::Deref;
use std::rc::Rc;

use crate::document::object::DocumentObject;

/// An object that the document, its undo and lists of changes hold together.
/// Nothing can change it: a change puts another object in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SharedObject(Rc<DocumentObject>);

impl From<DocumentObject> for SharedObject {
    fn from(object: DocumentObject) -> Self {
        Self(Rc::new(object))
    }
}

impl Deref for SharedObject {
    type Target = DocumentObject;

    fn deref(&self) -> &DocumentObject {
        &self.0
    }
}

impl SharedObject {
    /// Copies the object first if anyone else holds it.
    pub(crate) fn to_mut(&mut self) -> &mut DocumentObject {
        Rc::make_mut(&mut self.0)
    }
}
