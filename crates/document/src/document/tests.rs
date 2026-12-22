use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineMove, LineShift, Lines, Row, Shift};

use super::{Document, ObjectChanges, ObjectRefusal, SheetObjectKey};
use crate::areas::Areas;
use crate::change::{SheetArea, SheetId};
use crate::link::{Link, LinkTarget};
use crate::merge::{Merge, MergeArea};
use crate::moved_cells::MovedCells;
use crate::note::{Note, NoteText};
use crate::protected_range::ProtectedRange;
use crate::sheet_object::{SheetObject, SheetObjectType};
use crate::sheet_object_id::SheetObjectId;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(cell(first.0, first.1), cell(last.0, last.1))
}

fn id(text: &str) -> SheetObjectId {
    SheetObjectId::new(text).unwrap()
}

fn note(name: &str, at: CellPos) -> SheetObject {
    SheetObject::Note(Note {
        id: id(name),
        cell: at,
        text: NoteText::new(name).unwrap(),
        is_shown: false,
    })
}

fn merge(name: &str, at: Area) -> SheetObject {
    SheetObject::Merge(Merge {
        id: id(name),
        area: MergeArea::new(at).unwrap(),
    })
}

fn range(name: &str, label: &str, areas: Vec<Area>) -> SheetObject {
    SheetObject::ProtectedRange(ProtectedRange {
        id: id(name),
        areas: Areas::new(areas).unwrap(),
        label: Some(label.to_owned()),
        permission: None,
    })
}

fn link(name: &str, at: Area, target: LinkTarget) -> SheetObject {
    SheetObject::Link(Link {
        id: id(name),
        areas: Areas::new(vec![at]).unwrap(),
        target,
        label: None,
    })
}

fn put(document: &mut Document, sheet_id: &SheetId, object: SheetObject) -> ObjectChanges {
    let changes = document.plan_put(sheet_id, object).unwrap();
    document.apply(changes)
}

fn all(document: &Document) -> Vec<(SheetId, SheetObject)> {
    let types = [
        SheetObjectType::Note,
        SheetObjectType::Link,
        SheetObjectType::Merge,
        SheetObjectType::ProtectedRange,
    ];

    let sheets = ["s1", "s2"].map(SheetId::new);
    let of_sheet = |sheet_id: &SheetId| {
        let objects = types.map(|object_type| document.objects(sheet_id, object_type));
        let found = objects.into_iter().flatten().cloned();
        found
            .map(|object| (sheet_id.clone(), object))
            .collect::<Vec<_>>()
    };

    sheets.iter().flat_map(of_sheet).collect()
}

#[test]
fn a_new_note_replaces_the_one_on_its_cell_and_undo_brings_it_back() {
    let sheet = SheetId::new("s1");
    let mut document = Document::default();
    put(&mut document, &sheet, note("old", cell(1, 1)));
    put(&mut document, &sheet, note("other", cell(2, 1)));
    let before = all(&document);

    let undo = put(&mut document, &sheet, note("new", cell(1, 1)));
    let notes: Vec<_> = document.objects(&sheet, SheetObjectType::Note).collect();
    assert_eq!(
        notes,
        [&note("new", cell(1, 1)), &note("other", cell(2, 1))]
    );

    let redo = document.apply(undo);
    assert_eq!(all(&document), before);
    document.apply(redo);
    assert_eq!(document.objects(&sheet, SheetObjectType::Note).count(), 2);
}

#[test]
fn a_merge_may_not_overlap_another_but_may_replace_itself() {
    let sheet = SheetId::new("s1");
    let mut document = Document::default();
    put(&mut document, &sheet, merge("m1", area((0, 0), (1, 1))));

    let overlapping = merge("m2", area((1, 1), (2, 2)));
    let refusal = document.plan_put(&sheet, overlapping.clone()).unwrap_err();
    let key = SheetObjectKey {
        sheet_id: sheet.clone(),
        object_type: SheetObjectType::Merge,
        id: id("m1"),
    };

    assert_eq!(refusal, ObjectRefusal::OverlapsMerge(key));

    assert!(document.plan_put(&SheetId::new("s2"), overlapping).is_ok());
    let grown = merge("m1", area((0, 0), (5, 5)));
    assert!(document.plan_put(&sheet, grown).is_ok());
}

#[test]
fn putting_the_same_object_again_changes_nothing_and_removing_none_is_refused() {
    let sheet = SheetId::new("s1");
    let mut document = Document::default();
    put(&mut document, &sheet, note("n1", cell(1, 1)));

    let again = document.plan_put(&sheet, note("n1", cell(1, 1))).unwrap();
    assert!(again.is_empty());

    let key = SheetObjectKey {
        sheet_id: sheet,
        object_type: SheetObjectType::Link,
        id: id("n1"),
    };

    let refusal = document.plan_remove(key.clone()).unwrap_err();
    assert_eq!(refusal, ObjectRefusal::NotFound(key));
}

#[test]
fn notes_on_neighbouring_rows_all_move_when_a_row_is_inserted() {
    let sheet = SheetId::new("s1");
    let mut document = Document::default();
    for row in 0..5 {
        put(
            &mut document,
            &sheet,
            note(&format!("n{row}"), cell(row, 0)),
        );
    }

    let moved = MovedCells::OnSheet {
        sheet_id: &sheet,
        shift: Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 1, 1).unwrap())),
    };

    let plan = document.plan_moved_cells(&moved).unwrap();
    document.apply(plan.changes);

    let notes: Vec<_> = document
        .objects(&sheet, SheetObjectType::Note)
        .cloned()
        .collect();
    let expected: Vec<_> = [0, 2, 3, 4, 5]
        .into_iter()
        .enumerate()
        .map(|(number, row)| note(&format!("n{number}"), cell(row, 0)))
        .collect();
    assert_eq!(notes, expected);
}

