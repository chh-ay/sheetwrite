use super::{blocks_from_bytes, blocks_within};
use crate::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cell_block::{BlockSize, CellOffset};
use crate::problem::{Problem, ProblemCode};
use crate::scalar_value::CellText;

fn refusal(blocks: impl IntoIterator<Item = Vec<u8>>) -> Problem {
    blocks_from_bytes(blocks).unwrap_err().remove(0)
}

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
        with_last_cell(|block| {
            let cell = formula(block, "=A1", None, None);
            if let CellSource::Formula(entered) = cell {
                block.set_array_area(entered, BlockSize::ONE_CELL).unwrap();
            }
            cell
        }),
    ];
    for bytes in refused {
        let message = refusal([bytes]).message;
        assert!(message.contains("row 2 and column 3"), "{message}");
    }

    let typed = with_last_cell(|block| formula(block, "=A1", None, None));
    assert!(blocks_from_bytes([typed]).is_ok());
}

/// Such a formula would vanish without a word.
#[test]
fn each_formula_belongs_to_exactly_one_cell() {
    let without_cell = with_last_cell(|block| {
        formula(block, "=A1", None, None);
        formula(block, "=A2", None, None)
    });
    let shared = {
        let size = BlockSize::new(2, 1).unwrap();
        let mut builder = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
        let cell = formula(&mut builder, "=A1", None, None);
        for row in 0..2 {
            let at = CellOffset { row, column: 0 };
            builder.set_content(at, cell).unwrap();
        }
        builder.finish().to_bytes()
    };

    for bytes in [without_cell, shared] {
        assert_eq!(refusal([bytes]).code, ProblemCode::InvalidEdit);
    }
}

#[test]
fn all_blocks_of_a_call_share_one_limit() {
    let six_cells = || with_last_cell(|_| CellSource::Blank);
    assert!(blocks_within(12, [six_cells(), six_cells()]).is_ok());

    let refused = blocks_within(12, [six_cells(), six_cells(), six_cells()]);
    let problem = refused.unwrap_err().remove(0);
    assert_eq!(problem.code, ProblemCode::TooManyCells);
    assert!(problem.message.contains("block 2"), "{}", problem.message);

    let mut huge = six_cells();
    huge[8..12].copy_from_slice(&1_048_576_u32.to_le_bytes());
    huge[12..16].copy_from_slice(&100_u32.to_le_bytes());
    assert_eq!(refusal([huge]).code, ProblemCode::TooManyCells);
}

#[test]
fn an_infinite_number_is_refused() {
    let mut bytes = with_last_cell(|_| CellSource::Number(1.5));
    let number = 1.5_f64.to_le_bytes();
    let place = bytes.windows(8).position(|part| part == number).unwrap();
    bytes[place..place + 8].copy_from_slice(&f64::INFINITY.to_le_bytes());

    assert_eq!(refusal([bytes]).code, ProblemCode::InvalidEdit);
}
