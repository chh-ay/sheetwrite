use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;

use super::{Document, DocumentChanges, DocumentRefusal};
use crate::address::areas::Areas;
use crate::address::sheet_area::SheetArea;
use crate::cells::formula::a1_text::A1Text;
use crate::cells::link::Link;
use crate::cells::link::LinkTarget;
use crate::cells::merge::Merge;
use crate::cells::merge::MergeArea;
use crate::cells::note::Note;
use crate::cells::note::NoteText;
use crate::cells::sheet_cell::SheetCell;
use crate::document::checks;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::json_answers::move_answer;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::change::ObjectKey;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::on_demand_object::OnDemandObject;
use crate::edit::moved_cells::MovedCells;
use crate::record::short_text::KeptText;
use crate::record::{from_json, to_json};
use crate::sheet::protected_range::ProtectedRange;
use crate::table::sorted_rows::RowOrder;
use crate::table::sorted_rows::SortedRows;

impl Document {
    /// For tests that change objects only. `None` when the change was made.
    pub(crate) fn refusal_of(&mut self, list: Vec<ObjectChange>) -> Option<ObjectRefusal> {
        let changes = ObjectChanges::new(list).unwrap();
        match self.change_as_this_person(changes.into()).err()? {
            DocumentRefusal::Object(refusal) => Some(refusal),
            refusal @ (DocumentRefusal::Tab(_) | DocumentRefusal::NoSuchSheet(_)) => {
                panic!("only objects change here: {refusal:?}")
            }
        }
    }
}

pub(super) fn cell(row: u32, column: u32) -> CellPos {
    CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    }
}

pub(super) fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    Area::new(cell(first.0, first.1), cell(last.0, last.1))
}

pub(super) fn id(text: &str) -> ObjectId {
    ObjectId::new(text).unwrap()
}

pub(super) fn on_sheet(sheet_id: &str) -> ObjectScope {
    ObjectScope::Sheet(SheetId::new(sheet_id).unwrap())
}

pub(super) fn note(name: &str, at: CellPos) -> DocumentObject {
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
        label: KeptText::new(label),
        permission: None,
        locked_when: None,
    })
}

pub(super) fn link(name: &str, areas: Areas, target: LinkTarget) -> DocumentObject {
    DocumentObject::Link(Link {
        id: id(name),
        areas,
        target,
        label: None,
    })
}

fn query(name: &str, sheet_id: SheetId, start: CellPos) -> DocumentObject {
    let json = format!(
        r#"{{"id":"{name}","name":"{name}","source":{{"host":{{"sourceId":"s","columns":[{{"id":"a","name":"A","type":"text"}}]}}}},"steps":[],"output":{{"tableId":"{name}","tableName":"T","startCell":{}}}}}"#,
        to_json(&SheetCell {
            sheet_id,
            cell: start,
        })
    );

    OnDemandObject::SavedQuery(from_json(&json).unwrap()).into()
}

