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

/// Where the pivot tables of a sheet are.
#[derive(Debug, Default)]
pub struct PivotAreas {
    /// The body of each pivot table, and the report filters above it.
    pub areas: Vec<Area>,
    /// The place of a pivot table, or of its filters, can't be read.
    pub has_unread: bool,
}

impl PivotAreas {
    const fn unread() -> Self {
        Self {
            areas: Vec::new(),
            has_unread: true,
        }
    }
}

/// The place of one pivot table.
pub(crate) fn read_areas(mut xml: XmlReader<impl Input>) -> Result<PivotAreas> {
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"location" => {
                return Ok(areas_of(tag));
            }
            Token::Finish => return Ok(PivotAreas::unread()),
            Token::Start(_) | Token::End | Token::Text(_) => {}
        }
    }
}

fn areas_of(location: StartTag<'_>) -> PivotAreas {
    let place = location.attribute(b"ref");
    let Some(body) = place.and_then(|text| parse_area(text.bytes())) else {
        return PivotAreas::unread();
    };

    let count = |name: &[u8], default: u32| {
        let written = location.attribute(name);
        written.map_or(Some(default), |text| parse_index(text.bytes()))
    };
    let row_count = count(b"rowPageCount", 0);
    let filters = row_count
        .zip(count(b"colPageCount", 1))
        .map(|(rows, columns)| filters_above(body, rows, columns));
    PivotAreas {
        areas: [Some(body), filters.flatten()]
            .into_iter()
            .flatten()
            .collect(),
        has_unread: filters.is_none(),
    }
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
