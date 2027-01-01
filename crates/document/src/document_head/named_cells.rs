//! What the settings and the objects of a sheet say about its cells.

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

use super::SheetHead;
use crate::object::DocumentObject;
use crate::objects::for_each_area;

impl SheetHead {
    /// The last row and the last column with a setting or an object. What goes on to Excel's last
    /// line, such as a rule for whole columns, counts only where it starts.
    #[must_use]
    pub fn last_named_cell(&self) -> CellPos {
        let mut last = CellPos::A1;
        let mut reach = |lines: Lines| {
            let goes_to_the_end = lines.last() + 1 == lines.axis().length();
            let line = if goes_to_the_end {
                lines.first()
            } else {
                lines.last()
            };
            match lines.axis() {
                Axis::Row => last.row = last.row.max(Row::new(line).unwrap_or(last.row)),
                Axis::Column => last.col = last.col.max(Col::new(line).unwrap_or(last.col)),
            }
        };

        for (rows, _) in self.settings.rows.iter() {
            reach(rows);
        }
        for (columns, _) in self.settings.columns.iter() {
            reach(columns);
        }
        let filter = self.settings.filter.iter().map(|own| own.area());
        let mut reach_area = |area: Area| {
            reach(area.lines(Axis::Row));
            reach(area.lines(Axis::Column));
        };
        filter.for_each(&mut reach_area);
        for object in &self.objects.0 {
            for_each_area(&object.0, &mut reach_area);
        }
        last
    }

    /// The first and the last row of each run that shows nothing.
    #[must_use]
    pub fn hidden_rows(&self) -> Vec<[u32; 2]> {
        let runs = self.settings.rows.iter();
        runs.filter(|(_, settings)| {
            let height = settings.height.as_ref();
            settings.is_hidden || height.is_some_and(|own| own.points.get() == 0.0)
        })
        .map(|(rows, _)| [rows.first(), rows.last()])
        .collect()
    }

    /// Hidden rows in these were hidden by a filter and not by hand, as Excel sees them.
    #[must_use]
    pub fn filtered_areas(&self) -> Vec<Area> {
        let of_sheet = self.settings.filter.as_ref().filter(|filter| {
            let mut columns = filter.columns().as_slice().iter();
            columns.any(|column| column.condition.is_some())
        });
        let of_tables = self.objects.0.iter().filter_map(|object| {
            let DocumentObject::Table(table) = &object.0 else {
                return None;
            };
            let mut columns = table.filter.as_ref()?.columns.as_slice().iter();
            columns
                .any(|column| column.condition.is_some())
                .then_some(table.area)
        });
        let first = of_sheet.map(|filter| filter.area());
        first.into_iter().chain(of_tables).collect()
    }
}
