//! Blocks of cells and the areas they go to.

use std::num::NonZeroU32;

use sheetwrite_base::{Area, Axis, CellPos, Col, Row};

use crate::cell_block::{BlockSize, CellOffset};

/// `None` when it goes past Excel's last row or column.
pub(crate) fn area_of_block(first: CellPos, size: BlockSize) -> Option<Area> {
    let last_row = first.row.index().checked_add(size.rows.get() - 1)?;
    let last_column = first.col.index().checked_add(size.columns.get() - 1)?;
    let last = CellPos {
        row: Row::new(last_row)?,
        col: Col::new(last_column)?,
    };

    Some(Area::new(first, last))
}

pub(crate) fn size_of(area: Area) -> BlockSize {
    let count = |axis: Axis| {
        let lines = area.lines(axis);
        NonZeroU32::MIN.saturating_add(lines.last() - lines.first())
    };

    BlockSize {
        rows: count(Axis::Row),
        columns: count(Axis::Column),
    }
}

pub(crate) const fn offset_in(area: Area, at: CellPos) -> CellOffset {
    CellOffset {
        row: at.row.index() - area.first().row.index(),
        column: at.col.index() - area.first().col.index(),
    }
}

/// Down each column, as the engine keeps its cells.
pub(crate) fn cells_of(area: Area) -> impl Iterator<Item = CellPos> {
    let columns = area.first().col.index()..=area.last().col.index();
    let rows = area.first().row.index()..=area.last().row.index();

    columns.filter_map(Col::new).flat_map(move |column| {
        rows.clone()
            .filter_map(Row::new)
            .map(move |row| CellPos { row, col: column })
    })
}
