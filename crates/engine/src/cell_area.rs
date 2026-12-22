//! Areas from the numbers that JavaScript passes.

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

/// The area between two corners, each a row and a column; `None` past Excel's
/// sheet.
pub(crate) const fn area_between(first: (u32, u32), last: (u32, u32)) -> Option<Area> {
    let (Some(top), Some(left), Some(bottom), Some(right)) = (
        Row::new(first.0),
        Col::new(first.1),
        Row::new(last.0),
        Col::new(last.1),
    ) else {
        return None;
    };
    Some(Area::new(
        CellPos {
            row: top,
            col: left,
        },
        CellPos {
            row: bottom,
            col: right,
        },
    ))
}

/// `rows` by `columns` cells from (`row`, `column`); `None` for none and for
/// cells past Excel's sheet.
pub(crate) fn area_at((row, column): (u32, u32), (rows, columns): (u32, u32)) -> Option<Area> {
    let last_row = Lines::new(Axis::Row, row, rows)?.last();
    let last_column = Lines::new(Axis::Column, column, columns)?.last();
    area_between((row, column), (last_row, last_column))
}
