use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;

/// For each column, the row before which array formulas fill it. One number is enough: an area
/// starts in the row being read, and the rows only go down.
#[derive(Debug, Default)]
pub(super) struct FilledColumns(Vec<u32>);

impl FilledColumns {
    pub(super) fn contains(&self, at: CellPos) -> bool {
        let end = self.0.get(usize_from_u32(at.col.index()));
        end.is_some_and(|row| at.row.index() < *row)
    }

    /// Adds an area that starts in the row being read. `false` when another area has some of its
    /// cells, which leaves this one out: its formula can't fill it, so its cells keep their values.
    pub(super) fn add(&mut self, area: Area) -> bool {
        let first = usize_from_u32(area.first().col.index());
        let last = usize_from_u32(area.last().col.index());
        let taken = self.0.iter().take(last + 1).skip(first);
        if taken.copied().any(|end| end > area.first().row.index()) {
            return false;
        }

        if self.0.len() <= last {
            self.0.resize(last + 1, 0);
        }

        let area_end = area.last().row.index() + 1;
        for end in &mut self.0[first..=last] {
            *end = area_end;
        }

        true
    }
}
