use sheetwrite_base::{Area, Axis, Carried, Shift};

use crate::record::{Fields, Input, ObjectWriter, Record};
use crate::sheet_filter::shifts_all_columns;
use crate::sort_keys::SortKeys;

/// How the rows of an area were sorted last, with or without filter buttons above them. It
/// only says so and orders nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetSort {
    area: Area,
    keys: SortKeys,
}

impl SheetSort {
    /// `None` without a key, or when one isn't in `area`.
    #[must_use]
    pub fn new(area: Area, keys: SortKeys) -> Option<Self> {
        let columns = area.lines(Axis::Column);
        let mut all = keys.as_slice().iter();
        let is_valid =
            !keys.as_slice().is_empty() && all.all(|key| columns.contains(key.column.index()));
        is_valid.then_some(Self { area, keys })
    }

    #[must_use]
    pub const fn area(&self) -> Area {
        self.area
    }

    #[must_use]
    pub const fn keys(&self) -> &SortKeys {
        &self.keys
    }

    /// Where it is after an edit on its sheet, as the sheet's filter. `None` when a key is gone or
    /// leaves the area: the others alone would claim an order that the rows don't have.
    pub(crate) fn after_shift(&self, shift: Shift) -> Option<Self> {
        let lines = match shift {
            Shift::Lines(lines) => lines,
            Shift::Part(part) if shifts_all_columns(part, self.area) => part.shift(),
            Shift::Part(_) | Shift::Cut(_) => return Some(self.clone()),
        };

        let area = match Shift::Lines(lines).carry(self.area) {
            Carried::Same => self.area,
            Carried::At(area) => area,
            Carried::Gone => return None,
        };
        if lines.axis() == Axis::Row {
            return Some(Self {
                area,
                keys: self.keys.clone(),
            });
        }

        let keys = self.keys.after_shift(lines, Some(area));
        let keeps_all = keys.as_slice().len() == self.keys.as_slice().len();
        keeps_all.then_some(Self { area, keys })
    }
}

impl Record for SheetSort {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["area", "keys"]);
        let area: Area = fields.field("area");
        let sort = Self::new(area, fields.field("keys"));
        input.checked(sort, || Self {
            area,
            keys: SortKeys::default(),
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("area", &self.area);
        object.field("keys", &self.keys);
        object.close();
    }
}

#[cfg(test)]
mod tests;
