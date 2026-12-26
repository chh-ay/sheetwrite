use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Col;
use sheetwrite_base::shift::Carried;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;

use crate::record::{checked_list, record, Fields, Input, ObjectWriter, Record};
use crate::table::filter_condition::FilterCondition;
use crate::table::sort_keys::column_after_shift;
use crate::table::sort_keys::insert_by_column;
use crate::table::sort_keys::SortKeys;

/// Buttons on the first row of an area, and the rows below it that they hide or
/// order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFilter {
    area: Area,
    columns: FilterColumns,
    sort_keys: SortKeys,
}

record! {
    FilterColumn {
        column: Col = "column",
        condition: Option<FilterCondition> = "condition",
        hides_button: bool = "hidesButton",
    }
}

checked_list! {
    /// Only columns with a condition or without a button, from left to right.
    #[derive(Default)]
    FilterColumns of FilterColumn, up to usize_from_u32(Axis::Column.length()), if are_in_order
}

fn are_in_order(columns: &[FilterColumn]) -> bool {
    columns.is_sorted_by(|before, column| before.column < column.column)
}

impl SheetFilter {
    /// `None` when a column with a condition or a sort key isn't in `area`.
    #[must_use]
    pub fn new(area: Area, columns: FilterColumns, sort_keys: SortKeys) -> Option<Self> {
        let own_columns = area.lines(Axis::Column);
        let is_inside = |column: Col| {
            own_columns.first() <= column.index() && column.index() <= own_columns.last()
        };

        let is_valid = columns.as_slice().iter().all(|one| is_inside(one.column))
            && sort_keys.as_slice().iter().all(|key| is_inside(key.column));

        is_valid.then_some(Self {
            area,
            columns,
            sort_keys,
        })
    }

    #[must_use]
    pub const fn area(&self) -> Area {
        self.area
    }

    #[must_use]
    pub const fn columns(&self) -> &FilterColumns {
        &self.columns
    }

    #[must_use]
    pub const fn sort_keys(&self) -> &SortKeys {
        &self.sort_keys
    }

    /// Where the filter is after an edit on its sheet, as in Excel: it goes with
    /// its header row, and a condition goes with its column. It stays where it is
    /// when cells are cut, shift sideways, or shift in a part of its columns.
    pub(crate) fn after_shift(&self, shift: Shift) -> Option<Self> {
        let lines = match shift {
            Shift::Lines(lines) => lines,
            Shift::Part(part) if self.has_all_columns_in(part) => part.shift(),
            Shift::Part(_) | Shift::Cut(_) => return Some(self.clone()),
        };

        let header = self.area.lines(Axis::Row).first();
        let loses_header = matches!(lines, LineShift::Remove(removed)
            if removed.axis() == Axis::Row
                && removed.first() <= header
                && header <= removed.last());
        if loses_header {
            return None;
        }

        let area = match Shift::Lines(lines).carry(self.area) {
            Carried::Same => self.area,
            Carried::At(area) => area,
            Carried::Gone => return None,
        };
        if lines.axis() == Axis::Row {
            return Some(Self {
                area,
                ..self.clone()
            });
        }

        Some(Self {
            area,
            columns: self.columns.after_shift(lines, area),
            sort_keys: self.sort_keys.after_shift(lines, Some(area)),
        })
    }

    fn has_all_columns_in(&self, part: PartShift) -> bool {
        let across = part.across();
        across.axis() == Axis::Column && across.covers(self.area.lines(Axis::Column))
    }
}

impl FilterColumns {
    fn after_shift(&self, shift: LineShift, area: Area) -> Self {
        let mut columns: Vec<FilterColumn> = Vec::with_capacity(self.0.len());
        for own in &self.0 {
            if let Some(column) = column_after_shift(own.column, shift, Some(area)) {
                let after = FilterColumn {
                    column,
                    ..own.clone()
                };
                insert_by_column(&mut columns, after, |one| one.column);
            }
        }

        Self(columns)
    }
}

impl Record for SheetFilter {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["area", "columns", "sortKeys"]);
        let area: Area = fields.field("area");
        let filter = Self::new(area, fields.field("columns"), fields.field("sortKeys"));
        input.checked(filter, || Self {
            area,
            columns: FilterColumns::default(),
            sort_keys: SortKeys::default(),
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("area", &self.area);
        object.field("columns", &self.columns);
        object.field("sortKeys", &self.sort_keys);
        object.close();
    }
}

#[cfg(test)]
mod tests;
