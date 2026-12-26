use std::rc::Rc;

use sheetwrite_base::{Area, Axis, CellPos, Col, LineMove, LineShift, Lines, Row};
use sheetwrite_document::address::SheetArea;
use sheetwrite_document::cells::{
    BlockParts, BlockSize, CellBlock, CellBlockBuilder, CellOffset, CellSource, NewFormula,
};
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::{Change, KeptCells, MadeBy};
use sheetwrite_document::style::StyleRuns;

use crate::store::CellStore;

const ROWS: u32 = 9;
const COLUMNS: u32 = 5;

/// Repeats for the same seed.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 33).unwrap() % end
    }
}

fn size(number: u32) -> usize {
    usize::try_from(number).unwrap()
}

fn at(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn data() -> SheetId {
    SheetId::new("s1").unwrap()
}

fn new_store() -> CellStore {
    let mut store = CellStore::new();
    for (id, name) in [("s1", "Data"), ("s2", "Other")] {
        let sheet = store.add_sheet(size(COLUMNS), size(ROWS));
        store.set_sheet_name(sheet, id, name);
    }
    store
}

/// The contents and styles of all cells, and the results of the formulas.
fn seen(store: &CellStore) -> Vec<String> {
    let mut seen = Vec::new();
    for row in 0..store.row_count(0) {
        for column in 0..size(COLUMNS) {
            let cell = store.get_cell(0, row, column);
            seen.push(format!(
                "{row},{column}: {:?} {} {} {:?} style {}",
                store.formula_source(0, row, column),
                cell.kind(),
                cell.num(),
                cell.string(),
                cell.style()
            ));
        }
    }
    seen
}

fn random_source(random: &mut Random, block: &mut CellBlockBuilder) -> CellSource {
    let mut formula = |text: &str| {
        let text_id = block.add_text(text).unwrap();
        let new = NewFormula {
            text: text_id,
            held_spill: None,
            saved: None,
        };
        CellSource::Formula(block.add_formula(new).unwrap())
    };

    match random.below(9) {
        0 => CellSource::Blank,
        1 => CellSource::Bool(true),
        2 => formula("=A3*2"),
        3 => formula("=SUM(B2:B6)"),
        4 => formula("=Data!C4+$A$1"),
        5 => formula("=Other!A2"),
        6 => CellSource::Text(block.add_text("a").unwrap()),
        _ => CellSource::Number(f64::from(random.below(100))),
    }
}

/// Contents, styles or both, or a clear.
fn random_change(random: &mut Random) -> Change {
    let first = (random.below(ROWS), random.below(COLUMNS));
    let rows = 1 + random.below(ROWS - first.0);
    let columns = 1 + random.below(COLUMNS - first.1);
    let last = at(first.0 + rows - 1, first.1 + columns - 1);
    let area = Area::new(at(first.0, first.1), last);
    let parts = match random.below(5) {
        0 => BlockParts::Content,
        1 => BlockParts::Styles,
        2 => BlockParts::ContentAndStyles,
        3 => {
            // Neighbours often share a style, and some cells keep theirs.
            let styles =
                (0..rows * columns).map(|_| Some(random.below(3)).filter(|&style| style > 0));
            let runs = StyleRuns::new(area, styles.collect::<Vec<_>>());
            return Change::Styles {
                sheet: data(),
                styles: runs.unwrap(),
            };
        }
        _ => {
            return Change::ClearCells(SheetArea {
                sheet_id: data(),
                area,
            });
        }
    };

    Change::Cells {
        sheet: data(),
        first: at(first.0, first.1),
        block: Box::new(random_block(random, (rows, columns), parts)),
    }
}

fn random_block(random: &mut Random, (rows, columns): (u32, u32), parts: BlockParts) -> CellBlock {
    let mut block = CellBlockBuilder::new(BlockSize::new(rows, columns).unwrap(), parts).unwrap();
    for row in 0..rows {
        for column in 0..columns {
            let offset = CellOffset { row, column };
            if parts != BlockParts::Styles {
                let source = random_source(random, &mut block);
                block.set_content(offset, source).unwrap();
            }
            if parts != BlockParts::Content {
                block.set_style(offset, random.below(4)).unwrap();
            }
        }
    }
    block.finish()
}

fn random_edit(random: &mut Random) -> LineShift {
    let first = random.below(ROWS - 3);
    let lines = Lines::new(Axis::Row, first, 1 + random.below(3)).unwrap();
    match random.below(3) {
        0 => LineShift::Insert(lines),
        1 => LineShift::Remove(lines),
        _ => LineShift::Move(LineMove::new(lines, random.below(ROWS - 3)).unwrap()),
    }
}

fn edit_rows(store: &mut CellStore, edit: LineShift) {
    store.begin_mutation();
    match edit {
        LineShift::Insert(lines) => {
            store.add_rows(0, size(lines.first()), size(lines.count()));
        }
        LineShift::Remove(lines) => {
            store.remove_rows(0, size(lines.first()), size(lines.count()));
        }
        LineShift::Move(moved) => {
            let from = moved.from();
            let (first, to) = (size(from.first()), size(moved.landing().first()));
            store.move_rows(0, first, size(from.count()), to, MadeBy::Peer);
        }
    }

    // The rows must stay enough for every edit that follows.
    let row_count = store.row_count(0).max(size(ROWS));
    assert!(store.resize_rows(0, row_count));
    store.commit_sources();
}

fn send(store: &mut CellStore, kept: &[KeptCells]) {
    let mut changes = Vec::new();
    for cells in kept {
        for &piece in cells.pieces() {
            let block = store.cells_to_send(cells, piece).unwrap().unwrap();
            assert!(block.content().is_some() && block.styles().is_some());
            changes.push(Change::Cells {
                sheet: cells.sheet().clone(),
                first: piece.area.first(),
                block: Box::new(block),
            });
        }
    }
    store.make_confirmed(&changes).unwrap();
}

/// My edit, someone else's rows, and my undo must leave what their edits alone
/// leave.
#[test]
fn an_undo_after_someone_elses_rows_leaves_only_their_edits() {
    let mut random = Random(7);
    let name = Rc::from("Data");

    for story in 0..1_500 {
        let (mut mine, mut theirs) = (new_store(), new_store());
        for _ in 0..3 {
            let start = random_change(&mut random);
            mine.make_confirmed(std::slice::from_ref(&start)).unwrap();
            theirs.make_confirmed(&[start]).unwrap();
        }

        let my_edit = random_change(&mut random);
        let undo = mine.make_confirmed(&[my_edit]).unwrap().undo;
        let mut kept = KeptCells::of_undo(undo).unwrap();

        for _ in 0..random.below(4) {
            let edit = random_edit(&mut random);
            edit_rows(&mut mine, edit);
            edit_rows(&mut theirs, edit);
            for cells in &mut kept {
                cells.follow_lines(&data(), &name, edit);
            }
        }

        send(&mut mine, &kept);
        assert_eq!(seen(&mine), seen(&theirs), "story {story}");
    }
}

#[test]
fn a_formula_follows_the_new_name_of_a_sheet() {
    let mut store = new_store();
    let size_of_one = BlockSize::new(1, 1).unwrap();
    let mut block = CellBlockBuilder::new(size_of_one, BlockParts::Content).unwrap();
    let text = block.add_text("=Other!A2+Data!A1").unwrap();
    let formula = block.add_formula(NewFormula {
        text,
        held_spill: None,
        saved: None,
    });
    let first = CellOffset { row: 0, column: 0 };
    block
        .set_content(first, CellSource::Formula(formula.unwrap()))
        .unwrap();
    let area = Area::new(at(4, 1), at(4, 1));
    let mut kept = KeptCells::of_range(data(), area, block.finish()).unwrap();

    let insert = |first| LineShift::Insert(Lines::new(Axis::Row, first, 2).unwrap());
    let (old_name, new_name) = (Rc::from("Other"), Rc::from("My sheet"));
    let other = SheetId::new("s2").unwrap();
    kept.follow_lines(&other, &old_name, insert(0));
    kept.follow_new_name(&old_name, &new_name);
    kept.follow_lines(&other, &new_name, insert(1));

    store.rename_sheet(1, "s2", "My sheet");
    send(&mut store, &[kept]);

    assert_eq!(
        store.formula_source(0, 4, 1).as_deref(),
        Some("='My sheet'!A6+Data!A1")
    );
}

#[test]
fn a_sheet_that_is_gone_takes_nothing() {
    let store = new_store();
    let gone = SheetId::new("gone").unwrap();
    let block = random_block(&mut Random(1), (1, 1), BlockParts::Content);
    let kept = KeptCells::of_range(gone, Area::new(at(0, 0), at(0, 0)), block).unwrap();

    assert!(store.cells_to_send(&kept, kept.pieces()[0]).is_none());
}
