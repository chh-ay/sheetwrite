//! What must hold between the objects of a workbook. A rule sees the workbook
//! after all changes that are made together, so their order never matters.

mod merges;
mod notes;

use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::objects::Objects;

/// `previous` holds the changed objects as they were before.
pub(crate) fn check(objects: &Objects, previous: &ObjectChanges) -> Result<(), ObjectRefusal> {
    notes::check(objects, previous)?;
    merges::check(objects, previous)
}