pub(super) fn pivot(name: &str, cells: &SheetArea, start: &SheetCell) -> DocumentObject {
    let column_count = cells.area.last().col.index() - cells.area.first().col.index() + 1;
    let fields: Vec<_> = (0..column_count)
        .map(|offset| format!(r#"{{"id":{offset},"source":{{"columnOffset":{offset}}}}}"#))
        .collect();
    let json = format!(
        r#"{{"id":"{name}","name":"P","source":{{"cells":{}}},"startCell":{},"fields":[{}],"rows":[0],"columns":[],"values":[]}}"#,
        to_json(cells),
        to_json(start),
        fields.join(",")
    );

    OnDemandObject::Pivot(from_json(&json).unwrap()).into()
}

pub(super) fn put_on(scope: &ObjectScope, object: DocumentObject) -> ObjectChange {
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

pub(super) fn changes(list: Vec<ObjectChange>) -> DocumentChanges {
    ObjectChanges::new(list).unwrap().into()
}

fn refused<T>(refusal: ObjectRefusal) -> Result<T, DocumentRefusal> {
    Err(DocumentRefusal::Object(refusal))
}

fn with(list: Vec<ObjectChange>) -> Document {
    let mut document = Document::with_sheets(&["s1", "s2"]);
    document.change_as_this_person(changes(list)).unwrap();
    document
}

fn listed(
    document: &Document,
    scope: &ObjectScope,
    object_type: ObjectType,
) -> Vec<DocumentObject> {
    let objects = document.objects().iter(scope, object_type);
    objects.cloned().collect()
}

fn all(document: &Document) -> Vec<(ObjectScope, DocumentObject)> {
    let types = [
        ObjectType::Note,
        ObjectType::Link,
        ObjectType::Merge,
        ObjectType::ProtectedRange,
        ObjectType::SavedQuery,
        ObjectType::Pivot,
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
fn a_change_can_be_undone_and_made_again() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![
        put_on(&sheet, note("old", cell(1, 1))),
        put_on(&sheet, note("other", cell(2, 1))),
    ]);
    let before = all(&document);

    let replace = changes(vec![
        ObjectChange::Remove(key(&sheet, ObjectType::Note, "old")),
        put_on(&sheet, note("new", cell(1, 1))),
    ]);
    let undo = document.change_as_this_person(replace).unwrap();
    let expected = [note("new", cell(1, 1)), note("other", cell(2, 1))];
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);

    let redo = document.change_as_this_person(undo).unwrap();
    assert_eq!(all(&document), before);

    document.change_as_this_person(redo).unwrap();
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);
}

#[test]
fn a_cell_has_one_note() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![
        put_on(&sheet, note("n1", cell(1, 1))),
        put_on(&sheet, note("n2", cell(2, 1))),
    ]);
    let before = all(&document);

    let second = changes(vec![put_on(&sheet, note("n3", cell(1, 1)))]);
    let in_the_way = key(&sheet, ObjectType::Note, "n1");
    assert_eq!(
        document.change_as_this_person(second),
        refused(ObjectRefusal::CellHasNote(in_the_way))
    );
    assert_eq!(all(&document), before);

    let swapped = changes(vec![
        put_on(&sheet, note("n1", cell(2, 1))),
        put_on(&sheet, note("n2", cell(1, 1))),
    ]);
    assert!(document.change_as_this_person(swapped).is_ok());
}

#[test]
fn a_merge_may_not_overlap_another_but_may_replace_itself() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![put_on(&sheet, merge("m1", area((0, 0), (1, 1))))]);

    let overlapping = merge("m2", area((1, 1), (2, 2)));
    let refusal =
        document.change_as_this_person(changes(vec![put_on(&sheet, overlapping.clone())]));
    let first = key(&sheet, ObjectType::Merge, "m1");
    assert_eq!(refusal, refused(ObjectRefusal::OverlapsMerge(first)));

    let elsewhere = vec![put_on(&on_sheet("s2"), overlapping)];
    assert!(document.change_as_this_person(changes(elsewhere)).is_ok());

    let grown = vec![put_on(&sheet, merge("m1", area((0, 0), (5, 5))))];
    assert!(document.change_as_this_person(changes(grown)).is_ok());
}

#[test]
fn the_order_of_changes_made_together_never_matters() {
    let sheet = on_sheet("s1");
    let first = key(&sheet, ObjectType::Merge, "m1");
    let second = merge("m2", area((1, 1), (2, 2)));
    let mut in_order = vec![ObjectChange::Remove(first), put_on(&sheet, second.clone())];

    for _ in 0..2 {
        let mut document = with(vec![put_on(&sheet, merge("m1", area((0, 0), (1, 1))))]);
        document
            .change_as_this_person(changes(in_order.clone()))
            .unwrap();
        let merges = listed(&document, &sheet, ObjectType::Merge);
        assert_eq!(merges, std::slice::from_ref(&second));

        in_order.reverse();
    }

    let twice = vec![in_order[0].clone(), in_order[0].clone()];
    assert_eq!(ObjectChanges::new(twice), None);
}

#[test]
fn a_change_says_when_it_does_nothing() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![put_on(&sheet, note("n1", cell(1, 1)))]);

    let same = changes(vec![put_on(&sheet, note("n1", cell(1, 1)))]);
    assert_eq!(
        document.change_as_this_person(same),
        Ok(DocumentChanges::default())
    );

    let missing = key(&sheet, ObjectType::Link, "n1");
    let removed = changes(vec![ObjectChange::Remove(missing.clone())]);
    assert_eq!(
        document.change_as_this_person(removed),
        refused(ObjectRefusal::NotFound(missing))
    );
}

