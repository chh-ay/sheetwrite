use sheetwrite_base::CellError;

use super::*;
use crate::cell_block::builder::{
    BlockError, BlockParts, CellBlockBuilder, CellSource, FormulaId, NewFormula,
};
use crate::cell_block::{BlockCell, CellOffset};

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: u32) -> u32 {
        u32::try_from(self.next() % u64::from(limit)).unwrap()
    }
}

const TEXTS: [&str; 5] = [
    "",
    "Zoë",
    "=A1",
    "日本語",
    "long enough to span a run of bytes",
];

fn random_value(random: &mut Random, builder: &mut CellBlockBuilder) -> CellSource {
    match random.below(6) {
        0 => CellSource::Number(f64::from(random.below(1000))),
        1 => CellSource::Number(-0.1 * f64::from(random.below(1000))),
        2 => CellSource::Bool(random.below(2) == 1),
        3 => CellSource::Error(CellError::from_stored(u64::from(random.below(11))).unwrap()),
        4 => CellSource::Blank,
        _ => {
            let text = TEXTS[usize_from_u32(random.below(5))];
            CellSource::Text(builder.add_text(text).unwrap())
        }
    }
}

fn random_source(random: &mut Random, builder: &mut CellBlockBuilder) -> CellSource {
    match random.below(8) {
        0 => CellSource::NotLoaded,
        1 | 2 => {
            let text = builder
                .add_text(&format!("=B{}*2", random.below(99)))
                .unwrap();
            let held_spill = BlockSize::new(random.below(3), random.below(3));
            let saved = (random.below(2) == 1).then(|| random_value(random, builder));
            let formula = builder
                .add_formula(NewFormula {
                    text,
                    held_spill,
                    saved,
                })
                .unwrap();
            let mut area = held_spill;
            if area.is_none() && random.below(2) == 1 {
                area = BlockSize::new(1 + random.below(3), 1 + random.below(3));
                builder.set_array_area(formula, area.unwrap()).unwrap();
            }
            let count = area.and_then(BlockSize::cell_count).unwrap_or(1);
            if count > 1 && saved.is_none() && random.below(2) == 1 {
                let results: Vec<_> = (0..count).map(|_| random_value(random, builder)).collect();
                builder.set_filled_results(formula, &results).unwrap();
            }
            CellSource::Formula(formula)
        }
        _ => random_value(random, builder),
    }
}

fn random_block(random: &mut Random, blanks_in_ten: u32) -> CellBlock {
    let size = BlockSize::new(1 + random.below(40), 1 + random.below(6)).unwrap();
    let parts = [
        BlockParts::Content,
        BlockParts::Styles,
        BlockParts::ContentAndStyles,
    ][usize_from_u32(random.below(3))];
    let mut builder = CellBlockBuilder::new(size, parts).unwrap();
    for at in offsets(size) {
        if random.below(10) < blanks_in_ten {
            continue;
        }

        if parts != BlockParts::Styles {
            let source = random_source(random, &mut builder);
            builder.set_content(at, source).unwrap();
        }

        if parts != BlockParts::Content {
            builder.set_style(at, random.below(4)).unwrap();
        }
    }

    builder.finish()
}

fn offsets(size: BlockSize) -> impl Iterator<Item = CellOffset> {
    (0..size.columns.get())
        .flat_map(move |column| (0..size.rows.get()).map(move |row| CellOffset { row, column }))
}

fn all_a_reader_sees(block: &CellBlock) -> Vec<String> {
    let mut lines = vec![format!("{:?}", block.size())];
    if let Some(content) = block.content() {
        lines.extend(content.columns().flatten().map(shown));
    }

    if let Some(styles) = block.styles() {
        lines.extend(
            styles
                .columns()
                .flatten()
                .map(|style| format!("style {style}")),
        );
    }

    lines
}

