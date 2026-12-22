use super::NameText;

/// Recorded in Excel 16.0 (build 20625).
#[test]
fn a_name_is_what_excel_takes() {
    let longest = "n".repeat(255);
    let taken = [
        "Rate",
        "rate",
        "XFE1",
        "a.b",
        "_a",
        "\\",
        "a\\b",
        "a?b",
        "a?",
        "SUM",
        "Print_Area",
        "é",
        "日",
        &longest,
    ];
    for name in taken {
        assert!(NameText::new(name).is_some(), "{name}");
    }

    let too_long = "n".repeat(256);
    let refused = [
        "A1", "XFD1", "R1C1", "R", "c", "RC", "R2", "TRUE", "true", "a b", "1a", ".a", "\\a", "?a",
        "a'b", "a-b", "a!b", "_xlnm.x", "", &too_long,
    ];
    for name in refused {
        assert_eq!(NameText::new(name), None, "{name}");
    }
}
