//! Areas from the numbers that JavaScript passes.

use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;

/// The area between two corners, each a row and a column; `None` past Excel's
/// sheet.
pub(crate) const fn area_between(first: (u32, u32), last: (u32, u32)) -> Option<Area> {
    let (Some(first_cell), Some(last_cell)) = (cell_at(first.0, first.1), cell_at(last.0, last.1))
    else {
        return None;
    };
    Some(Area::new(first_cell, last_cell))
}

/// `None` past Excel's sheet.
pub(crate) const fn cell_at(row: u32, column: u32) -> Option<CellPos> {
    let (Some(on_row), Some(on_column)) = (Row::new(row), Col::new(column)) else {
        return None;
    };
    Some(CellPos {
        row: on_row,
        col: on_column,
    })
}

/// `rows` by `columns` cells from (`row`, `column`); `None` for none and for
/// cells past Excel's sheet.
pub(crate) fn area_at((row, column): (u32, u32), (rows, columns): (u32, u32)) -> Option<Area> {
    let last_row = Lines::new(Axis::Row, row, rows)?.last();
    let last_column = Lines::new(Axis::Column, column, columns)?.last();
    area_between((row, column), (last_row, last_column))
}
