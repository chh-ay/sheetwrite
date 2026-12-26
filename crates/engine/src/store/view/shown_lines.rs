use sheetwrite_base::{Area, Axis, Col, Row};

/// The rows or the columns of a part by their index, to find those of an area without going
/// through all. A sorted sheet shows its rows in any order.
pub(super) struct ShownLines {
    axis: Axis,
    /// Index and place in the part, sorted.
    lines: Vec<(u32, usize)>,
}

impl ShownLines {
    pub(super) fn of_rows(rows: &[Row]) -> Self {
        Self::new(Axis::Row, rows.iter().map(|row| row.index()))
    }

    pub(super) fn of_columns(columns: &[Col]) -> Self {
        Self::new(Axis::Column, columns.iter().map(|column| column.index()))
    }

    fn new(axis: Axis, indexes: impl Iterator<Item = u32>) -> Self {
        let mut lines: Vec<_> = indexes.zip(0..).collect();
        lines.sort_unstable();
        Self { axis, lines }
    }

    /// Their places in the part.
    pub(super) fn places_in(&self, area: Area) -> impl Iterator<Item = usize> + '_ {
        let asked = area.lines(self.axis);
        let start = self
            .lines
            .partition_point(|&(line, _)| line < asked.first());
        self.lines[start..]
            .iter()
            .take_while(move |&&(line, _)| asked.contains(line))
            .map(|&(_, place)| place)
    }
}
