//! Areas from the numbers that JavaScript passes.

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

/// The area between two corners, each a row and a column; `None` past Excel's
/// sheet.
pub(crate) const fn area_between(first: (u32, u32), last: (u32, u32)) -> Option<Area> {
    let (Some(first_cell), Some(last_cell)) = (cell_at(first), cell_at(last)) else {
        return None;
    };
    Some(Area::new(first_cell, last_cell))
}

/// `None` past Excel's sheet.
pub(crate) const fn cell_at((row, column): (u32, u32)) -> Option<CellPos> {
    match (Row::new(row), Col::new(column)) {
        (Some(on_row), Some(on_column)) => Some(CellPos {
            row: on_row,
            col: on_column,
        }),
        _ => None,
    }
}

/// `rows` by `columns` cells from (`row`, `column`); `None` for none and for
/// cells past Excel's sheet.
pub(crate) fn area_at((row, column): (u32, u32), (rows, columns): (u32, u32)) -> Option<Area> {
    let last_row = Lines::new(Axis::Row, row, rows)?.last();
    let last_column = Lines::new(Axis::Column, column, columns)?.last();
    area_between((row, column), (last_row, last_column))
}
