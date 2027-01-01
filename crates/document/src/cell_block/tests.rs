use sheetwrite_base::CellError;

use super::builder::{BlockError, BlockParts, CellBlockBuilder, CellSource, NewFormula};
use super::texts::Texts;
use super::{BlockCell, BlockKind, BlockSize, CellOffset, Content, FormulaCell, Stored};

fn size(rows: u32, columns: u32) -> BlockSize {
    BlockSize::new(rows, columns).expect("a size with cells")
}

fn at(row: u32, column: u32) -> CellOffset {
    CellOffset { row, column }
}

#[test]
fn a_block_keeps_each_cell_at_its_place() {
    let mut builder = CellBlockBuilder::new(size(2, 3), BlockParts::ContentAndStyles).unwrap();
    let text = builder.add_text("Zoë").unwrap();
    builder
        .set_content(at(1, 0), CellSource::Text(text))
        .unwrap();
    builder
        .set_content(at(0, 2), CellSource::Number(2.5))
        .unwrap();
    builder.set_style(at(1, 2), 7).unwrap();
    let block = builder.finish();
    let content = block.content().unwrap();
    let styles = block.styles().unwrap();

    assert!(matches!(
        content.cell(at(1, 0)),
        Some(BlockCell::Text("Zoë"))
    ));
    assert!(matches!(content.cell(at(0, 2)), Some(BlockCell::Number(number)) if number == 2.5));
    assert!(matches!(content.cell(at(0, 1)), Some(BlockCell::Blank)));
    assert_eq!(styles.style(at(1, 2)), Some(7));
    assert_eq!(styles.style(at(0, 2)), Some(0));
    assert!(content.cell(at(2, 0)).is_none());
    assert!(content.cell(at(0, 3)).is_none());

    let column_lengths: Vec<_> = content.columns().map(Iterator::count).collect();
    assert_eq!(column_lengths, [2, 2, 2]);
    let expected = [
        BlockCell::Blank,
        BlockCell::Text("Zoë"),
        BlockCell::Blank,
        BlockCell::Blank,
        BlockCell::Number(2.5),
        BlockCell::Blank,
    ];

    let mut pairs = content.columns().flatten().zip(&expected);
    assert!(pairs.all(|(cell, expected_cell)| cell.same_source(expected_cell)));
    let styles_by_column: Vec<_> = styles.columns().collect();
    assert_eq!(styles_by_column, [[0, 0], [0, 0], [0, 7]]);
}

#[test]
fn a_part_left_out_reads_as_missing_and_not_as_blank() {
    let mut builder = CellBlockBuilder::new(size(1, 1), BlockParts::Styles).unwrap();
    assert_eq!(
        builder.set_content(at(0, 0), CellSource::Blank),
        Err(BlockError::PartNotHeld)
    );

    assert_eq!(builder.add_text("Zoë"), Err(BlockError::PartNotHeld));
    assert!(builder.finish().content().is_none());

    let mut builder = CellBlockBuilder::new(size(1, 1), BlockParts::Content).unwrap();
    assert_eq!(builder.set_style(at(0, 0), 1), Err(BlockError::PartNotHeld));
    assert!(builder.finish().styles().is_none());
}

#[test]
fn a_builder_refuses_what_no_cell_holds() {
    let mut other = CellBlockBuilder::new(size(1, 1), BlockParts::Content).unwrap();
    let foreign_text = other.add_text("elsewhere").unwrap();
    let foreign_formula = other
        .add_formula(NewFormula {
            text: foreign_text,
            held_spill: None,
            saved: None,
        })
        .unwrap();

    let mut builder = CellBlockBuilder::new(size(1, 1), BlockParts::Content).unwrap();
    for source in [
        CellSource::Number(f64::INFINITY),
        CellSource::Number(f64::NAN),
        CellSource::Error(CellError::Circular),
        CellSource::Text(foreign_text),
        CellSource::Formula(foreign_formula),
    ] {
        assert_eq!(
            builder.set_content(at(0, 0), source),
            Err(BlockError::InvalidContent),
            "{source:?}"
        );
    }

    assert_eq!(
        builder.set_content(at(1, 0), CellSource::Blank),
        Err(BlockError::OutsideBlock)
    );

    let text = builder.add_text("=A1").unwrap();
    let formula = builder
        .add_formula(NewFormula {
            text,
            held_spill: None,
            saved: None,
        })
        .unwrap();
    for saved in [CellSource::Formula(formula), CellSource::NotLoaded] {
        let nested = builder.add_formula(NewFormula {
            text,
            held_spill: None,
            saved: Some(saved),
        });

        assert_eq!(nested, Err(BlockError::InvalidContent), "{saved:?}");
    }
}

