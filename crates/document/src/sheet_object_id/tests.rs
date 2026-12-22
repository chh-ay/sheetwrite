use super::SheetObjectId;

#[test]
fn an_id_has_visible_ends_and_at_most_128_units() {
    assert!(SheetObjectId::new(&"é".repeat(128)).is_some());
    assert!(SheetObjectId::new(&"😀".repeat(64)).is_some());
    for id in ["", " a", "a ", "a\nb", "a\u{7f}"] {
        assert_eq!(SheetObjectId::new(id), None, "{id:?}");
    }

    assert_eq!(SheetObjectId::new(&"a".repeat(129)), None);
    assert_eq!(SheetObjectId::new(&"😀".repeat(65)), None);
}

#[test]
fn a_numbered_id_is_still_a_valid_id() {
    let numbered = |id: &str| {
        let with_number = SheetObjectId::new(id).unwrap().with_number(12);
        let text = with_number.as_str().to_owned();
        assert_eq!(SheetObjectId::new(&text), Some(with_number));
        text
    };

    assert_eq!(numbered("n1"), "n1-12");
    assert_eq!(numbered(&"a".repeat(128)), "a".repeat(125) + "-12");
    assert_eq!(numbered(&"😀".repeat(64)), "😀".repeat(62) + "-12");
}
