use sheetwrite_base::{CellPos, Col, Row};

use super::{Item, ItemId, Items};
use crate::note::{Note, NoteText};

fn note(id: &str, text: &str) -> Note {
    Note {
        id: ItemId::new(id).unwrap(),
        at: CellPos {
            row: Row::new(0).unwrap(),
            col: Col::new(0).unwrap(),
        },
        text: NoteText::new(text).unwrap(),
        is_shown: false,
    }
}

#[test]
fn items_keep_the_same_order_whatever_order_they_came_in() {
    let mut items = Items::default();
    for id in ["b", "c", "a"] {
        assert_eq!(items.put(note(id, id)), None);
    }
    let replaced = items.put(note("b", "new"));
    assert_eq!(replaced, Some(note("b", "b")));

    let ids = |items: &Items<Note>| -> Vec<String> {
        let ids = items.as_slice().iter().map(|note| note.id().as_str());
        ids.map(str::to_owned).collect()
    };
    assert_eq!(ids(&items), ["a", "b", "c"]);

    let removed = ItemId::new("b").unwrap();
    assert_eq!(items.remove(&removed), Some(note("b", "new")));
    assert_eq!(items.remove(&removed), None);
    assert_eq!(items.get(&removed), None);
    assert_eq!(ids(&items), ["a", "c"]);
}

#[test]
fn an_id_has_visible_ends_and_at_most_128_units() {
    assert!(ItemId::new(&"é".repeat(128)).is_some());
    assert!(ItemId::new(&"😀".repeat(64)).is_some());
    for id in ["", " a", "a ", "a\nb", "a\u{7f}"] {
        assert_eq!(ItemId::new(id), None, "{id:?}");
    }
    assert_eq!(ItemId::new(&"a".repeat(129)), None);
    assert_eq!(ItemId::new(&"😀".repeat(65)), None);
}