/// A new kind needs a limit there and an arm here.
#[test]
fn the_check_of_a_whole_block_agrees_with_decoding_each_cell() {
    let formula = FormulaCell {
        text: 0,
        array_area: None,
        held_spill: None,
        saved: None,
    };

    let mut content = Content {
        kinds: Vec::new(),
        payloads: Vec::new(),
        texts: Texts::from_joined("ab", vec![1, 1]).unwrap(),
        formulas: vec![formula; 3],
        filled: std::collections::BTreeMap::new(),
    };

    let numbers = [0.0, -0.0, 1.5, f64::MAX, f64::MIN, f64::MIN_POSITIVE]
        .into_iter()
        .chain([f64::INFINITY, f64::NEG_INFINITY, f64::NAN, -f64::NAN])
        .map(f64::to_bits);
    let payloads: Vec<u64> = (0..15)
        .chain([u64::from(u32::MAX), 1 << 32, u64::MAX])
        .chain(numbers)
        .collect();

    let mut valid_count = 0;
    for kind in (0..=u8::MAX).filter_map(BlockKind::from_byte) {
        for &payload in &payloads {
            content.kinds = vec![BlockKind::BLANK, kind];
            content.payloads = vec![0, payload];
            let is_valid = content.decode(Stored { kind, payload }).is_some();
            valid_count += u32::from(is_valid);
            assert_eq!(
                content.can_decode_every_cell(),
                is_valid,
                "{kind:?} {payload:x}"
            );
        }
    }

    assert!(valid_count > 30, "{valid_count}");
}

#[test]
fn a_block_above_the_cell_limit_is_refused() {
    assert_eq!(size(1 << 16, 1 << 16).cell_count(), None);
    assert!(matches!(
        CellBlockBuilder::new(size(1 << 16, 1 << 16), BlockParts::Content),
        Err(BlockError::TooLarge)
    ));
}

#[test]
fn sources_compare_by_what_was_entered() {
    assert!(!BlockCell::Number(0.0).same_source(&BlockCell::Number(-0.0)));
    assert!(!BlockCell::NotLoaded.same_source(&BlockCell::Blank));
    assert!(!BlockCell::Text("1").same_source(&BlockCell::Number(1.0)));
    assert!(!BlockCell::Text("TRUE").same_source(&BlockCell::Bool(true)));

    let formula = |held_spill, saved| {
        let mut builder = CellBlockBuilder::new(size(1, 1), BlockParts::Content).unwrap();
        let text = builder.add_text("=SORT(A1:A3)").unwrap();
        let formula = builder
            .add_formula(NewFormula {
                text,
                held_spill,
                saved,
            })
            .unwrap();
        builder
            .set_content(at(0, 0), CellSource::Formula(formula))
            .unwrap();
        builder.finish()
    };

    let plain = formula(None, None);
    let spilled = formula(Some(size(3, 1)), Some(CellSource::Number(4.0)));
    let plain_cell = plain.content().unwrap().cell(at(0, 0)).unwrap();
    let spilled_cell = spilled.content().unwrap().cell(at(0, 0)).unwrap();
    assert!(plain_cell.same_source(&spilled_cell));
    assert!(!plain_cell.same_source(&BlockCell::Text("=SORT(A1:A3)")));
}
