//! What the settings and the objects of a sheet say about its cells.

use sheetwrite_base::{Area, Axis, CellPos, Col, Lines, Row};

use super::SheetHead;
use crate::object::DocumentObject;
use crate::objects::for_each_area;

const ON_SHEET: &str = "`Lines` has only lines of a sheet";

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
                Axis::Row => last.row = last.row.max(Row::new(line).expect(ON_SHEET)),
                Axis::Column => last.col = last.col.max(Col::new(line).expect(ON_SHEET)),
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

    /// Whether a filter of the sheet or of a table can hide rows.
    #[must_use]
    pub fn has_active_filter(&self) -> bool {
        let of_sheet = self.settings.filter.as_ref().is_some_and(|filter| {
            let mut columns = filter.columns().as_slice().iter();
            columns.any(|column| column.condition.is_some())
        });
        let is_filtered = |object: &DocumentObject| {
            let DocumentObject::Table(table) = object else {
                return false;
            };
            let filter = table.filter.iter();
            let mut columns = filter.flat_map(|own| own.columns.as_slice());
            columns.any(|column| column.condition.is_some())
        };
        of_sheet || self.objects.0.iter().any(|own| is_filtered(&own.0))
    }
}
