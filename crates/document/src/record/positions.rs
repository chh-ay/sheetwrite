use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{Fields, Input, ObjectWriter, Record};

const FIRST_CELL: CellPos = match (Row::new(0), Col::new(0)) {
    (Some(row), Some(column)) => CellPos { row, col: column },
    _ => unreachable!(),
};

impl Record for Row {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let index = u32::read(input);
        input.checked(Self::new(index), || FIRST_CELL.row)
    }

    fn write(&self, out: &mut String) {
        self.index().write(out);
    }
}

impl Record for Col {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let index = u32::read(input);
        input.checked(Self::new(index), || FIRST_CELL.col)
    }

    fn write(&self, out: &mut String) {
        self.index().write(out);
    }
}

impl Record for CellPos {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["rowIndex", "columnIndex"]);
        Self {
            row: fields.field("rowIndex"),
            col: fields.field("columnIndex"),
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("rowIndex", &self.row);
        object.field("columnIndex", &self.col);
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
