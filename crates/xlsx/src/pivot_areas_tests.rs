use crate::address::parse_area;
use crate::pivot_areas::read_areas;
use crate::xml::reader::XmlReader;

#[test]
fn a_pivot_covers_its_body_and_its_report_filters() {
    for (location, expected) in [
        (r#"ref="A3:D7""#, &["A3:D7"][..]),
        (
            r#"ref="A3:B6" rowPageCount="1" colPageCount="1""#,
            &["A3:B6", "A1:B1"],
        ),
        (
            r#"ref="C6:F9" rowPageCount="2" colPageCount="2""#,
            &["C6:F9", "C3:G4"],
        ),
        (r#"ref="A3:B6" rowPageCount="1""#, &["A3:B6", "A1:B1"]),
        (r#"ref="A3" rowPageCount="1" colPageCount="1""#, &["A3"]),
        (r#"ref="A3:B6" rowPageCount="many""#, &["A3:B6"]),
        (r#"firstHeaderRow="1""#, &[]),
    ] {
        let part = format!("<pivotTableDefinition><location {location}/></pivotTableDefinition>");
        let read = read_areas(XmlReader::new(part.as_bytes(), "pivot.xml")).unwrap();

        let areas: Vec<_> = expected
            .iter()
            .map(|area| parse_area(area.as_bytes()).unwrap())
            .collect();
        assert_eq!(read.areas, areas, "{location}");
        let is_unread = location.contains("many") || expected.is_empty();
        assert_eq!(read.has_unread, is_unread, "{location}");
    }
}
