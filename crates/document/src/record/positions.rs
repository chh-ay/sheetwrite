//! Cells and areas are text, `B2` and `B2:C5`, in the one spelling that
//! [`write_area`] gives them. An address with its sheet reads as people write it.

use sheetwrite_base::a1_notation::{read_written_area, write_area};
use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{write_string, Input, Record};
use crate::address::A1Reference;

const FIRST_CELL: CellPos = match (Row::new(0), Col::new(0)) {
    (Some(row), Some(column)) => CellPos { row, col: column },
    _ => unreachable!(),
};

impl Record for CellPos {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let area = Area::read(input);
        let cell = area.first();
        input.checked((cell == area.last()).then_some(cell), || FIRST_CELL)
    }

    fn write(&self, out: &mut String) {
        Area::new(*self, *self).write(out);
    }
}

impl Record for Area {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(read_written_area(&text), || {
            Self::new(FIRST_CELL, FIRST_CELL)
        })
    }

    fn write(&self, out: &mut String) {
        out.push('"');
        write_area(*self, out);
        out.push('"');
    }
}

impl Record for A1Reference {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::read(&text).ok(), || {
            Self::new(None, Area::new(FIRST_CELL, FIRST_CELL))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, &self.to_string());
    }
}
