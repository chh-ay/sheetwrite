use super::{SheetName, SheetNameFault};

#[test]
fn excels_rules_decide_what_a_name_may_be() {
    let thirty_one = "x".repeat(31);
    for name in [
        "Data",
        " a ",
        "it's",
        "Q1 & Q2 (new)!",
        "日本",
        "History",
        &thirty_one,
    ] {
        let accepted = SheetName::new(name);
        assert_eq!(
            accepted.as_ref().map(SheetName::as_str),
            Ok(name),
            "{name:?}"
        );
    }

    for (name, fault) in [
        ("", SheetNameFault::Blank),
        ("  ", SheetNameFault::Blank),
        (&"x".repeat(32), SheetNameFault::TooLong),
        // An emoji is two units, as in Excel.
        (&"😀".repeat(16), SheetNameFault::TooLong),
        ("'a", SheetNameFault::ApostropheAtAnEnd),
        ("a'", SheetNameFault::ApostropheAtAnEnd),
        ("a/b", SheetNameFault::ForbiddenCharacter),
        ("a\\b", SheetNameFault::ForbiddenCharacter),
        ("a?", SheetNameFault::ForbiddenCharacter),
        ("a*", SheetNameFault::ForbiddenCharacter),
        ("a[1]", SheetNameFault::ForbiddenCharacter),
        ("a:b", SheetNameFault::ForbiddenCharacter),
        ("a\nb", SheetNameFault::ForbiddenCharacter),
    ] {
        assert_eq!(SheetName::new(name), Err(fault), "{name:?}");
    }
}
