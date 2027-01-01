//! Edits written as in the recorded Excel cases: `insert rows 5:6`, `move rows
//! 4:4 before 8`, `cut A4:A5 to Other!F9`, `delete A4:A5 up`. They are made on the
//! sheet `s1`; `Other: insert rows 5:5` is made on the other one.

use sheetwrite_base::{
    Area, Axis, CellPos, Col, Cut, LineMove, LineShift, Lines, PartShift, Row, Shift,
};

use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MovedCells;
use crate::object::change::ObjectChanges;
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::sorted_rows::{RowOrder, SortedRows};
use crate::{Document, DocumentRefusal};

/// The two sheets that the recorded cases use.
pub(crate) fn empty_document() -> Document {
    Document::with_sheets(&["s1", "Other"])
}

pub(crate) fn sheet(name: &str) -> SheetId {
    SheetId::new(name).unwrap()
}

pub(crate) fn cell(name: &str) -> CellPos {
    let digits_start = name.find(|character: char| character.is_ascii_digit());
    let (letters, digits) = name.split_at(digits_start.unwrap());

    CellPos {
        row: Row::new(digits.parse::<u32>().unwrap() - 1).unwrap(),
        col: Col::new(column(letters)).unwrap(),
    }
}

pub(crate) fn area(name: &str) -> Area {
    let (first, last) = name.split_once(':').unwrap_or((name, name));

    Area::new(cell(first), cell(last))
}

fn column(letters: &str) -> u32 {
    let count = letters
        .bytes()
        .fold(0, |count, letter| count * 26 + u32::from(letter - b'A') + 1);

    count - 1
}

fn lines(axis: Axis, name: &str) -> Lines {
    let (first, last) = name.split_once(':').unwrap();
    let line = |text: &str| match axis {
        Axis::Row => text.parse::<u32>().unwrap() - 1,
        Axis::Column => column(text),
    };

    Lines::between(axis, line(first), line(last)).unwrap()
}

enum Edit {
    Shift(Shift),
    CutTo(String, Cut),
    Sort(SortedRows),
}

fn read(edit: &str) -> Edit {
    let words: Vec<_> = edit.split(' ').collect();
    let axis_of = |word: &str| match word {
        "rows" => Axis::Row,
        "columns" => Axis::Column,
        _ => panic!("{edit}"),
    };

    match words.as_slice() {
        ["insert", axis @ ("rows" | "columns"), at] => {
            Edit::Shift(Shift::Lines(LineShift::Insert(lines(axis_of(axis), at))))
        }
        ["delete", axis @ ("rows" | "columns"), at] => {
            Edit::Shift(Shift::Lines(LineShift::Remove(lines(axis_of(axis), at))))
        }
        ["move", kind, at, "before", to] => {
            let axis = axis_of(kind);
            let from = lines(axis, at);
            let before = lines(axis, &format!("{to}:{to}")).first();
            let landing = if before > from.last() {
                before - from.count()
            } else {
                before
            };

            Edit::Shift(Shift::Lines(LineShift::Move(
                LineMove::new(from, landing).unwrap(),
            )))
        }
        ["cut", from, "to", to] => {
            let (target, first) = to.split_once('!').unwrap_or(("s1", to));

            Edit::CutTo(
                target.to_owned(),
                Cut::new(area(from), cell(first)).unwrap(),
            )
        }
        ["sort", at] => {
            let sorted = area(at);
            let count = sorted.lines(Axis::Row).count();
            let order = RowOrder::from_permutation((0..count).rev().collect()).unwrap();

            Edit::Sort(SortedRows::new(sorted, &order).unwrap())
        }
        [verb, cells, way] => {
            let at = area(cells);
            let (along, across) = match *way {
                "down" | "up" => (Axis::Row, Axis::Column),
                _ => (Axis::Column, Axis::Row),
            };
            let shift = match *verb {
                "insert" => LineShift::Insert(at.lines(along)),
                _ => LineShift::Remove(at.lines(along)),
            };

            Edit::Shift(Shift::Part(
                PartShift::new(shift, at.lines(across)).unwrap(),
            ))
        }
        _ => panic!("{edit}"),
    }
}

/// Makes the edit and its undo, which must give every object back as it was. The
/// document is left as the edit makes it.
pub(crate) fn edit(document: &mut Document, words: &str) -> Result<(), ObjectRefusal> {
    let (sheet_name, what) = words.split_once(": ").unwrap_or(("s1", words));
    let (own, edit) = (sheet(sheet_name), read(what));
    let target = match &edit {
        Edit::CutTo(name, _) => sheet(name),
        Edit::Shift(_) | Edit::Sort(_) => own.clone(),
    };
    let moved = match &edit {
        Edit::Shift(shift) => MovedCells::on_sheet(&own, *shift),
        Edit::CutTo(_, cut) => MovedCells::cut(&own, &target, *cut),
        Edit::Sort(rows) => MovedCells::sort(&own, rows),
    };

    let move_with = |document: &mut Document, how: &MovedCells<'_>, changes: ObjectChanges| {
        document
            .move_cells(how, changes, &A1Text)
            .map_err(|refusal| match refusal {
                DocumentRefusal::Object(why) => why,
                DocumentRefusal::Tab(_)
                | DocumentRefusal::NoSuchSheet(_)
                | DocumentRefusal::SheetWithoutCells(_) => panic!("{refusal:?}"),
            })
    };

    let move_cells = |document: &mut Document, how: &MovedCells<'_>| {
        move_with(document, how, ObjectChanges::default())
    };

    let before = objects(document);
    let mut not_moved = document.clone();
    let outcome = move_cells(&mut not_moved, &moved)?;
    not_moved.take_back(&moved, outcome);
    assert_eq!(not_moved, *document, "{words} taken back");

    let mut recorded = document.clone();
    let of_record = recorded
        .move_and_record(&moved, ObjectChanges::default(), &A1Text)
        .unwrap();
    let rest = move_cells(document, &moved)?.not_restored_by_moving_back;
    assert_eq!(*document, recorded, "{words}, each object recorded");
    assert_eq!(rest.objects, of_record.not_restored_by_moving_back);

    let mut undone = document.clone();
    move_with(&mut undone, &moved.reversed(), rest.objects).unwrap();
    let [is, was] = [objects(&undone), before].map(without_numbers);
    assert_eq!(is, was, "undo of {words}");

    Ok(())
}

/// A table remembers the highest number of its columns also after an undo.
fn without_numbers(
    mut objects: Vec<(ObjectScope, DocumentObject)>,
) -> Vec<(ObjectScope, DocumentObject)> {
    for (_, object) in &mut objects {
        if let DocumentObject::Table(table) = object {
            table.last_removed_number = None;
        }
    }
    objects
}

pub(crate) fn objects(document: &Document) -> Vec<(ObjectScope, DocumentObject)> {
    let all = document.objects().all();

    all.map(|(scope, object)| (scope.clone(), DocumentObject::clone(object)))
        .collect()
}
