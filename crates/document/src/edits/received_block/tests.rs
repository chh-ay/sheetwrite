use super::ReceivedBlock;
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::{BlockSize, CellOffset};
use crate::scalar_value::CellText;

/// The bytes of a block of 2 × 3 cells, blank but for the last one.
fn with_last_cell(source: impl FnOnce(&mut CellBlockBuilder) -> CellSource) -> Vec<u8> {
    let size = BlockSize::new(2, 3).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let cell = source(&mut builder);
    builder
        .set_content(CellOffset { row: 1, column: 2 }, cell)
        .unwrap();
    builder.finish().to_bytes()
}

fn formula(
    builder: &mut CellBlockBuilder,
    text: &str,
    held_spill: Option<BlockSize>,
    saved: Option<CellSource>,
) -> CellSource {
    let new = NewFormula {
        text: builder.add_text(text).unwrap(),
        held_spill,
        saved,
    };
    CellSource::Formula(builder.add_formula(new).unwrap())
}

#[test]
fn a_block_from_outside_holds_only_what_a_person_could_write() {
    let too_long = "x".repeat(CellText::UNITS_MAX + 1);
    let refused = [
        with_last_cell(|_| CellSource::NotLoaded),
        with_last_cell(|block| CellSource::Text(block.add_text(&too_long).unwrap())),
        with_last_cell(|block| formula(block, "A1", None, None)),
        with_last_cell(|block| formula(block, "=A1", None, Some(CellSource::Number(1.0)))),
        with_last_cell(|block| formula(block, "=A1", BlockSize::new(2, 2), None)),
    ];
    for bytes in refused {
        let reason = ReceivedBlock::read(&bytes).unwrap_err();
        assert!(reason.contains("row 2 and column 3"), "{reason}");
    }

    let typed = with_last_cell(|block| formula(block, "=A1", None, None));
    assert!(ReceivedBlock::read(&typed).is_ok());
}

#[test]
fn an_infinite_number_is_refused() {
    let mut bytes = with_last_cell(|_| CellSource::Number(1.5));
    let number = 1.5_f64.to_le_bytes();
    let place = bytes.windows(8).position(|part| part == number).unwrap();
    bytes[place..place + 8].copy_from_slice(&f64::INFINITY.to_le_bytes());

    assert!(ReceivedBlock::read(&bytes).is_err());
}
