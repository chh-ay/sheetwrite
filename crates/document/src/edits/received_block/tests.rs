use super::{BlockRefusal, ReceivedBlock};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::bytes::ReadError;
use crate::cell_block::{BlockSize, CellBlock, CellOffset};
use crate::scalar_value::CellText;

const LAST: CellOffset = CellOffset { row: 1, column: 2 };

fn with_last_cell(source: impl FnOnce(&mut CellBlockBuilder) -> CellSource) -> CellBlock {
    let size = BlockSize::new(2, 3).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let cell = source(&mut builder);
    builder.set_content(LAST, cell).unwrap();
    builder.set_style(LAST, 1).unwrap();
    builder.finish()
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
    for block in refused {
        let refusal = ReceivedBlock::read(&block.to_bytes(), 6).unwrap_err();
        assert!(
            matches!(refusal, BlockRefusal::Cell { at: LAST, .. }),
            "{refusal:?}"
        );
    }

    let typed = with_last_cell(|block| formula(block, "=A1", None, None));
    assert!(ReceivedBlock::read(&typed.to_bytes(), 6).is_ok());
}

#[test]
fn an_infinite_number_is_refused_with_its_cell() {
    let mut bytes = with_last_cell(|_| CellSource::Number(1.5)).to_bytes();
    let number = 1.5_f64.to_le_bytes();
    let place = bytes.windows(8).position(|part| part == number).unwrap();
    bytes[place..place + 8].copy_from_slice(&f64::INFINITY.to_le_bytes());

    assert_eq!(
        ReceivedBlock::read(&bytes, 6).unwrap_err(),
        BlockRefusal::Unreadable(ReadError::InvalidCell(LAST))
    );
}

#[test]
fn its_styles_become_those_of_the_workbook() {
    let bytes = with_last_cell(|_| CellSource::Bool(true)).to_bytes();
    let received = ReceivedBlock::read(&bytes, 6).unwrap();

    let block = received.clone().into_block(&[40, 50]).unwrap();
    let styles: Vec<u32> = block
        .styles()
        .unwrap()
        .columns()
        .flatten()
        .copied()
        .collect();
    assert_eq!(styles, [40, 40, 40, 40, 40, 50]);

    let refusal = received.into_block(&[40]).unwrap_err();
    assert!(
        matches!(refusal, BlockRefusal::Cell { at: LAST, .. }),
        "{refusal:?}"
    );
}
