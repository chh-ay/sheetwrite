use super::ObjectId;

#[test]
fn an_id_is_any_text_but_an_empty_one() {
    assert_eq!(ObjectId::new(""), None);
    for id in [" a ", "a\nb", &"a".repeat(300)] {
        assert_eq!(ObjectId::new(id).unwrap().as_str(), id);
    }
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
