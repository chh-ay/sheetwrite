use super::{Opening, Version};

#[test]
fn a_version_has_one_spelling() {
    let version = Version::first(Opening::new(0x6f1c_09a2)).next().next();
    let text = version.to_string();
    assert_eq!(text, "000000006f1c09a2-2");
    assert_eq!(Version::from_text(&text), Some(version));

    for other in [
        "",
        "2",
        "-2",
        "6f1c09a2-2",
        "000000006F1C09A2-2",
        "000000006f1c09a2-02",
        "000000006f1c09a2-+2",
        "000000006f1c09a2-",
        "000000006f1c09a2-2 ",
        "000000006f1c09a2-18446744073709551616",
    ] {
        assert_eq!(Version::from_text(other), None, "{other}");
    }
}

#[test]
fn the_same_edit_of_another_opening_is_another_version() {
    let of = |random| Version::first(Opening::new(random)).next();
    assert_ne!(of(1), of(2));
}