#[test]
fn an_undo_that_a_newer_change_is_in_the_way_of_is_refused() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![put_on(&sheet, merge("m1", area((0, 0), (1, 1))))]);

    let removed = ObjectChange::Remove(key(&sheet, ObjectType::Merge, "m1"));
    let undo = document
        .change_as_this_person(changes(vec![removed]))
        .unwrap();
    let newer = merge("m2", area((1, 1), (2, 2)));
    document
        .change_as_this_person(changes(vec![put_on(&sheet, newer.clone())]))
        .unwrap();

    let in_the_way = key(&sheet, ObjectType::Merge, "m2");
    assert_eq!(
        document.change_as_this_person(undo),
        refused(ObjectRefusal::OverlapsMerge(in_the_way))
    );
    assert_eq!(listed(&document, &sheet, ObjectType::Merge), [newer]);
}

#[test]
fn an_undo_of_a_move_happens_whole_or_not_at_all() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![
        put_on(&sheet, merge("m1", area((2, 0), (3, 1)))),
        put_on(&sheet, note("n1", cell(9, 0))),
    ]);

    let sheet_id = SheetId::new("s1").unwrap();
    let rows = Lines::new(Axis::Row, 2, 2).unwrap();
    let removal = MovedCells::on_sheet(&sheet_id, Shift::Lines(LineShift::Remove(rows)));
    let removed = document
        .move_cells(&removal, ObjectChanges::default(), &A1Text)
        .unwrap();

    // After the rows are back, this one is where the first one was.
    let newer = merge("m2", area((1, 0), (2, 1)));
    document
        .change_as_this_person(changes(vec![put_on(&sheet, newer)]))
        .unwrap();
    let before_undo = all(&document);

    let refusal = document.move_cells(
        &removal.reversed(),
        removed.not_restored_by_moving_back.objects,
        &A1Text,
    );
    let in_the_way = key(&sheet, ObjectType::Merge, "m2");
    assert_eq!(refusal, refused(ObjectRefusal::OverlapsMerge(in_the_way)));
    assert_eq!(all(&document), before_undo);
}

#[test]
fn merges_put_together_are_refused_exactly_when_two_of_them_overlap() {
    let sheet = on_sheet("s1");
    let mut random = Random(3);
    let mut refused_count = 0;
    for round in 0..2_000 {
        let areas: Vec<_> = (0..random.below(9))
            .map(|_| {
                let (row, column) = (random.below(12), random.below(12));
                let last = (row + random.below(4), column + 1 + random.below(4));
                area((row, column), last)
            })
            .collect();

        let overlaps = areas.iter().enumerate().any(|(position, one)| {
            let later = areas.iter().skip(position + 1);
            later.copied().any(|other| one.intersects(other))
        });

        let numbered = areas.iter().enumerate();
        let put = numbered.map(|(number, at)| put_on(&sheet, merge(&format!("m{number}"), *at)));
        let refusal = Document::with_sheets(&["s1", "s2"])
            .change_as_this_person(changes(put.collect()))
            .err();
        assert_eq!(refusal.is_some(), overlaps, "round {round}: {areas:?}");
        refused_count += u32::from(overlaps);
    }

    assert!((500..1_500).contains(&refused_count), "{refused_count}");
}

