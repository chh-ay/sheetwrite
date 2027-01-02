use std::collections::BTreeSet;

use sheetwrite_base::{
    Area, Axis, CellPos, Col, Cut, LineMove, LineShift, Lines, PartShift, Row, Shift,
};

use super::MadeBy;
use super::{AfterMove, MoveRefusal, MovedCells};
use crate::areas::Areas;
use crate::ids::SheetId;
use crate::ids::{ObjectId, ObjectScope};
use crate::link::{Link, LinkTarget};
use crate::merge::{Merge, MergeArea};
use crate::moved_cells::FollowsCells;
use crate::moved_cells::{ColumnEdit, TableAfter, TableCells};
use crate::note::{Note, NoteText};
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::protected_range::ProtectedRange;
use crate::sheet_area::SheetArea;
use crate::short_text::KeptText;
use crate::sorted_rows::RowOrder;
use crate::sorted_rows::SortedRows;

fn cell(name: &str) -> CellPos {
    let (letter, digits) = name.split_at(1);
    let column = u32::from(letter.as_bytes()[0] - b'A');
    CellPos {
        row: Row::new(digits.parse::<u32>().unwrap() - 1).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn area(name: &str) -> Area {
    let (first, last) = name.split_once(':').unwrap_or((name, name));
    Area::new(cell(first), cell(last))
}

fn areas(names: &str) -> Vec<Area> {
    names.split_terminator(',').map(area).collect()
}

fn rows(first: u32, last: u32) -> Lines {
    Lines::between(Axis::Row, first - 1, last - 1).unwrap()
}

fn insert(first: u32, last: u32) -> Shift {
    Shift::Lines(LineShift::Insert(rows(first, last)))
}

fn remove(first: u32, last: u32) -> Shift {
    Shift::Lines(LineShift::Remove(rows(first, last)))
}

/// Excel's Insert Cut Cells: the rows go in front of row `before`.
fn move_rows(first: u32, last: u32, before: u32) -> Shift {
    let count = last - first + 1;
    let to = if before > last {
        before - count
    } else {
        before
    };

    Shift::Lines(LineShift::Move(
        LineMove::new(rows(first, last), to - 1).unwrap(),
    ))
}

fn cut(source: &str, to: &str) -> Cut {
    Cut::new(area(source), cell(to)).unwrap()
}

/// Deletes the cells and moves those below them up.
fn delete_and_shift_up(cells: &str) -> Shift {
    let deleted = area(cells);
    let shift = LineShift::Remove(deleted.lines(Axis::Row));
    Shift::Part(PartShift::new(shift, deleted.lines(Axis::Column)).unwrap())
}

/// Deletes the cells and moves those to the right of them left.
fn delete_and_shift_left(cells: &str) -> Shift {
    let deleted = area(cells);
    let shift = LineShift::Remove(deleted.lines(Axis::Column));
    Shift::Part(PartShift::new(shift, deleted.lines(Axis::Row)).unwrap())
}

fn id() -> ObjectId {
    ObjectId::new("object").unwrap()
}

fn range(at: &str) -> ProtectedRange {
    ProtectedRange {
        id: id(),
        areas: Areas::new(areas(at)).unwrap(),
        label: KeptText::new("Totals"),
        permission: None,
        locked_when: None,
    }
}

fn link(at: &str, target: LinkTarget) -> Link {
    Link {
        id: id(),
        areas: Areas::new(areas(at)).unwrap(),
        target,
        label: None,
    }
}

fn merge(at: &str) -> Merge {
    Merge {
        id: id(),
        area: MergeArea::new(area(at)).unwrap(),
    }
}

fn note(at: &str) -> Note {
    Note {
        id: id(),
        cell: cell(at),
        text: NoteText::new("a note").unwrap(),
        is_shown: false,
    }
}

/// The covered cells on the sheet and on the other one; `None` when the edit is
/// refused.
type Covered = Option<[BTreeSet<CellPos>; 2]>;

/// `"C3:D4,F9 / A1"`: what is left on the sheet, and what went to the other one.
fn covered(names: &str) -> Covered {
    if names == "refused" {
        return None;
    }

    let (here, other) = names.split_once(" / ").unwrap_or((names, ""));
    Some([cells_of(&areas(here)), cells_of(&areas(other))])
}

fn cells_of_object(object: &DocumentObject) -> BTreeSet<CellPos> {
    match object {
        DocumentObject::Note(note) => BTreeSet::from([note.cell]),
        DocumentObject::Link(link) => cells_of(link.areas.as_slice()),
        DocumentObject::Merge(merge) => cells_of(&[merge.area.area()]),
        DocumentObject::ProtectedRange(range) => cells_of(range.areas.as_slice()),
        DocumentObject::SpillHolder(holder) => BTreeSet::from([holder.cell]),
        DocumentObject::OnDemand(on_demand) => match on_demand.object() {
            // They float over the cells; `anchor/tests.rs` has their cases.
            OnDemandObject::Picture(_)
            | OnDemandObject::Chart(_)
            | OnDemandObject::Slicer(_)
            | OnDemandObject::Timeline(_) => BTreeSet::new(),
            OnDemandObject::SparklineGroup(group) => {
                let sparklines = group.sparklines.as_slice().iter();
                sparklines.map(|sparkline| sparkline.cell).collect()
            }
            OnDemandObject::NamedView(_)
            | OnDemandObject::Relationship(_)
            | OnDemandObject::Measure(_)
            | OnDemandObject::CalculatedColumn(_)
            | OnDemandObject::DateTable(_)
            | OnDemandObject::Hierarchy(_)
            | OnDemandObject::StoredTable(_)
            | OnDemandObject::SavedQuery(_)
            | OnDemandObject::Pivot(_)
            | OnDemandObject::DashboardItem(_)
            | OnDemandObject::ValidationRule(_)
            | OnDemandObject::ConditionalFormat(_) => panic!("{object:?} is tested elsewhere"),
        },
        DocumentObject::DefinedName(_) | DocumentObject::Table(_) => {
            panic!("{object:?} is tested elsewhere")
        }
    }
}

fn after(object: &DocumentObject, edit: Edit) -> Covered {
    let (sheet, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let moved = match edit {
        Here(shift) => MovedCells::on_sheet(&sheet, shift),
        ToOther(cut) => MovedCells::cut(&sheet, &other, cut),
        FromOther(cut) => MovedCells::cut(&other, &sheet, cut),
    };

    after_edit(object, &moved)
}

/// The object is on the sheet `s1`.
fn after_edit(object: &DocumentObject, moved: &MovedCells<'_>) -> Covered {
    let sheet = SheetId::new("s1").unwrap();
    let cells = |kept: Option<&DocumentObject>| kept.map(cells_of_object).unwrap_or_default();

    match object.after_move(&ObjectScope::Sheet(sheet), moved) {
        AfterMove::Same => Some([cells(Some(object)), BTreeSet::new()]),
        AfterMove::Changed {
            on_own_sheet,
            on_target_sheet,
        } => Some([
            cells(on_own_sheet.as_ref()),
            cells(on_target_sheet.as_ref()),
        ]),
        AfterMove::Refused(_) => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum Edit {
    Here(Shift),
    ToOther(Cut),
    FromOther(Cut),
}

use Edit::{FromOther, Here, ToOther};

/// Recorded in Excel 16.0 (build 20625), but for those that say so.
#[test]
fn a_protected_range_follows_whole_lines_and_moves_only_whole() {
    let cases = [
        (Here(insert(4, 5)), "C3:D8"),
        (Here(remove(2, 4)), "C2:D3"),
        (Here(remove(3, 6)), ""),
        (Here(Shift::Cut(cut("C3:D6", "F9"))), "F9:G12"),
        (Here(move_rows(3, 3, 10)), "C3:D5,C9:D9"),
        (Here(move_rows(10, 10, 5)), "C3:D4,C6:D7"),
        (Here(move_rows(2, 7, 12)), "C7:D10"),
        (ToOther(cut("C3:D6", "F9")), " / F9:G12"),
        // Here Excel takes cells out of the range: a part that moves, and what is pasted over.
        (Here(Shift::Cut(cut("C3:D4", "F9"))), "C3:D6"),
        (Here(Shift::Cut(cut("F3:G6", "C3"))), "C3:D6"),
        (Here(Shift::Cut(cut("F3:G4", "C3"))), "C3:D6"),
        (Here(delete_and_shift_up("C1")), "C3:D6"),
        (ToOther(cut("C3:D4", "F9")), "C3:D6"),
        (FromOther(cut("F3:G6", "C3")), "C3:D6"),
        // Not recorded.
        (Here(delete_and_shift_up("C1:D1")), "C2:D5"),
        (Here(delete_and_shift_up("C4:D4")), "C3:D6"),
        (Here(delete_and_shift_up("C3:D6")), "C3:D6"),
        // Excel keeps C3:D6, which takes the protection from the moved row.
        (Here(move_rows(4, 4, 10)), "C3:D5,C9:D9"),
    ];

    for (edit, expected) in cases {
        let left = after(&DocumentObject::ProtectedRange(range("C3:D6")), edit);
        assert_eq!(left, covered(expected), "{edit:?}");
    }
}

/// Recorded in Excel, but for those that say so.
#[test]
fn a_link_follows_its_cells() {
    let cases = [
        (Here(Shift::Cut(cut("C3:D4", "F9"))), "F9:G10"),
        (Here(Shift::Cut(cut("F3:G4", "C3"))), ""),
        (ToOther(cut("C3:D4", "F9")), " / F9:G10"),
        (ToOther(cut("C3:C4", "F9")), "D3:D4 / F9:F10"),
        (FromOther(cut("F3:G4", "C3")), ""),
        // In the rest, Excel leaves the link on cells that moved away or were
        // pasted over, and takes it from those that had it.
        (Here(Shift::Cut(cut("C3:C4", "F9"))), "D3:D4,F9:F10"),
        (Here(Shift::Cut(cut("A9", "C3"))), "C4,D3:D4"),
        (Here(delete_and_shift_up("C1")), "C2:C3,D3:D4"),
        (Here(move_rows(4, 4, 10)), "C3:D3,C9:D9"),
    ];

    for (edit, expected) in cases {
        let left = after(
            &DocumentObject::Link(link("C3:D4", LinkTarget::Broken)),
            edit,
        );
        assert_eq!(left, covered(expected), "{edit:?}");
    }
}

/// Recorded in Excel: both removals, the whole cut to another sheet, the row
/// that moves out of a merge, which Excel refuses too, and the row that moves in,
/// which drops the merge. Where a paste or a shift hits a part, Excel drops it too.
#[test]
fn a_merge_stays_whole_or_the_edit_is_refused() {
    let cases = [
        ("C3:C4", Here(remove(4, 4)), ""),
        ("C3:D5", Here(remove(3, 3)), "C3:D4"),
        ("C3:D4", ToOther(cut("C3:D4", "F9")), " / F9:G10"),
        ("C3:D4", Here(Shift::Cut(cut("F3:G4", "C3"))), ""),
        ("C3:D6", Here(insert(4, 5)), "C3:D8"),
        ("C3:D6", Here(move_rows(2, 7, 12)), "C7:D10"),
        ("C3:D6", Here(move_rows(4, 4, 10)), "refused"),
        ("C3:D6", Here(move_rows(3, 3, 5)), "refused"),
        ("C3:D6", Here(move_rows(10, 10, 5)), ""),
        ("C3:D4", Here(Shift::Cut(cut("F3", "D4"))), "refused"),
        ("C3:D4", Here(Shift::Cut(cut("F3:G3", "C3"))), "refused"),
        ("C3:D4", Here(delete_and_shift_up("C1")), "refused"),
        ("C3:D4", ToOther(cut("C3:C4", "F9")), "refused"),
        ("C3:D4", FromOther(cut("F3", "D4")), "refused"),
        // Not recorded: the deleted cells are a part of the merge.
        ("C3:E3", Here(delete_and_shift_up("E3")), "refused"),
        ("C3:D3", Here(delete_and_shift_up("D3")), "refused"),
        ("B1:B3", Here(delete_and_shift_left("B1")), "refused"),
        // Not recorded: the merge moves whole, or not at all.
        ("C3:D4", Here(delete_and_shift_up("C1:D1")), "C2:D3"),
        ("C3:D4", Here(delete_and_shift_up("D5")), "C3:D4"),
        ("C3:D4", Here(Shift::Cut(cut("D4:E5", "D4"))), "C3:D4"),
    ];

    for (at, edit, expected) in cases {
        let left = after(&DocumentObject::Merge(merge(at)), edit);
        assert_eq!(left, covered(expected), "{at}: {edit:?}");
    }
}

/// The peer's document has the move already, so only a merge can give way.
#[test]
fn a_peers_row_move_takes_a_merge_apart_and_never_refuses() {
    let sheet = SheetId::new("s1").unwrap();
    let cases = [
        (move_rows(4, 4, 10), ""),
        (move_rows(3, 3, 5), ""),
        (move_rows(10, 10, 5), ""),
        (move_rows(2, 7, 12), "C7:D10"),
    ];

    for (edit, expected) in cases {
        let moved = MovedCells::on_sheet(&sheet, edit).made_by(MadeBy::Peer);
        let left = after_edit(&DocumentObject::Merge(merge("C3:D6")), &moved);
        assert_eq!(left, covered(expected), "{edit:?}");
    }
}

/// A table on `C3:D7` with a header and totals. Excel refuses all of these edits.
#[test]
fn a_table_gives_way_to_a_peers_edit_of_rows() {
    let sheet = SheetId::new("s1").unwrap();
    let scope = ObjectScope::Sheet(sheet.clone());
    let table = TableCells {
        area: area("C3:D7"),
        has_header: true,
        has_totals: true,
    };
    let cases = [
        (
            "its header is removed",
            remove(3, 3),
            Some(("C3:D6", false, true)),
        ),
        (
            "all its data is removed",
            remove(4, 6),
            Some(("C3:D4", true, true)),
        ),
        ("its header and its data are removed", remove(3, 6), None),
        (
            "its data and its totals are removed",
            remove(4, 7),
            Some(("C3:D3", true, false)),
        ),
        (
            "a data row moves out",
            move_rows(5, 5, 10),
            Some(("C3:D6", true, true)),
        ),
        (
            "the header moves into the data",
            move_rows(3, 3, 6),
            Some(("C3:D7", false, true)),
        ),
        (
            "the totals move to the top",
            move_rows(6, 7, 1),
            Some(("C5:D7", true, false)),
        ),
    ];

    for (what, edit, left) in cases {
        let moved = MovedCells::on_sheet(&sheet, edit);
        assert!(moved.follow_table(&scope, table).is_err(), "{what}");

        let expected = left.map_or(TableAfter::Gone, |(cells, has_header, has_totals)| {
            TableAfter::OnOwnSheet {
                cells: TableCells {
                    area: area(cells),
                    has_header,
                    has_totals,
                },
                columns: ColumnEdit::Same,
            }
        });
        let by_peer = moved.made_by(MadeBy::Peer).follow_table(&scope, table);
        assert_eq!(by_peer, Ok(Some(expected)), "{what}");
    }
}

#[test]
fn only_an_undo_takes_the_last_row_from_a_persons_table() {
    let sheet = SheetId::new("s1").unwrap();
    let scope = ObjectScope::Sheet(sheet.clone());
    for (cells, has_totals, left) in [("C3:D5", true, "C3:D4"), ("C3:D4", false, "C3:D3")] {
        let table = TableCells {
            area: area(cells),
            has_header: true,
            has_totals,
        };
        let moved = MovedCells::on_sheet(&sheet, remove(4, 4));
        let by_undo = moved.made_by(MadeBy::Undo).follow_table(&scope, table);
        let expected = TableAfter::OnOwnSheet {
            cells: TableCells {
                area: area(left),
                ..table
            },
            columns: ColumnEdit::Same,
        };
        assert_eq!(by_undo, Ok(Some(expected)), "{cells}");

        let own = MovedCells::on_sheet(&sheet, remove(4, 4)).follow_table(&scope, table);
        assert_eq!(own, Err(MoveRefusal::RemovesTableRows), "{cells}");

        let without_header = TableCells {
            area: area("C4:D4"),
            has_header: false,
            has_totals: false,
        };
        let headless = MovedCells::on_sheet(&sheet, remove(4, 4)).made_by(MadeBy::Peer);
        let gone = headless.follow_table(&scope, without_header);
        assert_eq!(gone, Ok(Some(TableAfter::Gone)));
    }
}

/// `D10` is the last cell of the sheet, and a cell is inserted at `C5`.
#[test]
fn what_a_shift_pushes_past_the_sheets_end_goes() {
    let sheet = SheetId::new("s1").unwrap();
    let pushed = area("C5");
    let shift = LineShift::Insert(pushed.lines(Axis::Row));
    let part = PartShift::new(shift, pushed.lines(Axis::Column)).unwrap();
    let moved = MovedCells::on_sheet(&sheet, Shift::Part(part)).ending_at(area("D10").first());

    let target = SheetArea {
        sheet_id: sheet.clone(),
        area: area("C10"),
    };
    let cases = [
        (DocumentObject::Note(note("C10")), ""),
        (DocumentObject::Note(note("C9")), "C10"),
        (DocumentObject::Merge(merge("C8:C9")), "C9:C10"),
        (DocumentObject::Merge(merge("C9:C10")), "refused"),
        (DocumentObject::ProtectedRange(range("C8:C9")), "C9:C10"),
        (DocumentObject::ProtectedRange(range("C8:C10")), "C8:C10"),
        (
            DocumentObject::Link(link("C10,A1", LinkTarget::Broken)),
            "A1",
        ),
    ];

    for (object, expected) in cases {
        let left = after_edit(&object, &moved);
        assert_eq!(left, covered(expected), "{object:?}");
    }

    assert_eq!(moved.follow_reference(&target), None);
}

/// Recorded in Excel, but for the removed and the moved row.
#[test]
fn a_note_follows_its_cell() {
    let cases = [
        (Here(delete_and_shift_up("C1")), "C2"),
        (Here(remove(3, 3)), ""),
        (Here(Shift::Cut(cut("F3", "C3"))), ""),
        (ToOther(cut("C3", "F9")), " / F9"),
        (Here(move_rows(3, 3, 10)), "C9"),
    ];

    for (edit, expected) in cases {
        let left = after(&DocumentObject::Note(note("C3")), edit);
        assert_eq!(left, covered(expected), "{edit:?}");
    }
}

/// Recorded in Excel 16.0 (build 20625): `A2:C6` sorted so that its rows are in
/// the opposite order. Excel refuses to sort any of these merges. Here, one that
/// keeps its rows together follows them.
#[test]
fn a_sort_takes_along_what_lies_in_one_of_its_rows() {
    let sheet = SheetId::new("s1").unwrap();
    let order = RowOrder::from_permutation(vec![4, 3, 2, 1, 0]).unwrap();
    let rows = SortedRows::new(area("A2:C6"), &order).unwrap();
    let cases = [
        (DocumentObject::Note(note("B3")), "B5"),
        (DocumentObject::Note(note("E3")), "E3"),
        (DocumentObject::Link(link("B3", LinkTarget::Broken)), "B5"),
        (
            DocumentObject::Link(link("B3:C3", LinkTarget::Broken)),
            "B5:C5",
        ),
        (
            DocumentObject::Link(link("C3:E3", LinkTarget::Broken)),
            "C3:E3",
        ),
        (
            DocumentObject::Link(link("B3:B4", LinkTarget::Broken)),
            "B3:B4",
        ),
        (
            DocumentObject::Link(link("B2:B6", LinkTarget::Broken)),
            "B2:B6",
        ),
        // Not recorded.
        (
            DocumentObject::Link(link("B3,B5:B6", LinkTarget::Broken)),
            "B3,B5:B6",
        ),
        (
            DocumentObject::Link(link("B3,E9:E10", LinkTarget::Broken)),
            "B5,E9:E10",
        ),
        (DocumentObject::ProtectedRange(range("B3:C3")), "B3:C3"),
        (DocumentObject::Merge(merge("B3:C3")), "B5:C5"),
        (DocumentObject::Merge(merge("B3:B4")), "refused"),
        (DocumentObject::Merge(merge("C3:D3")), "refused"),
        (DocumentObject::Merge(merge("D3:D4")), "D3:D4"),
    ];

    for (object, expected) in cases {
        let left = after_edit(&object, &MovedCells::sort(&sheet, &rows));
        assert_eq!(left, covered(expected), "{object:?}");
    }

    let two_blocks = RowOrder::from_permutation(vec![3, 4, 0, 1, 2]).unwrap();
    let rows = SortedRows::new(area("A2:C6"), &two_blocks).unwrap();
    let block = DocumentObject::Merge(merge("B2:B4"));
    let moved = MovedCells::sort(&sheet, &rows);
    assert_eq!(after_edit(&block, &moved), covered("B4:B6"));
    assert_eq!(after_edit(&block, &moved.reversed()), None);

    assert!(SortedRows::new(area("A2:C5"), &two_blocks).is_none());
}

#[test]
fn a_link_keeps_the_address_of_its_target_wherever_cells_go() {
    let (sheet, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let on = |sheet: &SheetId, at: &str| {
        LinkTarget::Cells(SheetArea {
            sheet_id: sheet.clone(),
            area: area(at),
        })
    };

    let target_after = |moved: &MovedCells<'_>| {
        // The link itself is on a third sheet, which the edit doesn't touch.
        let item = link("A1", on(&sheet, "A5"));
        match item.after_move(&ObjectScope::Sheet(SheetId::new("s3").unwrap()), moved) {
            AfterMove::Same => item.target,
            AfterMove::Changed { on_own_sheet, .. } => on_own_sheet.unwrap().target,
            AfterMove::Refused(_) => panic!("a link never refuses an edit"),
        }
    };

    let rows_above = MovedCells::on_sheet(&sheet, insert(3, 4));
    let its_own_row = MovedCells::on_sheet(&sheet, remove(5, 5));
    let to_other = MovedCells::cut(&sheet, &other, cut("A5", "F9"));
    for moved in [rows_above, its_own_row, to_other] {
        assert_eq!(target_after(&moved), on(&sheet, "A5"));
    }

    // The link's own cell moves with its row.
    let item = link("A5", on(&sheet, "A5"));
    let moved = MovedCells::on_sheet(&sheet, insert(3, 4));
    let AfterMove::Changed { on_own_sheet, .. } =
        item.after_move(&ObjectScope::Sheet(sheet.clone()), &moved)
    else {
        panic!("the link moves");
    };
    assert_eq!(on_own_sheet, Some(link("A7", on(&sheet, "A5"))));
}

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        u32::try_from((mixed ^ (mixed >> 31)) % u64::from(limit)).unwrap()
    }

    fn area(&mut self) -> Area {
        let mut corner = || CellPos {
            row: Row::new(self.below(12)).unwrap(),
            col: Col::new(self.below(8)).unwrap(),
        };

        Area::new(corner(), corner())
    }

    fn shift(&mut self) -> Shift {
        let axis = if self.below(2) == 0 {
            Axis::Row
        } else {
            Axis::Column
        };

        let lines = Lines::new(axis, self.below(8), 1 + self.below(3)).unwrap();
        match self.below(4) {
            0 => Shift::Lines(LineShift::Insert(lines)),
            1 => Shift::Lines(LineShift::Move(
                LineMove::new(lines, self.below(10)).unwrap(),
            )),
            2 => Shift::Lines(LineShift::Remove(
                Lines::new(axis, 20 + self.below(5), 1).unwrap(),
            )),
            _ => {
                let source = self.area();
                Shift::Cut(Cut::new(source, self.area().first()).unwrap())
            }
        }
    }
}

fn cells_of(areas: &[Area]) -> BTreeSet<CellPos> {
    areas
        .iter()
        .flat_map(|area| {
            let columns = area.first().col.index()..=area.last().col.index();
            (area.first().row.index()..=area.last().row.index()).flat_map(move |row| {
                columns.clone().map(move |column| CellPos {
                    row: Row::new(row).unwrap(),
                    col: Col::new(column).unwrap(),
                })
            })
        })
        .collect()
}

/// Each covered cell is moved on its own, and the areas must cover exactly
/// those. Inserted cells inside an area belong to it as well.
#[test]
fn after_many_moves_the_areas_cover_exactly_the_cells_they_covered() {
    let sheet = SheetId::new("s1").unwrap();
    let mut random = Random(4);
    let mut most_areas = 0;
    for _ in 0..300 {
        let mut item = link("B3:E9", LinkTarget::Broken);
        for _ in 0..40 {
            let shift = random.shift();
            let before = cells_of(item.areas.as_slice());
            let mut expected: BTreeSet<CellPos> = before
                .iter()
                .flat_map(|&at| shift.pieces(Area::new(at, at)))
                .map(Area::first)
                .collect();
            if let Shift::Lines(LineShift::Insert(lines)) = shift {
                expected.extend(inserted_inside(item.areas.as_slice(), lines));
            }

            let moved = MovedCells::on_sheet(&sheet, shift);

            match item.after_move(&ObjectScope::Sheet(sheet.clone()), &moved) {
                AfterMove::Same => {}
                AfterMove::Changed {
                    on_own_sheet: Some(after),
                    ..
                } => item = after,
                AfterMove::Changed {
                    on_own_sheet: None, ..
                } => {
                    assert!(expected.is_empty(), "{shift:?}");
                    break;
                }
                AfterMove::Refused(_) => panic!("a link never refuses an edit"),
            }

            let areas = item.areas.as_slice();
            assert_eq!(cells_of(areas), expected, "{shift:?}");
            let cell_count: u32 = areas.iter().map(cell_count).sum();
            assert_eq!(usize::try_from(cell_count).unwrap(), expected.len());
            most_areas = most_areas.max(areas.len());
        }
    }

    assert!(most_areas < 60, "{most_areas}");
}

fn cell_count(area: &Area) -> u32 {
    area.lines(Axis::Row).count() * area.lines(Axis::Column).count()
}

fn inserted_inside(areas: &[Area], lines: Lines) -> BTreeSet<CellPos> {
    let torn = areas.iter().filter(|area| {
        let along = area.lines(lines.axis());
        (along.first() + 1..=along.last()).contains(&lines.first())
    });

    let inserted = torn.map(|area| {
        let across = area.lines(lines.axis().other());
        let corner = |along: u32, beside: u32| match lines.axis() {
            Axis::Row => (along, beside),
            Axis::Column => (beside, along),
        };

        let at = |(row, column)| CellPos {
            row: Row::new(row).unwrap(),
            col: Col::new(column).unwrap(),
        };

        Area::new(
            at(corner(lines.first(), across.first())),
            at(corner(lines.last(), across.last())),
        )
    });

    cells_of(&inserted.collect::<Vec<_>>())
}

#[test]
fn neighbouring_pieces_become_one_area_again() {
    let sheet = SheetId::new("s1").unwrap();
    let mut item = link("C3:D6", LinkTarget::Broken);
    let there_and_back = [("C3:D4", "F9"), ("F9:G10", "C3")];
    for (source, to) in there_and_back {
        let moved = MovedCells::on_sheet(&sheet, Shift::Cut(cut(source, to)));

        let AfterMove::Changed {
            on_own_sheet: Some(after),
            ..
        } = item.after_move(&ObjectScope::Sheet(sheet.clone()), &moved)
        else {
            panic!("the cut moves a part of the link");
        };

        item = after;
    }

    assert_eq!(item, link("C3:D6", LinkTarget::Broken));
}

/// Every other cell of a column is moved away, one by one.
#[test]
fn an_edit_that_leaves_too_many_areas_is_refused() {
    let sheet = SheetId::new("s1").unwrap();
    let scope = ObjectScope::Sheet(sheet.clone());
    let single = |row: u32| {
        let at = CellPos {
            row: Row::new(row * 2).unwrap(),
            col: Col::new(0).unwrap(),
        };
        Area::new(at, at)
    };

    let full = u32::try_from(Areas::COUNT_MAX).unwrap();
    let mut item = link("A1", LinkTarget::Broken);
    let mut all_areas: Vec<_> = (0..full - 1).map(single).collect();
    all_areas.push(area("F1:F3"));
    item.areas = Areas::new(all_areas).unwrap();

    let moved = MovedCells::on_sheet(&sheet, Shift::Cut(cut("F2", "H9")));
    let refused = AfterMove::Refused(MoveRefusal::TooManyAreas);
    assert_eq!(item.after_move(&scope, &moved), refused);
}
