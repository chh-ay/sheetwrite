//! Blocks as the engine captures them, for the tests of the comparison.

use sheetwrite_document::cells::BlockParts;
use sheetwrite_document::cells::BlockSize;
use sheetwrite_document::cells::CellBlock;
use sheetwrite_document::cells::CellBlockBuilder;
use sheetwrite_document::cells::CellOffset;
use sheetwrite_document::cells::CellSource;
use sheetwrite_document::cells::NewFormula;

#[derive(Clone, Copy)]
pub(crate) enum Input {
    Empty,
    NotLoaded,
    Number(f64),
    Text(&'static str),
    Formula(&'static str),
}

/// `cells` go row by row.
pub(crate) fn block(row_count: u32, column_count: u32, cells: &[Input]) -> CellBlock {
    let size = BlockSize::new(row_count, column_count).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();

    for (position, &cell) in (0..).zip(cells) {
        let source = match cell {
            Input::Empty => CellSource::Blank,
            Input::NotLoaded => CellSource::NotLoaded,
            Input::Number(number) => CellSource::Number(number),
            Input::Text(text) => CellSource::Text(builder.add_text(text).unwrap()),
            Input::Formula(formula) => {
                let text = builder.add_text(formula).unwrap();
                let added = builder.add_formula(NewFormula {
                    text,
                    held_spill: None,
                    saved: None,
                });
                CellSource::Formula(added.unwrap())
            }
        };
        let offset = CellOffset {
            row: u32::div_euclid(position, column_count),
            column: position % column_count,
        };
        builder.set_content(offset, source).unwrap();
    }

    builder.finish()
}
