use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, CellPos};

/// For each column, the row before which array formulas fill it. One number is enough, also where
/// areas overlap: an area starts in the row being read, and the rows only go down.
#[derive(Debug, Default)]
pub(super) struct FilledColumns(Vec<u32>);

impl FilledColumns {
    pub(super) fn contains(&self, at: CellPos) -> bool {
        let end = self.0.get(usize_from_u32(at.col.index()));
        end.is_some_and(|row| at.row.index() < *row)
    }

    /// Adds an area that starts in the row being read.
    pub(super) fn add(&mut self, area: Area) {
        let first = usize_from_u32(area.first().col.index());
        let last = usize_from_u32(area.last().col.index());
        if self.0.len() <= last {
            self.0.resize(last + 1, 0);
        }

        let area_end = area.last().row.index() + 1;
        for end in &mut self.0[first..=last] {
            *end = area_end.max(*end);
        }
    }
}