fn shown(cell: BlockCell<'_>) -> String {
    match cell {
        BlockCell::Number(number) => format!("number {:x}", number.to_bits()),
        BlockCell::Text(text) => format!("text {text}"),
        BlockCell::Bool(is_true) => format!("bool {is_true}"),
        BlockCell::Error(error) => format!("error {error:?}"),
        BlockCell::Blank => "blank".to_owned(),
        BlockCell::NotLoaded => "not loaded".to_owned(),
        BlockCell::Formula(formula) => format!(
            "formula {} {:?} {:?} {:?} {:?}",
            formula.text(),
            formula.array_area(),
            formula.held_spill(),
            formula.saved().map(shown),
            formula
                .filled_results()
                .map(|all| all.map(shown).collect::<Vec<_>>())
        ),
    }
}

#[test]
fn a_block_reads_back_as_it_was_written() {
    let mut random = Random(1);
    for round in 0..3_000 {
        let blanks = random.below(11);
        let block = random_block(&mut random, blanks);
        let bytes = block.to_bytes();
        let read = CellBlock::from_bytes(&bytes, 1_000).unwrap();
        assert_eq!(
            all_a_reader_sees(&read),
            all_a_reader_sees(&block),
            "round {round}"
        );

        assert_eq!(read.to_bytes(), bytes, "round {round}");
    }
}

#[test]
fn bytes_cut_off_anywhere_are_refused() {
    let mut random = Random(2);
    for _ in 0..40 {
        let bytes = random_block(&mut random, 3).to_bytes();
        for end in 0..bytes.len() {
            assert!(CellBlock::from_bytes(&bytes[..end], 1_000).is_err());
        }
    }
}

#[test]
fn changed_bytes_give_an_error_or_a_valid_block() {
    let mut random = Random(3);
    let mut refused_count = 0;
    let mut accepted_count = 0;
    for _ in 0..60_000 {
        let mut bytes = random_block(&mut random, 5).to_bytes();
        let position = usize::try_from(random.next()).unwrap() % bytes.len();
        bytes[position] ^= 1 << random.below(8);

        let Ok(block) = CellBlock::from_bytes(&bytes, 1_000) else {
            refused_count += 1;
            continue;
        };

        accepted_count += 1;
        let again = CellBlock::from_bytes(&block.to_bytes(), 1_000).unwrap();
        assert_eq!(all_a_reader_sees(&again), all_a_reader_sees(&block));
    }

    assert!(refused_count > 1_000, "{refused_count}");
    assert!(accepted_count > 1_000, "{accepted_count}");
}

#[test]
fn a_huge_block_in_a_few_bytes_is_refused_before_memory_is_reserved() {
    let mut builder =
        CellBlockBuilder::new(BlockSize::new(2, 2).unwrap(), BlockParts::Styles).unwrap();
    builder
        .set_style(CellOffset { row: 0, column: 0 }, 1)
        .unwrap();
    let mut bytes = builder.finish().to_bytes();
    bytes[8..12].copy_from_slice(&(1_u32 << 30).to_le_bytes());

    assert_eq!(read_error(&bytes, 1_000), Some(ReadError::TooLarge));
}

fn read_error(bytes: &[u8], cells_max: u32) -> Option<ReadError> {
    CellBlock::from_bytes(bytes, cells_max).err()
}

#[test]
fn another_version_and_another_format_are_told_apart() {
    let builder =
        CellBlockBuilder::new(BlockSize::new(1, 1).unwrap(), BlockParts::Content).unwrap();
    let bytes = builder.finish().to_bytes();

    let mut newer = bytes.clone();
    newer[4] = 2;
    assert_eq!(read_error(&newer, 1), Some(ReadError::OtherVersion(2)));

    let mut foreign = bytes;
    foreign[0] = b'X';
    assert_eq!(read_error(&foreign, 1), Some(ReadError::OtherFormat));
    assert_eq!(read_error(&[], 1), Some(ReadError::OtherFormat));
}

/// Peers and files read these numbers. Raise `VERSION` before changing one.
#[test]
fn each_error_has_a_fixed_number_in_the_bytes() {
    let errors = [
        CellError::DivZero,
        CellError::Ref,
        CellError::Num,
        CellError::Value,
        CellError::Name,
        CellError::Na,
        CellError::Spill,
        CellError::Calc,
        CellError::GettingData,
        CellError::Null,
        CellError::Busy,
    ];

    let mut builder =
        CellBlockBuilder::new(BlockSize::new(11, 1).unwrap(), BlockParts::Content).unwrap();
    for (row, error) in (0..).zip(errors) {
        let at = CellOffset { row, column: 0 };
        builder.set_content(at, CellSource::Error(error)).unwrap();
    }

    let bytes = builder.finish().to_bytes();

    // All kinds are 4, so that is one entry behind its header.
    let expected: Vec<u8> = (0..11_u32).flat_map(u32::to_le_bytes).collect();
    assert_eq!(bytes[21], 4);
    assert_eq!(bytes[26..26 + 11 * 4], expected);
}

