use sheetwrite_base::{Area, CellPos, Col, Row};

use crate::graph::DirtyRect;
use crate::types::CellKey;

/// The cells that the edit in progress gave content, also the same as before.
/// Only a sheet with ignored warnings lists them, because new content ends the
/// ignoring.
#[derive(Debug, Default)]
pub(crate) enum WrittenCells {
    #[default]
    Unlisted,
    Listed(Vec<Area>),
}

impl WrittenCells {
    /// Starts or stops the list. A list already started keeps its cells.
    pub(crate) fn list(&mut self, is_needed: bool) {
        match (is_needed, &*self) {
            (true, Self::Unlisted) => *self = Self::Listed(Vec::new()),
            (false, Self::Listed(_)) => *self = Self::Unlisted,
            (true, Self::Listed(_)) | (false, Self::Unlisted) => {}
        }
    }

    #[inline]
    pub(crate) fn add_cell(&mut self, cell: CellKey) {
        self.add(DirtyRect::cell(cell));
    }

    pub(crate) fn add_cells(&mut self, cells: impl Iterator<Item = CellKey>) {
        if matches!(self, Self::Listed(_)) {
            cells.for_each(|cell| self.add_cell(cell));
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, rect: DirtyRect) {
        if let Self::Listed(areas) = self {
            add_area(areas, rect);
        }
    }

    pub(crate) fn take(&mut self) -> Vec<Area> {
        match self {
            Self::Unlisted => Vec::new(),
            Self::Listed(areas) => std::mem::take(areas),
        }
    }
}

/// Cells written one after another down a column or along a row become one area.
#[cold]
#[inline(never)]
fn add_area(areas: &mut Vec<Area>, rect: DirtyRect) {
    let place = |row, column| {
        Some(CellPos {
            row: Row::new(row)?,
            col: Col::new(column)?,
        })
    };
    let corners = place(rect.row_start, rect.col_start).zip(place(rect.row_end, rect.col_end));
    let Some((first, last)) = corners else {
        return;
    };

    if let Some(area) = areas.last_mut() {
        let (start, end) = (area.first(), area.last());
        let goes_on_down = (start.col, end.col) == (first.col, last.col)
            && end.row.index() + 1 == first.row.index();
        let goes_on_right = (start.row, end.row) == (first.row, last.row)
            && end.col.index() + 1 == first.col.index();

        if goes_on_down || goes_on_right {
            *area = Area::new(start, last);
            return;
        }
    }

    areas.push(Area::new(first, last));
}
