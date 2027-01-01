use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Lines};

use crate::ids::SheetId;
use crate::sheet_area::SheetArea;
use crate::sorted_rows::RowOrder;

/// Rows in a new order, in some columns. It stays one sort when others move its columns
/// apart, so that each column is sorted once.
#[derive(Clone, Debug)]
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
        let columns = vec![area.area.lines(Axis::Column)];
        Self::from_parts(area.sheet_id.clone(), rows, columns, order)
    }

    /// As [`Self::new`], for columns with others between them, from left to right.
    pub(crate) fn from_parts(
        sheet_id: SheetId,
        rows: Lines,
        columns: Vec<Lines>,
        order: RowOrder,
    ) -> Option<Self> {
        let is_for_them =
            rows.axis() == Axis::Row && order.as_slice().len() == usize_from_u32(rows.count());
        let moves_any = (0..).zip(order.as_slice()).any(|(row, &from)| row != from);
        let are_columns = !columns.is_empty()
            && columns.iter().all(|part| part.axis() == Axis::Column)
            && columns
                .windows(2)
                .all(|pair| pair[0].last() < pair[1].first());

        (is_for_them && moves_any && are_columns).then_some(Self {
            sheet_id,
            rows,
            columns,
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
