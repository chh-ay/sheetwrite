//! What turns the objects of one version of a workbook into those of another.

use std::cmp::Ordering;

use super::Objects;
use crate::ids::ObjectScope;
use crate::object::change::{ObjectChanges, ObjectKey};
use crate::object::shared::SharedObject;

impl Objects {
    /// The changes after which these objects are those of `version`. An object that is the
    /// same in both isn't among them.
    #[must_use]
    pub fn changes_to(&self, version: &Self) -> ObjectChanges {
        let with_key = |(scope, object): (&ObjectScope, _)| {
            let object: &SharedObject = object;
            (ObjectKey::of(object, scope), object.clone())
        };
        let mut now = self.all().map(with_key).peekable();
        let mut then = version.all().map(with_key).peekable();
        let mut changes = ObjectChanges::default();

        loop {
            let order = match (now.peek(), then.peek()) {
                (Some((one, _)), Some((other, _))) => one.cmp(other),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => return changes,
            };
            let held = now.next_if(|_| order.is_le());
            let wanted = then.next_if(|_| order.is_ge());

            match (held, wanted) {
                (Some((_, held)), Some((_, wanted))) if held == wanted => {}
                (_, Some((key, wanted))) => changes.push(key, Some(wanted)),
                (Some((key, _)), None) => changes.push(key, None),
                (None, None) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::document::Document;
    use crate::object::change::ObjectChanges;
    use crate::record::from_json;

    fn with(changes: &str) -> Document {
        let mut document = Document::with_sheets(&["s1", "s2"]);
        change(&mut document, from_json(changes).unwrap());
        document
    }

    fn change(document: &mut Document, changes: ObjectChanges) {
        document.change_as_this_person(changes.into()).unwrap();
    }

    #[test]
    fn the_changes_lead_to_the_version_and_name_only_what_differs() {
        let version = with(
            r#"[{"type":"note","sheetId":"s1","put":{"id":"kept","cell":"A1","text":"same"}},
                {"type":"note","sheetId":"s1","put":{"id":"other","cell":"A2","text":"then"}},
                {"type":"merge","sheetId":"s2","put":{"id":"gone","area":"B2:C3"}}]"#,
        );
        let mut now = with(
            r#"[{"type":"note","sheetId":"s1","put":{"id":"kept","cell":"A1","text":"same"}},
                {"type":"note","sheetId":"s1","put":{"id":"other","cell":"A2","text":"now"}},
                {"type":"note","sheetId":"s2","put":{"id":"new","cell":"D4","text":"later"}}]"#,
        );

        let changes = now.objects().changes_to(version.objects());
        let ids: Vec<_> = changes
            .iter()
            .map(|(key, object)| (key.id.as_str(), object.is_some()))
            .collect();
        assert_eq!(ids, [("other", true), ("new", false), ("gone", true)]);

        change(&mut now, changes);
        assert_eq!(now, version);
        assert!(now.objects().changes_to(version.objects()).is_empty());
    }

    /// One after the other, the table and the merge would refuse each other.
    #[test]
    fn a_table_takes_the_cells_of_a_merge_back() {
        let version = with(
            r#"[{"type":"table","sheetId":"s1","put":{"id":"t","name":"Sales","area":"A1:B3",
                 "columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}}]"#,
        );
        let mut now = with(r#"[{"type":"merge","sheetId":"s1","put":{"id":"m","area":"A1:B2"}}]"#);

        let changes = now.objects().changes_to(version.objects());
        change(&mut now, changes);

        assert_eq!(now, version);
    }
}
