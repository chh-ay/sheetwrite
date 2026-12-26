//! Cells, areas and columns are text, `B2`, `B2:C5` and `B`, in the one
//! spelling that [`write_area`] gives them. An address with its sheet reads as
//! people write it.

use sheetwrite_base::place::a1_notation::read_written_area;
use sheetwrite_base::place::a1_notation::write_area;
use sheetwrite_base::place::a1_notation::write_column_letters;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Row;

use super::{write_string, Input, Record};
use crate::address::A1Reference;

const FIRST_CELL: CellPos = match (Row::new(0), Col::new(0)) {
    (Some(row), Some(column)) => CellPos { row, col: column },
    _ => unreachable!(),
};

impl Record for Col {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        let first_cell = read_written_area(&format!("{text}1")).map(Area::first);

        // `B1` would pass as `B11`, so the letters have to be the whole text.
        let column = first_cell.map(|cell| cell.col).filter(|column| {
            let mut written = String::new();
            write_column_letters(column.index(), &mut written);
            written == text
        });
        input.checked(column, || FIRST_CELL.col)
    }

    fn write(&self, out: &mut String) {
        out.push('"');
        write_column_letters(self.index(), out);
        out.push('"');
    }
}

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
        Self::read(&text).unwrap_or_else(|error| {
            input.refuse_address(error);
            Self::new(None, Area::new(FIRST_CELL, FIRST_CELL))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, &self.to_string());
    }
}