#[test]
fn a_range_cut_in_two_across_sheets_is_one_again_when_its_cells_come_back() {
    let (sheet, other) = (SheetId::new("s1"), SheetId::new("s2"));
    let mut document = Document::default();
    let whole = range("p1", "Totals", vec![area((2, 2), (5, 3))]);
    put(&mut document, &sheet, whole.clone());
    // Another range has the id on the other sheet, so the part gets a new one.
    let resident = range("p1", "Taxes", vec![area((0, 0), (1, 0))]);
    put(&mut document, &other, resident.clone());

    let there = MovedCells::ToOtherSheet {
        source_sheet_id: &sheet,
        target_sheet_id: &other,
        cut: Cut::new(area((2, 2), (3, 3)), cell(8, 5)).unwrap(),
    };

    let plan = document.plan_moved_cells(&there).unwrap();
    document.apply(plan.changes);

    let ranges = |document: &Document, sheet_id: &SheetId| -> Vec<SheetObject> {
        let found = document.objects(sheet_id, SheetObjectType::ProtectedRange);
        found.cloned().collect()
    };

    let rest = range("p1", "Totals", vec![area((4, 2), (5, 3))]);
    let part = range("p1-2", "Totals", vec![area((8, 5), (9, 6))]);
    assert_eq!(ranges(&document, &sheet), [rest]);
    assert_eq!(ranges(&document, &other), [resident.clone(), part]);

    let back = document.plan_moved_cells(&there.reversed()).unwrap();
    document.apply(back.changes);
    document.apply(plan.not_restored_by_moving_back);
    assert_eq!(ranges(&document, &sheet), [whole]);
    assert_eq!(ranges(&document, &other), [resident]);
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

    fn area(&mut self, size: u32) -> Area {
        let (row, column) = (self.below(12), self.below(8));
        let (rows, columns) = (self.below(size), self.below(size));
        area((row, column), (row + rows, column + columns))
    }

    fn sheet(&mut self) -> SheetId {
        SheetId::new(["s1", "s2"][usize::from(self.below(2) == 1)])
    }

    fn object(&mut self) -> SheetObject {
        let name = format!("o{}", self.below(6));
        match self.below(4) {
            0 => note(&name, cell(self.below(12), self.below(8))),
            1 => {
                let target = LinkTarget::Cells(SheetArea {
                    sheet_id: self.sheet(),
                    area: self.area(3),
                });

                link(&name, self.area(3), target)
            }
            2 => {
                let first = self.area(1).first();
                merge(
                    &name,
                    Area::new(first, cell(first.row.index() + 1, first.col.index() + 1)),
                )
            }
            _ => range(&name, &name, vec![self.area(4)]),
        }
    }

    fn shift(&mut self) -> Shift {
        let axis = [Axis::Row, Axis::Column][usize::from(self.below(2) == 1)];
        let lines = Lines::new(axis, self.below(10), 1 + self.below(3)).unwrap();
        match self.below(4) {
            0 => Shift::Lines(LineShift::Insert(lines)),
            1 => Shift::Lines(LineShift::Remove(lines)),
            2 => {
                let to = self.below(10);
                Shift::Lines(LineShift::Move(LineMove::new(lines, to).unwrap()))
            }
            _ => Shift::Cut(self.cut()),
        }
    }

    fn cut(&mut self) -> Cut {
        let source = self.area(4);
        Cut::new(source, self.area(1).first()).unwrap()
    }
}

/// Whatever an edit does to the objects, moving the cells back and then putting
/// back what the plan kept gives the document from before.
#[test]
fn undoing_a_move_restores_every_object() {
    let mut random = Random(9);
    let (sheet, other) = (SheetId::new("s1"), SheetId::new("s2"));
    let (mut refused_count, mut kept_count, mut across_count) = (0, 0, 0);
    for round in 0..4_000 {
        let mut document = Document::default();
        for _ in 0..random.below(12) {
            let sheet_id = random.sheet();
            let object = random.object();
            if let Ok(changes) = document.plan_put(&sheet_id, object) {
                document.apply(changes);
            }
        }

        let before = all(&document);

        let moved = if random.below(3) == 0 {
            across_count += 1;
            MovedCells::ToOtherSheet {
                source_sheet_id: &sheet,
                target_sheet_id: &other,
                cut: random.cut(),
            }
        } else {
            MovedCells::OnSheet {
                sheet_id: &sheet,
                shift: random.shift(),
            }
        };

        let Ok(plan) = document.plan_moved_cells(&moved) else {
            refused_count += 1;
            assert_eq!(all(&document), before);
            continue;
        };

        kept_count += u32::from(!plan.not_restored_by_moving_back.is_empty());
        document.apply(plan.changes);

        let back = document.plan_moved_cells(&moved.reversed()).unwrap();
        document.apply(back.changes);
        document.apply(plan.not_restored_by_moving_back);
        assert_eq!(all(&document), before, "round {round}: {moved:?}");
    }

    assert!(refused_count > 100, "{refused_count}");
    assert!(kept_count > 100, "{kept_count}");
    assert!(across_count > 1_000, "{across_count}");
}
