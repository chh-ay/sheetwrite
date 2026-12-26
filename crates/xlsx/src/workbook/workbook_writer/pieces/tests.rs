use super::Ids;

#[test]
fn marked_names_become_ids() {
    let mut ids = Ids::default();
    ids.insert("chart", "rId7".to_owned()).unwrap();
    ids.insert("notes", "rId8".to_owned()).unwrap();

    let numbered = |xml| ids.put_into(xml).map(std::borrow::Cow::into_owned).ok();
    assert_eq!(numbered("<a/>").as_deref(), Some("<a/>"));
    assert_eq!(
        numbered("<a id=\"\u{1}chart\u{1}\"/><b id=\"\u{1}notes\u{1}\"/>").as_deref(),
        Some("<a id=\"rId7\"/><b id=\"rId8\"/>")
    );
    assert_eq!(numbered("\u{1}other\u{1}"), None);
    assert_eq!(numbered("\u{1}chart"), None);
    assert!(ids.insert("chart", "rId9".to_owned()).is_err());
}
