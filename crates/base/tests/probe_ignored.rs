use sheetwrite_base::same_name;

#[test]
fn ignored_characters_are_excels() {
    for (other, is_same) in [
        ("a\u{AD}b", true),
        ("a\u{200C}b", true),
        ("a\u{200D}b", true),
        ("a\u{2060}b", true),
        ("a\u{FEFF}b", true),
        ("AB", true),
        ("a\u{200B}b", false),
        ("ab\u{A0}", false),
        ("ab ", false),
        (" ab", false),
        ("ac", false),
    ] {
        println!("PROBE {other:?} {} {}", same_name("ab", other), if same_name("ab", other) == is_same { "" } else { "WRONG" });
    }
}