/// One at a time, the document looks only at the merges near the new one.
#[test]
fn a_single_merge_is_refused_exactly_when_it_overlaps_another() {
    let sheet = on_sheet("s1");
    let sheet_id = SheetId::new("s1").unwrap();
    let mut random = Random(5);
    let mut document = Document::with_sheets(&["s1"]);
    let mut refused_count = 0;

    for round in 0..4_000 {
        let name = format!("m{}", random.below(12));
        let at = key(&sheet, ObjectType::Merge, &name);
        let others: Vec<Area> = document
            .objects()
            .iter(&sheet, ObjectType::Merge)
            .filter(|object| *object.id() != at.id)
            .filter_map(DocumentObject::only_place)
            .collect();

        match random.below(8) {
            0 => {
                let lines = Lines::new(Axis::Row, random.below(30), 1).unwrap();
                let shift = Shift::Lines(LineShift::Insert(lines));
                let moved = MovedCells::on_sheet(&sheet_id, shift);
                document
                    .move_cells(&moved, ObjectChanges::default(), &A1Text)
                    .unwrap();
            }
            1 if document.objects().object(&at).is_some() => {
                document
                    .change_as_this_person(changes(vec![ObjectChange::Remove(at)]))
                    .unwrap();
            }
            _ => {
                let (row, column) = (random.below(30), random.below(6));
                let height = [0, 0, 1, 25][usize::try_from(random.below(4)).unwrap()];
                let place = area((row, column), (row + height, column + 1));
                let overlaps = others.iter().any(|other| place.intersects(*other));

                let put = changes(vec![put_on(&sheet, merge(&name, place))]);
                assert_eq!(
                    document.change_as_this_person(put).is_err(),
                    overlaps,
                    "round {round}"
                );
                refused_count += u32::from(overlaps);
            }
        }
    }

    assert!((500..3_000).contains(&refused_count), "{refused_count}");
}

#[test]
fn an_object_goes_only_where_its_type_can_be() {
    let put = put_on(&ObjectScope::Workbook, note("n1", cell(1, 1)));
    assert_eq!(ObjectChanges::new(vec![put]), None);

    let removed = key(&ObjectScope::Workbook, ObjectType::Merge, "m1");
    assert_eq!(
        ObjectChanges::new(vec![ObjectChange::Remove(removed)]),
        None
    );
}

#[test]
fn notes_on_neighbouring_rows_all_move_when_a_row_is_inserted() {
    let sheet = on_sheet("s1");
    let notes = (0..5).map(|row| put_on(&sheet, note(&format!("n{row}"), cell(row, 0))));
    let mut document = with(notes.collect());

    let shift = Shift::Lines(LineShift::Insert(Lines::new(Axis::Row, 1, 1).unwrap()));
    let sheet_id = SheetId::new("s1").unwrap();
    document
        .move_cells(
            &MovedCells::on_sheet(&sheet_id, shift),
            ObjectChanges::default(),
            &A1Text,
        )
        .unwrap();

    let expected: Vec<_> = [0, 2, 3, 4, 5]
        .into_iter()
        .enumerate()
        .map(|(number, row)| note(&format!("n{number}"), cell(row, 0)))
        .collect();
    assert_eq!(listed(&document, &sheet, ObjectType::Note), expected);
}

#[test]
fn a_refused_move_leaves_every_object_where_it_was() {
    let sheet = on_sheet("s1");
    let mut document = with(vec![
        put_on(&sheet, note("n1", cell(8, 3))),
        put_on(&sheet, merge("m1", area((2, 2), (2, 3)))),
    ]);
    let before = all(&document);

    let part = PartShift::new(
        LineShift::Remove(Lines::new(Axis::Row, 0, 1).unwrap()),
        Lines::new(Axis::Column, 3, 1).unwrap(),
    );
    let sheet_id = SheetId::new("s1").unwrap();
    let moved = MovedCells::on_sheet(&sheet_id, Shift::Part(part.unwrap()));
    let refusal = document.move_cells(&moved, ObjectChanges::default(), &A1Text);

    let torn = key(&sheet, ObjectType::Merge, "m1");
    assert_eq!(refusal, refused(ObjectRefusal::TearsMerge(torn)));
    assert_eq!(all(&document), before);
}

#[test]
fn a_range_cut_in_two_across_sheets_is_one_again_when_its_cells_come_back() {
    let (sheet, other) = (on_sheet("s1"), on_sheet("s2"));
    let whole = range("p1", "Totals", vec![area((2, 2), (5, 3))]);
    // It has the id on the other sheet, so the part gets a new one there.
    let resident = range("p1", "Taxes", vec![area((0, 0), (1, 0))]);
    let mut document = with(vec![
        put_on(&sheet, whole.clone()),
        put_on(&other, resident.clone()),
    ]);

    let (source_id, target_id) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let cut = Cut::new(area((2, 2), (3, 3)), cell(8, 5)).unwrap();
    let there = MovedCells::cut(&source_id, &target_id, cut);
    let moved = document
        .move_cells(&there, ObjectChanges::default(), &A1Text)
        .unwrap();

    let ranges = |document: &Document, scope: &ObjectScope| {
        listed(document, scope, ObjectType::ProtectedRange)
    };
    let rest = range("p1", "Totals", vec![area((4, 2), (5, 3))]);
    let part = range("p1-2", "Totals", vec![area((8, 5), (9, 6))]);
    assert_eq!(ranges(&document, &sheet), [rest]);
    assert_eq!(ranges(&document, &other), [resident.clone(), part]);

    document
        .move_cells(
            &there.reversed(),
            moved.not_restored_by_moving_back.objects,
            &A1Text,
        )
        .unwrap();
    assert_eq!(ranges(&document, &sheet), [whole]);
    assert_eq!(ranges(&document, &other), [resident]);
}

pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, limit: u32) -> u32 {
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

                let (one, other) = (self.area(3), self.area(2));
                let areas = Areas::new(vec![one, other]);
                link(
                    &name,
                    areas.unwrap_or_else(|| Areas::new(vec![one]).unwrap()),
                    target,
                )
            }
            2 => {
                let (row, column) = (self.below(12), self.below(8));
                merge(&name, area((row, column), (row + 1, column + 1)))
            }
            _ => range(&name, &name, vec![self.area(4)]),
        }
    }

    pub(super) fn shift(&mut self) -> Shift {
        let axis = [Axis::Row, Axis::Column][usize::from(self.below(2) == 1)];
        let lines = Lines::new(axis, self.below(10), 1 + self.below(3)).unwrap();
        match self.below(6) {
            0 => Shift::Lines(LineShift::Insert(lines)),
            1 => Shift::Lines(LineShift::Remove(lines)),
            2 => {
                let to = self.below(10);
                Shift::Lines(LineShift::Move(LineMove::new(lines, to).unwrap()))
            }
            3 => Shift::Cut(self.cut()),
            kind => {
                let across = Lines::new(axis.other(), self.below(8), 1 + self.below(5)).unwrap();
                let shift = if kind == 4 {
                    LineShift::Insert(lines)
                } else {
                    LineShift::Remove(lines)
                };

                Shift::Part(PartShift::new(shift, across).unwrap())
            }
        }
    }

    fn sorted_rows(&mut self) -> SortedRows {
        let area = self.area(8);
        let mut order: Vec<u32> = (0..area.lines(Axis::Row).count()).collect();
        for last in (1..order.len()).rev() {
            let other = self.below(u32::try_from(last + 1).unwrap());
            order.swap(last, usize::try_from(other).unwrap());
        }

        SortedRows::new(area, &RowOrder::from_permutation(order).unwrap()).unwrap()
    }

    fn cut(&mut self) -> Cut {
        let source = self.area(4);
        Cut::new(source, cell(self.below(12), self.below(8))).unwrap()
    }
}

fn areas_are_valid(object: &DocumentObject) -> bool {
    let areas = if let DocumentObject::Link(link) = object {
        &link.areas
    } else if let DocumentObject::ProtectedRange(range) = object {
        &range.areas
    } else {
        return true;
    };

    Areas::new(areas.as_slice().to_vec()).is_some()
}

