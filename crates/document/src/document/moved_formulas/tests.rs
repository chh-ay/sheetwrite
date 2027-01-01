use std::collections::BTreeMap;

use sheetwrite_base::{Area, CellPos};

use super::super::recorded_edits::{area, cell, edit, empty_document, sheet};
use super::super::tests::Random;
use super::super::Document;
use crate::areas::Areas;
use crate::block_area::cells_of;
use crate::formula::a1_text::A1Text;
use crate::formula::{Formula, FormulaReference, FormulaReferences};
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::protected_range::ProtectedRange;
use crate::record::from_json;

const COLUMNS: [&str; 7] = ["A", "B", "C", "D", "E", "F", "G"];
const ROW_COUNT: u32 = 9;

fn locked_range(areas: &str, lock: &str) -> ProtectedRange {
    let cells = areas.split(',').map(area).collect();
    ProtectedRange {
        id: ObjectId::new("r1").unwrap(),
        areas: Areas::new(cells).unwrap(),
        label: None,
        permission: None,
        locked_when: Formula::new(lock),
    }
}

/// With a note on each cell that says which one it was: notes follow their cells.
fn document_with(range: &ProtectedRange) -> Document {
    let scope = ObjectScope::Sheet(sheet("s1"));
    let names = (1..=ROW_COUNT).flat_map(|row| COLUMNS.map(|column| format!("{column}{row}")));
    let notes = names.map(|name| {
        let json = format!(r#"{{"id":"{name}","cell":"{name}","text":"x"}}"#);
        DocumentObject::Note(from_json(&json).unwrap())
    });
    let objects = notes.chain([DocumentObject::ProtectedRange(range.clone())]);
    let added: Vec<_> = objects
        .map(|object| ObjectChange::Put {
            scope: scope.clone(),
            object,
        })
        .collect();

    let mut document = empty_document();
    document
        .change_as_this_person(ObjectChanges::new(added).unwrap().into())
        .unwrap();
    document
}

type Place = (SheetId, CellPos);

/// Where each cell of the sheet `s1` is now.
fn places(document: &Document) -> BTreeMap<CellPos, Place> {
    let objects = document.objects().all();

    objects
        .filter_map(|(scope, object)| match (scope, &**object) {
            (ObjectScope::Sheet(sheet_id), DocumentObject::Note(note)) => {
                Some((cell(note.id.as_str()), (sheet_id.clone(), note.cell)))
            }
            _ => None,
        })
        .collect()
}

fn ranges(document: &Document) -> Vec<(SheetId, ProtectedRange)> {
    let objects = document.objects().all();

    objects
        .filter_map(|(scope, object)| match (scope, &**object) {
            (ObjectScope::Sheet(sheet_id), DocumentObject::ProtectedRange(range)) => {
                Some((sheet_id.clone(), range.clone()))
            }
            _ => None,
        })
        .collect()
}

/// What the lock of the range reads for a cell.
fn read_for(range: &ProtectedRange, at: CellPos) -> Vec<FormulaReference> {
    let formulas: &dyn FormulaReferences = &A1Text;
    let lock = range.locked_when.as_ref().unwrap();

    formulas
        .references_from(lock, range.areas.first_cell())
        .iter()
        .map(|reference| reference.seen_from(at))
        .collect()
}

fn random_edit(random: &mut Random) -> String {
    let first = 1 + random.below(ROW_COUNT);
    let last = first + random.below(3);
    let left = random.below(7);
    let right = (left + random.below(3)).min(6);
    let letters = |column: u32| COLUMNS[usize::try_from(column).unwrap()];
    let (from, to) = (letters(left), letters(right));
    let cells = format!("{from}{first}:{to}{last}");

    match random.below(11) {
        0 => format!("insert rows {first}:{last}"),
        1 => format!("delete rows {first}:{last}"),
        2 => format!("insert columns {from}:{to}"),
        3 => format!("delete columns {from}:{to}"),
        4 => format!(
            "insert {cells} {}",
            ["down", "right"][usize::from(left > 3)]
        ),
        5 => format!("delete {cells} {}", ["up", "left"][usize::from(left > 3)]),
        6 => format!(
            "move rows {first}:{last} before {}",
            last + 2 + random.below(3)
        ),
        7 => format!(
            "cut {cells} to {}{}",
            letters(random.below(7)),
            11 + random.below(3)
        ),
        8 => format!("cut {cells} to {}{first}", letters(random.below(7))),
        9 => format!("Other: cut A1:C2 to s1!{from}{first}"),
        // Whole rows, so that a cut can take the lock along.
        _ => format!("cut A{first}:G{last} to Other!A{}", 1 + random.below(5)),
    }
}

/// A cell of the range now, what its lock read, and where that is.
struct Moved<'p> {
    now: &'p Place,
    read: FormulaReference,
    read_now: Option<&'p Place>,
}

