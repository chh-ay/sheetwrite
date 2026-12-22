use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{Fields, Input, ObjectWriter, Record};
use crate::change::SheetId;

const FIRST_CELL: CellPos = match (Row::new(0), Col::new(0)) {
    (Some(row), Some(column)) => CellPos { row, col: column },
    _ => unreachable!(),
};

impl Record for Row {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(u32::read(input)).unwrap_or_else(|| {
            input.refuse();
            FIRST_CELL.row
        })
    }

    fn write(&self, out: &mut String) {
        self.index().write(out);
    }
}

impl Record for Col {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(u32::read(input)).unwrap_or_else(|| {
            input.refuse();
            FIRST_CELL.col
        })
    }

    fn write(&self, out: &mut String) {
        self.index().write(out);
    }
}

impl Record for CellPos {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["row", "col"]);
        Self {
            row: fields.field("row"),
            col: fields.field("col"),
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("row", &self.row);
        object.field("col", &self.col);
        object.close();
    }
}

impl Record for Area {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["first", "last"]);
        Self::new(fields.field("first"), fields.field("last"))
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("first", &self.first());
        object.field("last", &self.last());
        object.close();
    }
}

impl Record for SheetId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let id = input.string();
        if id.is_empty() {
            input.refuse();
        }

        Self::new(&id)
    }

    fn write(&self, out: &mut String) {
        super::write_string(out, self.as_str());
    }
}
