//! Where the pivot tables of a sheet are. What they show isn't read.

use sheetwrite_base::{Area, CellPos, Col, Row};

use crate::address::parse_area;
use crate::error::Result;
use crate::input::Input;
use crate::number::parse_index;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// The kind of relationship from a sheet to its pivot tables.
pub(crate) const PIVOT_TABLES: &str = "pivotTable";

/// Excel leaves one blank row between the report filters and the pivot below them.
const FILTER_GAP_ROWS: u32 = 1;

/// The name of a filter, its value and a blank column.
const FILTER_COLUMNS: u32 = 3;

/// The cells of one pivot table: its body, and the report filters above it. None when the part
/// names no place.
pub(crate) fn read_areas(mut xml: XmlReader<impl Input>) -> Result<Vec<Area>> {
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"location" => {
                return Ok(areas_of(tag));
            }
            Token::Finish => return Ok(Vec::new()),
            Token::Start(_) | Token::End | Token::Text(_) => {}
        }
    }
}

fn areas_of(location: StartTag<'_>) -> Vec<Area> {
    let place = location.attribute(b"ref");
    let Some(body) = place.and_then(|text| parse_area(text.bytes())) else {
        return Vec::new();
    };

    let count = |name: &[u8]| {
        let written = location.attribute(name);
        written
            .and_then(|text| parse_index(text.bytes()))
            .unwrap_or(0)
    };
    let filters = filters_above(body, count(b"rowPageCount"), count(b"colPageCount"));
    [Some(body), filters].into_iter().flatten().collect()
}

fn filters_above(body: Area, row_count: u32, column_count: u32) -> Option<Area> {
    let first = body.first();
    // A pivot that nobody has calculated yet names one cell and shows nothing.
    if first == body.last() {
        return None;
    }

    let last_row = first.row.index().checked_sub(FILTER_GAP_ROWS + 1)?;
    // The last filter has no blank column behind it.
    let width = column_count.checked_mul(FILTER_COLUMNS)?.checked_sub(2)?;
    let above = CellPos {
        row: Row::new(last_row.saturating_sub(row_count.checked_sub(1)?))?,
        col: first.col,
    };
    let end = CellPos {
        row: Row::new(last_row)?,
        col: Col::new(first.col.index().checked_add(width)?)?,
    };
    Some(Area::new(above, end))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            (r#"ref="A3" rowPageCount="1" colPageCount="1""#, &["A3"]),
            (r#"firstHeaderRow="1""#, &[]),
        ] {
            let part =
                format!("<pivotTableDefinition><location {location}/></pivotTableDefinition>");
            let read = read_areas(XmlReader::new(part.as_bytes(), "pivot.xml")).unwrap();

            let areas: Vec<_> = expected
                .iter()
                .map(|area| parse_area(area.as_bytes()).unwrap())
                .collect();
            assert_eq!(read, areas, "{location}");
        }
    }
}
