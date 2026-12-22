use super::ObjectId;

#[test]
fn an_id_has_visible_ends_and_at_most_255_units() {
    assert!(ObjectId::new(&"é".repeat(255)).is_some());
    assert!(ObjectId::new(&"😀".repeat(127)).is_some());
    for id in ["", " a", "a ", "a\nb", "a\u{7f}"] {
        assert_eq!(ObjectId::new(id), None, "{id:?}");
    }

    assert_eq!(ObjectId::new(&"a".repeat(256)), None);
    assert_eq!(ObjectId::new(&"😀".repeat(128)), None);
}

#[test]
fn a_numbered_id_is_still_a_valid_id() {
    let numbered = |id: &str| {
        let with_number = ObjectId::new(id).unwrap().with_number(12);
        let text = with_number.as_str().to_owned();
        assert_eq!(ObjectId::new(&text), Some(with_number));
        text
    };

    assert_eq!(numbered("n1"), "n1-12");
    assert_eq!(numbered(&"a".repeat(255)), "a".repeat(252) + "-12");
    assert_eq!(numbered(&"😀".repeat(127)), "😀".repeat(126) + "-12");
}