/// Shifting objects in place gives the document, the undo and the refusals that
/// recording each change gives, and it can be taken back.
#[test]
fn shifting_in_place_equals_recording_every_change() {
    let mut random = Random(23);
    let sheet = SheetId::new("s1").unwrap();
    let (mut shifted_count, mut recorded_count) = (0, 0);
    let mut object_count = 0;
    for round in 0..4_000 {
        let mut document = Document::with_sheets(&["s1", "s2"]);
        for _ in 0..random.below(12) {
            let scope = ObjectScope::Sheet(random.sheet_id());
            let put = put_on(&scope, random.object());
            // One that overlaps an earlier one is refused and left out.
            object_count += usize::from(document.change_as_this_person(changes(vec![put])).is_ok());
        }

        let moved = MovedCells::on_sheet(&sheet, random.shift());
        let Some(edit) = moved.line_edit() else {
            continue;
        };

        let before = document.clone();
        let mut recorded = document.clone();
        let of_record = recorded
            .move_and_record(&moved, ObjectChanges::default(), &A1Text)
            .unwrap();
        let in_place = document.move_with_lines(&moved, edit, &A1Text).unwrap();

        assert_eq!(document, recorded, "round {round}: {moved:?}");
        assert_eq!(
            in_place.not_restored_by_moving_back, of_record.not_restored_by_moving_back,
            "round {round}: {moved:?}"
        );
        assert_eq!(in_place.after_moving_back, of_record.after_moving_back);
        let answer = move_answer(&in_place).replace(r#","shifted":true"#, "");
        assert_eq!(answer, move_answer(&of_record));

        shifted_count += in_place.shifted.as_ref().map_or(0, |all| all.lists.len());
        recorded_count += usize::from(!in_place.previous.is_empty());
        document.take_back_objects(in_place);
        assert_eq!(document, before, "round {round}: {moved:?}");
    }

    assert!(object_count > 10_000, "{object_count}");
    assert!(shifted_count > 900, "{shifted_count}");
    assert!(recorded_count > 100, "{recorded_count}");
}

/// Whatever an edit does to the objects, moving the cells back and then changing
/// what the move reported gives the document from before.
#[test]
fn undoing_a_move_restores_every_object() {
    let mut random = Random(9);
    let (sheet, other) = (SheetId::new("s1").unwrap(), SheetId::new("s2").unwrap());
    let (mut refused_count, mut kept_count, mut across_count) = (0, 0, 0);
    let mut overlap_count = 0;
    for round in 0..4_000 {
        let mut document = Document::with_sheets(&["s1", "s2"]);
        for _ in 0..random.below(12) {
            let scope = ObjectScope::Sheet(random.sheet_id());
            let object = random.object();
            // One that overlaps an earlier one is refused and left out.
            overlap_count += u32::from(
                document
                    .change_as_this_person(changes(vec![put_on(&scope, object)]))
                    .is_err(),
            );
        }

        let start = cell(random.below(12), random.below(8));
        let with_output = query("q", random.sheet_id(), start);
        let put_query = put_on(&ObjectScope::Workbook, with_output);
        let cells = SheetArea {
            sheet_id: random.sheet_id(),
            area: random.area(5),
        };
        let start_cell = SheetCell {
            sheet_id: random.sheet_id(),
            cell: cell(random.below(12), random.below(8)),
        };
        let put_pivot = put_on(&ObjectScope::Workbook, pivot("p", &cells, &start_cell));
        document
            .change_as_this_person(changes(vec![put_query, put_pivot]))
            .unwrap();

        let before = all(&document);

        let sorted_rows = random.sorted_rows();
        let moved = match random.below(9) {
            0..3 => {
                across_count += 1;
                MovedCells::cut(&sheet, &other, random.cut())
            }
            3 => MovedCells::sort(&sheet, &sorted_rows),
            _ => MovedCells::on_sheet(&sheet, random.shift()),
        };

        let changes_too = if random.below(3) == 0 {
            changes(vec![put_on(&on_sheet("s1"), random.object())]).objects
        } else {
            ObjectChanges::default()
        };

        let Ok(outcome) = document.move_cells(&moved, changes_too, &A1Text) else {
            assert_eq!(all(&document), before, "round {round}: {moved:?}");
            refused_count += 1;
            continue;
        };

        let after = all(&document);
        assert!(checks::check(
            document.objects(),
            document.images(),
            &outcome.previous_objects
        )
        .is_ok());
        assert!(after.iter().all(|(_, object)| areas_are_valid(object)));
        kept_count += u32::from(!outcome.not_restored_by_moving_back.objects.is_empty());

        let left_to_undo = outcome.not_restored_by_moving_back.objects;
        let undone = document
            .move_cells(&moved.reversed(), left_to_undo, &A1Text)
            .unwrap();
        assert_eq!(all(&document), before, "round {round}: {moved:?}");

        document
            .move_cells(&moved, undone.not_restored_by_moving_back.objects, &A1Text)
            .unwrap();
        assert_eq!(all(&document), after, "round {round}: {moved:?}");
    }

    assert!(refused_count > 100, "{refused_count}");
    assert!(kept_count > 100, "{kept_count}");
    assert!(across_count > 1_000, "{across_count}");
    assert!(overlap_count > 100, "{overlap_count}");
}
