use crate::place::a1_notation::read_written_area;
use crate::place::a1_notation::sheet_name_needs_quotes;
use crate::place::a1_notation::write_area;
use crate::place::a1_notation::AreaEnd;
use crate::place::Area;

fn area(text: &str) -> Option<Area> {
    let (start, end) = text.split_once(':').unwrap_or((text, text));
    AreaEnd::read(start)?.area_to(AreaEnd::read(end)?)
}

#[test]
fn an_area_is_written_in_its_one_short_form() {
    for (text, written) in [
        ("B2", "B2"),
        ("$b$2", "B2"),
        ("B2:B2", "B2"),
        ("C5:B2", "B2:C5"),
        ("B5:C2", "B2:C5"),
        ("XFD1048576", "XFD1048576"),
        ("A:$C", "A:C"),
        ("C:A", "A:C"),
        ("AA:AZ", "AA:AZ"),
        ("3:$1", "1:3"),
        ("7:7", "7:7"),
        ("B1:B1048576", "B:B"),
        ("A2:XFD3", "2:3"),
        ("A:XFD", "1:1048576"),
    ] {
        let mut out = String::new();
        write_area(area(text).unwrap(), &mut out);
        assert_eq!(out, written, "{text}");
        assert_eq!(read_written_area(&out), area(text), "{text}");
        assert_eq!(read_written_area(text).is_some(), text == written, "{text}");
    }
}

#[test]
fn text_that_names_no_cells_of_a_sheet_is_refused() {
    for text in [
        "",
        "$",
        "A0",
        "0:1",
        "XFE1",
        "A1048577",
        "AAAA1",
        "A99999999999",
        "A$",
        "$$A1",
        "A1$",
        "1A",
        "A-1",
        "É1",
        "A:1",
        "A1:B",
        "A1:",
    ] {
        assert_eq!(area(text), None, "{text}");
    }
}

#[test]
fn a_sheet_name_that_reads_as_something_else_needs_quotes() {
    for name in [
        "", "Q1 Sales", "2024", "It's", "B2", "xfd1", "Größe", "a.b", "R1C1", "rc", "TRUE",
    ] {
        assert!(sheet_name_needs_quotes(name), "{name}");
    }
    for name in ["Data", "_x1", "Sheet1", "ABCD1"] {
        assert!(!sheet_name_needs_quotes(name), "{name}");
    }
}
