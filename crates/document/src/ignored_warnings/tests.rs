use sheetwrite_base::{Area, Axis, CellPos, Col, Cut, LineShift, Lines, Row, Shift};

use crate::areas::Areas;
use crate::change::RowOrder;
use crate::document::Document;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::ignored_warnings::IgnoredWarnings;
use crate::moved_cells::MovedCells;
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::sorted_rows::SortedRows;

fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

/// Rows `first` to `last` of the first column.
fn rows(first: u32, last: u32) -> Area {
    Area::new(cell(first, 0), cell(last, 0))
}

fn sheet_id() -> SheetId {
    SheetId::new("s1").unwrap()
}

fn ignoring(id: &str, areas: Vec<Area>) -> Option<ObjectChanges> {
    ObjectChanges::new(vec![ObjectChange::Put {
        scope: ObjectScope::Sheet(sheet_id()),
        object: DocumentObject::IgnoredWarnings(IgnoredWarnings {
            id: ObjectId::new(id).unwrap(),
            areas: Areas::new(areas).unwrap(),
        }),
    }])
}

fn document(areas: Vec<Area>) -> Document {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    document
        .change(ignoring("numberAsText", areas).unwrap().into())
        .unwrap();
    document
}

fn ignored(document: &Document) -> Vec<Area> {
    let scope = ObjectScope::Sheet(sheet_id());
    let objects = document.objects().iter(&scope, ObjectType::IgnoredWarnings);
    objects
        .filter_map(|object| {
            let DocumentObject::IgnoredWarnings(warnings) = object else {
                return None;
            };

            Some(warnings.areas.as_slice().to_vec())
        })
        .flatten()
        .collect()
}

fn after_move(moved: &MovedCells<'_>) -> Vec<Area> {
    let mut document = document(vec![rows(1, 3)]);
    let before = document.clone();
    let objects = document
        .move_cells(moved, ObjectChanges::default())
        .unwrap();
    let after = ignored(&document);

    document
        .move_cells(
            &moved.reversed(),
            objects.not_restored_by_moving_back.objects,
        )
        .unwrap();
    assert_eq!(ignored(&document), ignored(&before), "undone");
    after
}

#[test]
fn a_rule_that_does_not_exist_is_refused() {
    assert!(ignoring("numberAsTxt", vec![rows(1, 3)]).is_none());
}

#[test]
fn shifts_with_inserted_and_deleted_rows() {
    let id = sheet_id();
    let line = Lines::new(Axis::Row, 2, 1).unwrap();
    let inserted = MovedCells::on_sheet(&id, Shift::Lines(LineShift::Insert(line)));
    let removed = MovedCells::on_sheet(&id, Shift::Lines(LineShift::Remove(line)));

    assert_eq!(after_move(&inserted), [rows(1, 4)]);
    assert_eq!(after_move(&removed), [rows(1, 2)]);
}

#[test]
fn a_sort_and_a_cut_clear_the_cells_they_change() {
    let id = sheet_id();
    let other = SheetId::new("s2").unwrap();
    let order = RowOrder::from_permutation(vec![1, 0]).unwrap();
    let sorted = SortedRows::new(rows(2, 3), &order).unwrap();
    let away = Cut::new(rows(3, 3), cell(9, 4)).unwrap();
    let onto = Cut::new(rows(9, 9), cell(1, 0)).unwrap();

    assert_eq!(after_move(&MovedCells::sort(&id, &sorted)), [rows(1, 1)]);
    assert_eq!(after_move(&MovedCells::cut(&id, &id, away)), [rows(1, 2)]);
    assert_eq!(after_move(&MovedCells::cut(&id, &id, onto)), [rows(2, 3)]);
    assert_eq!(
        after_move(&MovedCells::cut(&id, &other, away)),
        [rows(1, 2)]
    );
    assert_eq!(
        after_move(&MovedCells::cut(&other, &id, onto)),
        [rows(2, 3)]
    );
}

#[test]
fn new_content_clears_the_cells_written() {
    let mut document = document(vec![rows(1, 3)]);

    assert!(document
        .cells_written(&sheet_id(), &[rows(7, 9)])
        .is_empty());

    let undo = document.cells_written(&sheet_id(), &[rows(2, 2), rows(9, 9)]);
    assert_eq!(ignored(&document), [rows(1, 1), rows(3, 3)]);

    document.change(undo.into()).unwrap();
    assert_eq!(ignored(&document), [rows(1, 3)]);

    let _ = document.cells_written(&sheet_id(), &[rows(0, 9)]);
    assert!(!document.ignores_warnings(&sheet_id()));
}

#[test]
fn an_edit_that_leaves_too_many_areas_drops_the_last() {
    let every_second = (0..1_024).map(|index| rows(index * 4, index * 4 + 2));
    let mut document = document(every_second.collect());

    let _ = document.cells_written(&sheet_id(), &[rows(1, 1)]);

    let areas = ignored(&document);
    assert_eq!(areas.len(), Areas::COUNT_MAX);
    assert!(areas.contains(&rows(0, 0)) && areas.contains(&rows(2, 2)));
    assert!(!areas.contains(&rows(1_023 * 4, 1_023 * 4 + 2)));
}
