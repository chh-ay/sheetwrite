use std::collections::BTreeMap;
use std::rc::Rc;

use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};

use super::{FormulaFollow, KeptCells, KeptContent, KeptPiece, WrittenAs};
use crate::cells::cell_block::builder::{BlockParts, CellBlockBuilder, CellSource, NewFormula};
use crate::cells::cell_block::{BlockCell, BlockSize, CellBlock, CellOffset};
use crate::document::ids::SheetId;

fn at(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn sheet(id: &str) -> SheetId {
    SheetId::new(id).unwrap()
}

/// Each cell holds its own number: the row times 100, and the column.
fn numbered(rows: u32, columns: u32) -> CellBlock {
    let size = BlockSize::new(rows, columns).unwrap();
    let mut block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    for row in 0..rows {
        for column in 0..columns {
            let number = CellSource::Number(f64::from(row * 100 + column));
            let offset = CellOffset { row, column };
            block.set_content(offset, number).unwrap();
        }
    }
    block.finish()
}

fn with_formula() -> CellBlock {
    let size = BlockSize::new(1, 1).unwrap();
    let mut block = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let text = block.add_text("A1*2").unwrap();
    let formula = block.add_formula(NewFormula {
        text,
        held_spill: None,
        saved: None,
    });
    let first = CellOffset { row: 0, column: 0 };
    block
        .set_content(first, CellSource::Formula(formula.unwrap()))
        .unwrap();
    block.finish()
}

fn offsets(piece: KeptPiece) -> impl Iterator<Item = (CellPos, CellOffset)> {
    let (rows, columns) = (piece.area.lines(Axis::Row), piece.area.lines(Axis::Column));
    let from = piece.area.first();
    (rows.first()..=rows.last()).flat_map(move |row| {
        (columns.first()..=columns.last()).map(move |column| {
            let offset = CellOffset {
                row: piece.offset.row + row - from.row.index(),
                column: piece.offset.column + column - from.col.index(),
            };
            (at(row, column), offset)
        })
    })
}

/// The number that each place gets.
fn written(kept: &KeptCells) -> BTreeMap<CellPos, u32> {
    let KeptContent::Block(block) = kept.content() else {
        panic!("the test keeps blocks");
    };
    let content = block.content().unwrap();
    let mut written = BTreeMap::new();

    for &piece in kept.pieces() {
        for (place, offset) in offsets(piece) {
            let Some(BlockCell::Number(number)) = content.cell(offset) else {
                panic!("{offset:?} is outside of the block");
            };
            let cell = (0..1_000).find(|&cell| f64::from(cell) == number).unwrap();
            assert_eq!(
                written.insert(place, cell),
                None,
                "{place:?} is written twice"
            );
        }
    }
    written
}

struct Random(u32);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % limit
    }

    fn edit(&mut self) -> LineShift {
        let axis = if self.below(2) == 0 {
            Axis::Row
        } else {
            Axis::Column
        };
        let lines = Lines::new(axis, self.below(9), 1 + self.below(3)).unwrap();
        match self.below(3) {
            0 => LineShift::Insert(lines),
            1 => LineShift::Remove(lines),
            _ => LineShift::Move(LineMove::new(lines, self.below(9)).unwrap()),
        }
    }

    fn area(&mut self) -> Area {
        let mut corner = || at(self.below(9), self.below(9));
        Area::new(corner(), corner())
    }
}

/// Follows each cell on its own, and forgets those that others deleted or took.
#[test]
fn what_is_left_is_each_cell_at_its_own_place() {
    let data = sheet("data");
    let name = Rc::from("Data");
    let mut random = Random(0x9E37_79B9);

    for story in 0..3_000 {
        let area = Area::new(at(2, 2), at(6, 5));
        let mut kept = if story % 2 == 0 {
            KeptCells::of_range(data.clone(), area, numbered(5, 4)).unwrap()
        } else {
            let places: Vec<_> = (0..7).map(|row| at(row * 2, row)).collect();
            KeptCells::of_single_cells(data.clone(), &places, numbered(7, 1)).unwrap()
        };
        let mut expected = written(&kept);

        for _ in 0..5 {
            if random.below(3) == 0 {
                let holes = [random.area(), random.area()];
                kept = kept.without(&data, &holes);
                expected.retain(|&place, _| !holes.iter().any(|hole| hole.contains(place)));
                continue;
            }

            let edit = random.edit();
            kept.follow_lines(&data, &name, edit);
            expected = expected
                .into_iter()
                .filter_map(|(place, cell)| Some((after(edit, place)?, cell)))
                .collect();
        }

        assert_eq!(written(&kept), expected);
        assert_eq!(kept.cell_count(), u64::try_from(expected.len()).unwrap());
    }
}

fn after(edit: LineShift, place: CellPos) -> Option<CellPos> {
    Some(match edit.axis() {
        Axis::Row => at(edit.carry_line(place.row.index())?, place.col.index()),
        Axis::Column => at(place.row.index(), edit.carry_line(place.col.index())?),
    })
}

#[test]
fn edits_on_another_sheet_leave_the_cells_but_not_the_formulas() {
    let (data, other) = (sheet("data"), sheet("other"));
    let area = Area::new(at(3, 0), at(3, 0));
    let insert = LineShift::Insert(Lines::new(Axis::Row, 0, 2).unwrap());
    let other_name = Rc::from("Other");

    let mut formula = KeptCells::of_range(data.clone(), area, with_formula()).unwrap();
    formula.follow_lines(&other, &other_name, insert);
    assert_eq!(formula.pieces()[0].area, area);
    assert_eq!(formula.follows().len(), 1);
    assert_eq!(formula.without(&other, &[area]).cell_count(), 1);

    let mut number = KeptCells::of_range(data, area, numbered(1, 1)).unwrap();
    number.follow_lines(&other, &other_name, insert);
    assert_eq!(number.follows(), []);
}

/// A formula is read once for all edits of a sheet, however many there are.
#[test]
fn edits_of_one_sheet_join_until_a_sheet_gets_a_new_name() {
    let (data, other) = (sheet("data"), sheet("other"));
    let (data_name, other_name) = (Rc::from("Data"), Rc::from("Other"));
    let insert = LineShift::Insert(Lines::new(Axis::Row, 0, 1).unwrap());
    let area = Area::new(at(0, 0), at(0, 0));
    let mut kept = KeptCells::of_range(data.clone(), area, with_formula()).unwrap();

    for _ in 0..3 {
        kept.follow_lines(&data, &data_name, insert);
        kept.follow_lines(&other, &other_name, insert);
    }
    let new_name = Rc::from("Sales");
    kept.follow_new_name(&data_name, &new_name);
    kept.follow_lines(&data, &new_name, insert);

    let lengths: Vec<_> = kept
        .follows()
        .iter()
        .map(|follow| match follow {
            FormulaFollow::Lines { edits, .. } => edits.len(),
            FormulaFollow::Renamed { .. } => 0,
        })
        .collect();
    assert_eq!(lengths, [3, 3, 0, 1]);
}

#[test]
fn a_block_of_another_size_is_refused() {
    let data = sheet("data");
    let area = Area::new(at(0, 0), at(1, 1));

    assert!(KeptCells::of_range(data.clone(), area, numbered(2, 3)).is_none());
    assert!(KeptCells::of_single_cells(data.clone(), &[at(0, 0)], numbered(2, 1)).is_none());

    let whole = KeptCells::of_range(data, area, numbered(2, 2)).unwrap();
    assert_eq!(whole.written_as(), WrittenAs::Range);
    // A kind takes one byte and a number eight.
    assert_eq!(whole.byte_length(), 4 * 9);
}
