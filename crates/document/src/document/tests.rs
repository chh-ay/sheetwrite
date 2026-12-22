use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineMove, LineShift, Lines, Row, Shift};

use super::{Document, ObjectRefusal};
use crate::areas::Areas;
use crate::change::{SheetArea, SheetId};
use crate::link::{Link, LinkTarget};
use crate::merge::{Merge, MergeArea};
use crate::moved_cells::MovedCells;
use crate::note::{Note, NoteText};
use crate::object::{DocumentObject, ObjectType};
use crate::object_change::{ObjectChange, ObjectChanges, ObjectKey};
use crate::object_id::{ObjectId, ObjectScope};
use crate::protected_range::ProtectedRange;
use crate::short_text::ShortText;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(cell(first.0, first.1), cell(last.0, last.1))
}

fn id(text: &str) -> ObjectId {
    ObjectId::new(text).unwrap()
}

fn on_sheet(sheet_id: &str) -> ObjectScope {
    ObjectScope::Sheet(SheetId::new(sheet_id).unwrap())
}

fn note(name: &str, at: CellPos) -> DocumentObject {
    DocumentObject::Note(Note {
        id: id(name),
        cell: at,
        text: NoteText::new(name).unwrap(),
        is_shown: false,
    })
}

fn merge(name: &str, at: Area) -> DocumentObject {
    DocumentObject::Merge(Merge {
        id: id(name),
        area: MergeArea::new(at).unwrap(),
    })
}

fn range(name: &str, label: &str, areas: Vec<Area>) -> DocumentObject {
    DocumentObject::ProtectedRange(ProtectedRange {
        id: id(name),
        areas: Areas::new(areas).unwrap(),
        label: ShortText::new(label),
        permission: None,
    })
}

fn link(name: &str, at: Area, target: LinkTarget) -> DocumentObject {
    DocumentObject::Link(Link {
        id: id(name),
        areas: Areas::new(vec![at]).unwrap(),
        target,
        label: None,
    })
}

fn put_on(scope: &ObjectScope, object: DocumentObject) -> ObjectChange {
    ObjectChange::Put {
        scope: scope.clone(),
        object,
    }
}

fn key(scope: &ObjectScope, object_type: ObjectType, name: &str) -> ObjectKey {
    ObjectKey {
        scope: scope.clone(),
        object_type,
        id: id(name),
    }
}

fn change(document: &mut Document, changes: Vec<ObjectChange>) -> ObjectChanges {
    let planned = document.plan_changes(changes).unwrap();
    document.apply(planned)
}

fn listed(
    document: &Document,
    scope: &ObjectScope,
    object_type: ObjectType,
) -> Vec<DocumentObject> {
    document.objects(scope, object_type).cloned().collect()
}

fn all(document: &Document) -> Vec<(ObjectScope, DocumentObject)> {
    let types = [
        ObjectType::Note,
        ObjectType::Link,
        ObjectType::Merge,
        ObjectType::ProtectedRange,
    ];
    let scopes = [on_sheet("s1"), on_sheet("s2"), ObjectScope::Workbook];

    let in_scope = |scope: &ObjectScope| {
        let objects = types.map(|object_type| listed(document, scope, object_type));
        let pairs = objects.into_iter().flatten();
        pairs
            .map(|object| (scope.clone(), object))
            .collect::<Vec<_>>()
    };

    scopes.iter().flat_map(in_scope).collect()
}

#[test]
fn a_new_note_replaces_the_one_on_its_cell_and_undo_brings_it_back() {
    let sheet = on_sheet("s1");
    let mut document = Document::default();
    change(
        &mut document,
        vec![
            put_on(&sheet, note("old", cell(1, 1))),
            put_on(&sheet, note("other", cell(2, 1))),
        ],
    );
    let before = all(&document);

    let undo = change(&mut document, vec![put_on(&sheet, note("new", cell(1, 1)))]);
    let expected = [note("new", cell(1, 1)), note("other", cell(2, 1))];
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);

    let redo = document.apply(undo);
    assert_eq!(all(&document), before);

    document.apply(redo);
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);
}

#[test]
fn a_merge_may_not_overlap_another_but_may_replace_itself() {
    let sheet = on_sheet("s1");
    let mut document = Document::default();
    change(
        &mut document,
        vec![put_on(&sheet, merge("m1", area((0, 0), (1, 1))))],
    );

    let overlapping = merge("m2", area((1, 1), (2, 2)));
    let refusal = document.plan_changes(vec![put_on(&sheet, overlapping.clone())]);
    let first = key(&sheet, ObjectType::Merge, "m1");
    assert_eq!(refusal, Err(ObjectRefusal::OverlapsMerge(first)));

    let elsewhere = vec![put_on(&on_sheet("s2"), overlapping)];
    assert!(document.plan_changes(elsewhere).is_ok());
    let grown = vec![put_on(&sheet, merge("m1", area((0, 0), (5, 5))))];
    assert!(document.plan_changes(grown).is_ok());
}