/// The bytes of a file that is written by hand, so that writer and reader can't change
/// together.
fn example(file: &str) -> Vec<u8> {
    file.lines()
        .flat_map(|line| line.split('#').next().unwrap().split_whitespace())
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

fn add_formula(builder: &mut CellBlockBuilder, text: &str) -> FormulaId {
    let new = NewFormula {
        text: builder.add_text(text).unwrap(),
        held_spill: None,
        saved: None,
    };
    builder.add_formula(new).unwrap()
}

/// A formula entered with Ctrl+Shift+Enter with all its results, a spill with only its own,
/// and a formula without any.
fn block_with_arrays() -> CellBlock {
    let size = BlockSize::new(3, 2).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let array = add_formula(&mut builder, "=A9:A10*2");
    builder
        .set_array_area(array, BlockSize::new(2, 1).unwrap())
        .unwrap();
    let name = CellSource::Text(builder.add_text("Zoë").unwrap());
    builder
        .set_filled_results(array, &[CellSource::Number(3.0), name])
        .unwrap();
    let new = NewFormula {
        text: builder.add_text("=B9:B11").unwrap(),
        held_spill: BlockSize::new(3, 1),
        saved: Some(CellSource::Bool(true)),
    };
    let spill = builder.add_formula(new).unwrap();
    let plain = add_formula(&mut builder, "=A1");
    let text = builder.add_text("hi").unwrap();

    let cells = [
        CellSource::Formula(array),
        CellSource::Blank,
        CellSource::Number(1.5),
        CellSource::Formula(spill),
        CellSource::Text(text),
        CellSource::Formula(plain),
    ];
    for ((at, source), style) in offsets(size).zip(cells).zip([0, 0, 1, 1, 1, 1]) {
        builder.set_content(at, source).unwrap();
        builder.set_style(at, style).unwrap();
    }
    builder.finish()
}

#[test]
fn the_layout_of_arrays_in_version_1_stays() {
    let example = example(include_str!("version-1-arrays.hex"));
    let block = block_with_arrays();

    assert_eq!(block.to_bytes(), example);
    // The array fills two cells, which count beside the six of the block.
    let read = CellBlock::from_bytes(&example, 8).unwrap();
    assert_eq!(all_a_reader_sees(&read), all_a_reader_sees(&block));
    assert_eq!(read_error(&example, 7), Some(ReadError::TooLarge));
}

#[test]
fn a_formula_that_is_written_anew_keeps_its_cell_and_its_results() {
    let mut block = block_with_arrays();
    let before = all_a_reader_sees(&block).join("\n");

    let rename = |_, text: &str| text.contains("A9").then(|| text.replace("A9", "A7"));
    block.respell_formulas(&rename).unwrap();

    let read = CellBlock::from_bytes(&block.to_bytes(), 8).unwrap();
    let after = all_a_reader_sees(&read).join("\n");
    assert_eq!(after, before.replace("=A9:", "=A7:"));
    assert_ne!(after, before);
}

/// Nobody could say whose cells a shared one fills, and one without a cell would vanish.
#[test]
fn each_formula_belongs_to_exactly_one_cell() {
    let size = BlockSize::new(2, 1).unwrap();
    let after = |change: fn(&mut Content)| {
        let mut builder = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
        for at in offsets(size) {
            let formula = add_formula(&mut builder, "=A1");
            builder
                .set_content(at, CellSource::Formula(formula))
                .unwrap();
        }
        let mut block = builder.finish();
        if let BlockData::Content(content) = &mut block.data {
            change(content);
        }
        read_error(&block.to_bytes(), 2)
    };

    assert_eq!(after(|_| ()), None);
    let shared = after(|content| {
        content.payloads[1] = 0;
        content.formulas.truncate(1);
    });
    assert_eq!(shared, Some(ReadError::Damaged));
    let without_cell = after(|content| content.formulas.push(content.formulas[0]));
    assert_eq!(without_cell, Some(ReadError::Damaged));
}

#[test]
fn copied_cells_keep_what_their_formulas_fill() {
    let block = block_with_arrays();
    let places: Vec<_> = offsets(block.size()).collect();

    let copied = block
        .selected(block.size(), &places, &mut |_, text| text.to_owned())
        .unwrap();

    assert_eq!(all_a_reader_sees(&copied), all_a_reader_sees(&block));
    let read = CellBlock::from_bytes(&copied.to_bytes(), 8).unwrap();
    assert_eq!(all_a_reader_sees(&read), all_a_reader_sees(&block));
}

/// One state has one spelling, and an area stands in one place only.
#[test]
fn an_array_that_contradicts_itself_is_refused() {
    let whole = block_with_arrays().to_bytes();
    // Positions in the example file.
    let (area_rows, results_count) = (95, 107);
    let (has_spill, which_results) = (results_count + 8, results_count + 9);
    for (fault, position, byte) in [
        ("an area without rows", area_rows, 0),
        ("more cells than results", area_rows, 3),
        ("an array that says its area again", has_spill, 1),
        ("an unknown number for results", which_results, 3),
        ("a formula that isn't there", results_count + 4, 3),
    ] {
        let mut bytes = whole.clone();
        bytes[position] = byte;
        assert_eq!(
            read_error(&bytes, 1_000),
            Some(ReadError::Damaged),
            "{fault}"
        );
    }

    let mut builder = CellBlockBuilder::new(BlockSize::ONE_CELL, BlockParts::Content).unwrap();
    let formula = add_formula(&mut builder, "=A9*2");
    let one = [CellSource::Number(3.0)];
    let without_area = builder.set_filled_results(formula, &one);
    assert_eq!(without_area, Err(BlockError::InvalidContent));
    builder
        .set_array_area(formula, BlockSize::ONE_CELL)
        .unwrap();
    let only_its_own = builder.set_filled_results(formula, &one);
    assert_eq!(only_its_own, Err(BlockError::InvalidContent));
}

#[test]
fn the_layout_of_version_1_stays() {
    let example = example(include_str!("version-1.hex"));
    let size = BlockSize::new(3, 2).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::ContentAndStyles).unwrap();
    let text = builder.add_text("Zoë").unwrap();
    let new = NewFormula {
        text: builder.add_text("=A1").unwrap(),
        held_spill: None,
        saved: None,
    };
    let formula = builder.add_formula(new).unwrap();
    let cells = [
        CellSource::Number(1.5),
        CellSource::Text(text),
        CellSource::Blank,
        CellSource::Bool(true),
        CellSource::Formula(formula),
        CellSource::Blank,
    ];
    for (at, source) in offsets(size).zip(cells) {
        builder.set_content(at, source).unwrap();
        builder.set_style(at, 7).unwrap();
    }
    let block = builder.finish();

    assert_eq!(block.to_bytes(), example);
    let read = CellBlock::from_bytes(&example, 6).unwrap();
    assert_eq!(all_a_reader_sees(&read), all_a_reader_sees(&block));
}

#[test]
fn a_false_count_of_texts_reserves_nothing() {
    let block = CellBlockBuilder::new(BlockSize::new(1, 1).unwrap(), BlockParts::Content).unwrap();
    let mut bytes = block.finish().to_bytes();
    // The last four bytes: how many texts there are.
    let count_at = bytes.len() - 4;
    for count in [1, u32::MAX] {
        bytes[count_at..].copy_from_slice(&count.to_le_bytes());
        assert_eq!(read_error(&bytes, 1), Some(ReadError::Damaged), "{count}");
    }
}

#[test]
fn a_blank_block_takes_a_few_bytes_whatever_its_size() {
    let size = BlockSize::new(1 << 20, 1).unwrap();
    let block = CellBlockBuilder::new(size, BlockParts::ContentAndStyles)
        .unwrap()
        .finish();
    assert!(block.to_bytes().len() < 64);
}