/// Whether the same reference, relative or not, reads for each of these cells the
/// cell that it read before.
fn one_reference_reads_them(moves: &[Moved<'_>]) -> bool {
    let mut seen = BTreeMap::new();

    moves.iter().all(|moved| {
        let ((sheet_id, now), read) = (moved.now, &moved.read);
        let Some((read_sheet_id, read_now)) = moved.read_now else {
            return false;
        };

        let (row, column) = (read.rows.first, read.columns.first);
        let stays_on_row = !row.is_relative || read_now.row == now.row;
        let stays_on_column = !column.is_relative || read_now.col == now.col;
        let is_fixed = !row.is_relative && !column.is_relative;
        let fixed_lines = (
            (!row.is_relative).then_some(read_now.row),
            (!column.is_relative).then_some(read_now.col),
        );
        let known = seen
            .entry(sheet_id.clone())
            .or_insert_with(|| (read_sheet_id.clone(), fixed_lines));

        stays_on_row
            && stays_on_column
            && (is_fixed || read_sheet_id == sheet_id)
            && *known == (read_sheet_id.clone(), fixed_lines)
    })
}

/// `own_cells` are those of the range, before and now.
fn can_keep_its_lock(
    range: &ProtectedRange,
    own_cells: &[(&CellPos, &Place)],
    now: &BTreeMap<CellPos, Place>,
) -> bool {
    let read_count = read_for(range, cell("B2")).len();

    (0..read_count).all(|place| {
        let moves: Vec<_> = own_cells
            .iter()
            .map(|(before, after)| {
                let read = read_for(range, **before).swap_remove(place);
                let read_cell = read.area().unwrap().first();
                Moved {
                    now: after,
                    read,
                    read_now: now.get(&read_cell),
                }
            })
            .collect();
        one_reference_reads_them(&moves)
    })
}

/// Whether all cells of the range went to one other place together.
fn moved_as_a_whole(range: &ProtectedRange, now: &BTreeMap<CellPos, Place>) -> bool {
    let own = range.areas.as_slice().iter();
    let mut distances = own.flat_map(|&area| cells_of(area)).map(|before| {
        let (sheet_id, at) = now.get(&before)?;
        let rows = at.row.index().wrapping_sub(before.row.index());
        let columns = at.col.index().wrapping_sub(before.col.index());
        Some((sheet_id.clone(), rows, columns))
    });

    let first = distances.next().flatten();
    first.is_some_and(|distance| {
        distance != (sheet("s1"), 0, 0) && distances.all(|other| other.as_ref() == Some(&distance))
    })
}

/// The areas are the same, and so is what is read in the row or the column of each cell.
fn assert_stays(range: &ProtectedRange, document: &Document, context: &str) {
    let after = ranges(document);
    let [(sheet_id, own)] = after.as_slice() else {
        panic!("{context}: {after:?}");
    };
    assert_eq!(
        (sheet_id, &own.areas),
        (&sheet("s1"), &range.areas),
        "{context}"
    );
    let [before, now] = [range, own].map(|one| read_for(one, cell("B2")));
    for (old, new) in before.iter().zip(&now) {
        let is_relative = old.rows.first.is_relative || old.columns.first.is_relative;
        assert!(!is_relative || old == new, "{context}: {new:?}");
    }
}

#[test]
fn each_cell_keeps_the_cells_that_lock_it_or_the_edit_is_refused() {
    let mut random = Random(41);
    let (mut made, mut refused, mut stayed) = (0, 0, 0);

    for _ in 0..1_500 {
        let lock = [
            "=$F2=1",
            "=B$1=1",
            "=$G$9=1",
            "=AND($F2=1,$G$9=1)",
            "=$F2+B$1=1",
        ][usize::try_from(random.below(5)).unwrap()];
        let areas = ["B2:D7", "B2:C4,D6:E8"][usize::from(random.below(3) == 0)];
        let range = locked_range(areas, lock);
        let words = random_edit(&mut random);
        let context = format!("{lock} on {areas}, {words}");

        let mut unlocked = document_with(&ProtectedRange {
            locked_when: None,
            ..range.clone()
        });
        let mut document = document_with(&range);
        edit(&mut unlocked, &words).unwrap();
        let outcome = edit(&mut document, &words);

        // The cells of the range that are still there, and those they read.
        let now = places(&unlocked);
        let moves_lines = words.contains("rows") || words.contains("columns");
        if !moves_lines && !moved_as_a_whole(&range, &now) {
            outcome.unwrap();
            assert_stays(&range, &document, &context);
            stayed += 1;
            continue;
        }

        let own_cells: Vec<_> = now
            .iter()
            .filter(|(before, _)| {
                let own = range.areas.as_slice().iter();
                own.copied().any(|area: Area| area.contains(**before))
            })
            .collect();
        let is_kept = can_keep_its_lock(&range, &own_cells, &now);

        if let Err(refusal) = outcome {
            assert!(
                matches!(refusal, ObjectRefusal::PartsCellsFromLock(_)),
                "{context}: {refusal:?}"
            );
            assert!(!is_kept, "refused without need: {context}");
            refused += 1;
            continue;
        }

        assert!(is_kept, "a cell lost its lock: {context}");
        made += 1;
        let after = ranges(&document);
        for (before, (sheet_id, at)) in own_cells {
            let (_, own) = after
                .iter()
                .find(|(own_sheet_id, own)| {
                    let areas = own.areas.as_slice().iter();
                    own_sheet_id == sheet_id && areas.copied().any(|area| area.contains(*at))
                })
                .unwrap_or_else(|| panic!("{context}: a cell is open"));

            let expected = read_for(&range, *before);
            let read = read_for(own, *at);
            for (old, new) in expected.iter().zip(&read) {
                let (read_sheet_id, read_at) = &now[&old.area().unwrap().first()];
                assert_eq!(new.area().unwrap().first(), *read_at, "{context}");
                assert_eq!(
                    new.sheet_id.as_ref().unwrap_or(sheet_id),
                    read_sheet_id,
                    "{context}"
                );
            }
        }
    }

    assert!(
        made > 300 && refused > 25 && stayed > 400,
        "{made} made, {refused} refused, {stayed} stayed"
    );
}

/// The way back of the first cut moves all cells of the range.
#[test]
fn a_range_under_a_cut_stays_when_the_cut_is_undone_and_made_again() {
    let mut document = document_with(&locked_range("A5:D5", "=$H5=1"));
    let before = ranges(&document);

    // Each edit is taken back and undone in there as well.
    edit(&mut document, "cut A9:G9 to A5").unwrap();
    assert_eq!(ranges(&document), before);
}

/// All cells would read another line then, and one formula could say so.
#[test]
fn a_lock_never_reads_another_line_than_that_of_its_cell() {
    for (lock, words) in [
        ("=B$1=1", "insert B2:D7 right"),
        ("=$F2=1", "insert B1:D1 down"),
    ] {
        let mut document = document_with(&locked_range("B2:D7", lock));
        let outcome = edit(&mut document, words);
        assert!(
            matches!(outcome, Err(ObjectRefusal::PartsCellsFromLock(_))),
            "{lock}, {words}: {outcome:?}"
        );
    }
}
