use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Lines};

use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;

/// Rows in a new order, in some columns. It stays one sort when others move its columns
/// apart, so that each column is sorted once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSort {
    sheet_id: SheetId,
    rows: Lines,
    /// From left to right, with other columns between them.
    columns: Vec<Lines>,
    order: RowOrder,
}

impl RowSort {
    /// `None` when the order has more or fewer rows than the area, or leaves every row in
    /// its place: that is no change.
    #[must_use]
    pub fn new(area: &SheetArea, order: RowOrder) -> Option<Self> {
        let rows = area.area.lines(Axis::Row);
        let is_for_them = order.as_slice().len() == usize_from_u32(rows.count());
        let moves_any = (0..).zip(order.as_slice()).any(|(row, &from)| row != from);

        (is_for_them && moves_any).then(|| Self {
            sheet_id: area.sheet_id.clone(),
            rows,
            columns: vec![area.area.lines(Axis::Column)],
            order,
        })
    }

    #[must_use]
    pub const fn sheet_id(&self) -> &SheetId {
        &self.sheet_id
    }

    #[must_use]
    pub const fn rows(&self) -> Lines {
        self.rows
    }

    #[must_use]
    pub fn columns(&self) -> &[Lines] {
        &self.columns
    }

    /// The sorted cells, one area for each part of the columns.
    #[must_use]
    pub fn areas(&self) -> Vec<Area> {
        let any = Area::new(CellPos::A1, CellPos::A1).with_lines(self.rows);
        let columns = self.columns.iter();
        columns.map(|&lines| any.with_lines(lines)).collect()
    }

    #[must_use]
    pub const fn order(&self) -> &RowOrder {
        &self.order
    }

    #[must_use]
    pub fn reversed(&self) -> Self {
        Self {
            order: self.order.reversed(),
            ..self.clone()
        }
    }

    /// Where the rows of `own`, some of the sorted cells, are afterwards. `new_rows` is the
    /// order reversed. `None` when they lie in more than `pieces_max` pieces.
    pub(crate) fn pieces_after(
        &self,
        own: Area,
        new_rows: &RowOrder,
        pieces_max: usize,
    ) -> Option<Vec<Area>> {
        let first_row = self.rows.first();
        let rows = own.lines(Axis::Row);
        let start = usize_from_u32(rows.first() - first_row);
        let end = start + usize_from_u32(rows.count());
        let mut places = new_rows.as_slice()[start..end].to_vec();
        places.sort_unstable();

        let runs = places.chunk_by(|&row, &next| row + 1 == next);
        let pieces = runs.filter_map(|run| {
            let (first, last) = (run.first()?, run.last()?);
            let lines = Lines::between(Axis::Row, first_row + first, first_row + last)?;
            Some(own.with_lines(lines))
        });
        let found: Vec<_> = pieces.take(pieces_max.saturating_add(1)).collect();
        (found.len() <= pieces_max).then_some(found)
    }

    pub(super) fn with_rows(&self, rows: Lines, order: RowOrder) -> Self {
        Self {
            sheet_id: self.sheet_id.clone(),
            rows,
            columns: self.columns.clone(),
            order,
        }
    }

    /// `places` are where its columns are now, in any order. Those between which there are
    /// only `landed` columns become one part. `None` when no column is left.
    pub(super) fn with_columns(
        &self,
        mut places: Vec<Lines>,
        landed: Option<Lines>,
    ) -> Option<Self> {
        places.sort_unstable_by_key(|columns| columns.first());
        let mut columns: Vec<Lines> = Vec::with_capacity(places.len());

        for next in places {
            let whole = columns.last().and_then(|before| {
                let between = Lines::between(Axis::Column, before.last() + 1, next.first() - 1);
                let is_one = between.is_none_or(|gap| landed.is_some_and(|new| new.covers(gap)));
                is_one
                    .then(|| Lines::between(Axis::Column, before.first(), next.last()))
                    .flatten()
            });
            if let (Some(joined), Some(last)) = (whole, columns.last_mut()) {
                *last = joined;
            } else {
                columns.push(next);
            }
        }

        (!columns.is_empty()).then(|| Self {
            columns,
            ..self.clone()
        })
    }
}