#[test]
fn changes_made_together_see_the_ones_before_them() {
    let sheet = on_sheet("s1");
    let mut document = Document::default();
    change(
        &mut document,
        vec![put_on(&sheet, merge("m1", area((0, 0), (1, 1))))],
    );
    let before = all(&document);

    let first = key(&sheet, ObjectType::Merge, "m1");
    let second = merge("m2", area((1, 1), (2, 2)));
    let undo = change(
        &mut document,
        vec![
            ObjectChange::Remove(first.clone()),
            put_on(&sheet, second.clone()),
        ],
    );
    assert_eq!(listed(&document, &sheet, ObjectType::Merge), [second]);

    document.apply(undo);
    assert_eq!(all(&document), before);

    let refused = document.plan_changes(vec![
        ObjectChange::Remove(first.clone()),
        ObjectChange::Remove(first.clone()),
    ]);
    assert_eq!(refused, Err(ObjectRefusal::NotFound(first)));

    let put_and_removed = document
        .plan_changes(vec![
            put_on(&sheet, note("n1", cell(1, 1))),
            ObjectChange::Remove(key(&sheet, ObjectType::Note, "n1")),
            put_on(&sheet, merge("m1", area((0, 0), (1, 1)))),
        ])
        .unwrap();
    assert!(
        put_and_removed.is_empty(),
        "nothing is different afterwards"
    );
}

#[test]
fn an_object_of_the_workbook_stays_when_cells_move() {
    let mut document = Document::default();
    let object = note("n1", cell(1, 1));
    change(
        &mut document,
        vec![put_on(&ObjectScope::Workbook, object.clone())],
    );

    let moved = MovedCells::OnSheet {
        sheet_id: &SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Remove(Lines::new(Axis::Row, 0, 5).unwrap())),
    };
    let plan = document.plan_moved_cells(&moved).unwrap();
    assert!(plan.changes.is_empty());

    let notes = listed(&document, &ObjectScope::Workbook, ObjectType::Note);
    assert_eq!(notes, [object]);
}

#[test]
fn notes_on_neighbouring_rows_all_move_when_a_row_is_inserted() {
    let sheet = on_sheet("s1");
    let mut document = Document::default();
    let notes = (0..5).map(|row| put_on(&sheet, note(&format!("n{row}"), cell(row, 0))));
    change(&mut document, notes.collect());

    let moved = MovedCells::OnSheet {
        sheet_id: &SheetId::new("s1").unwrap(),
        shift: Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 1, 1).unwrap())),
    };
    let plan = document.plan_moved_cells(&moved).unwrap();
    document.apply(plan.changes);

    let expected: Vec<_> = [0, 2, 3, 4, 5]
        .into_iter()
        .enumerate()
        .map(|(number, row)| note(&format!("n{number}"), cell(row, 0)))
        .collect();
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);
}

#[test]
fn a_range_cut_in_two_across_sheets_is_one_again_when_its_cells_come_back() {
    let (sheet, other) = (on_sheet("s1"), on_sheet("s2"));
    let whole = range("p1", "Totals", vec![area((2, 2), (5, 3))]);
    // It has the id on the other sheet, so the part gets a new one there.
    let resident = range("p1", "Taxes", vec![area((0, 0), (1, 0))]);
    let mut document = Document::default();
    change(
        &mut document,
        vec![
            put_on(&sheet, whole.clone()),
            put_on(&other, resident.clone()),
        ],
    );

    let there = MovedCells::ToOtherSheet {
        source_sheet_id: &SheetId::new("s1").unwrap(),
        target_sheet_id: &SheetId::new("s2").unwrap(),
        cut: Cut::new(area((2, 2), (3, 3)), cell(8, 5)).unwrap(),
    };
    let plan = document.plan_moved_cells(&there).unwrap();
    document.apply(plan.changes);

    let ranges = |document: &Document, scope: &ObjectScope| {
        listed(document, scope, ObjectType::ProtectedRange)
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

    fn sheet_id(&mut self) -> SheetId {
        SheetId::new(["s1", "s2"][usize::from(self.below(2) == 1)]).unwrap()
    }

    fn object(&mut self) -> DocumentObject {
        let name = format!("o{}", self.below(6));
        match self.below(4) {
            0 => note(&name, cell(self.below(12), self.below(8))),
            1 => {
                let target = LinkTarget::Cells(SheetArea {
                    sheet_id: self.sheet_id(),
                    area: self.area(3),
                });

                link(&name, self.area(3), target)
            }
            2 => {
                let (row, column) = (self.below(12), self.below(8));
                merge(&name, area((row, column), (row + 1, column + 1)))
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
        Cut::new(source, cell(self.below(12), self.below(8))).unwrap()
    }
}

/// Whatever an edit does to the objects, moving the cells back and then putting
/// back what the plan kept gives the document from before.
#[test]
fn undoing_a_move_restores_every_object() {
    let mut random = Random(9);
    let (sheet, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let (mut refused_count, mut kept_count, mut across_count) = (0, 0, 0);
    for round in 0..4_000 {
        let mut document = Document::default();
        for _ in 0..random.below(12) {
            let scope = ObjectScope::Sheet(random.sheet_id());
            let object = random.object();
            if let Ok(planned) = document.plan_changes(vec![put_on(&scope, object)]) {
                document.apply(planned);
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
