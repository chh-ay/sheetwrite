use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, Row};

use super::RefusedCells;
use crate::address::A1Reference;
use crate::document::tests::Random;
use crate::edits::apply::Permissions;
use crate::edits::plan::tests::model::{
    area, position, Model, COLUMN_COUNT, READS_BY_ROW, ROW_COUNT,
};
use crate::edits::refused_changes::{refused_changes, Touch, TouchedCells};
use crate::edits::target::cells_of;
use crate::edits::workbook::{EditedSheet, EditedWorkbook};
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MovedCells;
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::Document;
use crate::DocumentRefusal;

const ORDERS: &str = r#"{"id":"r1","areas":["A2:C6"],"label":"Orders","lockedWhen":"=$E2=1"}"#;

fn a1(cells: &str) -> Area {
    A1Reference::read(cells).unwrap().areas()[0]
}

/// What one operation on cells of the sheet `Data` may not do.
fn refused(model: &Model, area: Area, touch: fn(&EditedSheet) -> Touch<'_>) -> Vec<RefusedCells> {
    let sheet = model.sheet("Data").unwrap();
    let touched = TouchedCells {
        operation: 0,
        sheet: &sheet,
        area,
        touch: touch(&sheet),
    };

    let all = refused_changes(&[touched], model, &Permissions::default()).refused;
    all.into_iter().map(|(_, cells)| cells).collect()
}

fn refused_cut(model: &Model, source: Area, first: CellPos) -> Vec<RefusedCells> {
    let sheet = model.sheet("Data").unwrap();
    let touched = TouchedCells {
        operation: 0,
        sheet: &sheet,
        area: source,
        touch: Touch::Cut {
            target_sheet: &sheet,
            target: Cut::new(source, first).unwrap().target(),
        },
    };

    let all = refused_changes(&[touched], model, &Permissions::default()).refused;
    all.into_iter().map(|(_, cells)| cells).collect()
}

fn refused_sort(model: &Model, rows: Area) -> Vec<RefusedCells> {
    refused(model, rows, |_| Touch::Sort)
}

fn refused_removal(model: &Model, cells: Area) -> Vec<RefusedCells> {
    refused(model, cells, |_| Touch::Remove)
}

fn messages(refused: &[RefusedCells]) -> Vec<&str> {
    let list = refused.iter();
    list.map(|one| one.problem.message.as_str()).collect()
}

#[test]
fn says_which_rows_and_columns_have_to_stay_together() {
    let model = Model::default()
        .with("s1", (3, 4), "Number(1.0)")
        .protect(ORDERS);

    let cut = |cells: &str| refused_cut(&model, a1(cells), position(7, 0));
    assert_eq!(
        messages(&cut("A2:C3")),
        ["Rows 2 to 3 belong together: column E says whether the protected range Orders locks them."]
    );
    assert_eq!(cut("A2:C3")[0].problem.hint, "Move the whole rows instead.");
    assert_eq!(messages(&cut("A2:E3")), [""; 0]);
    assert_eq!(messages(&cut("D2:D3")), [""; 0]);
    assert_eq!(
        messages(&cut("A4:E4")),
        ["Data!A4:C4 is locked by the protected range Orders, because =$E4=1 is true."]
    );

    let sort = |rows: &str| refused_sort(&model, a1(rows));
    assert_eq!(messages(&sort("A2:E6")), [""; 0]);
    assert_eq!(messages(&sort("A2:C3")), [""; 0], "no locked row");
    assert_eq!(
        messages(&sort("A2:D8")),
        [
            "The sort leaves out a part of column E, which belongs to the locked rows of the \
             protected range Orders.",
            "The sort goes past the protected range Orders, which has rows 2 to 6. A locked row \
             could leave it.",
        ]
    );

    assert_eq!(refused_removal(&model, a1("A3:A5"))[0].areas, [a1("A4")]);

    // Whole rows take their lock along, and columns too.
    let moved = |lines: &str| refused(&model, a1(lines), |_| Touch::MoveLines);
    assert_eq!(moved("A4:F5"), []);
    assert_eq!(moved("A1:B8"), []);
}

/// A table, a name and a function can read any cell, so nobody could say which
/// cells have to stay together.
#[test]
fn a_range_whose_lock_does_not_name_its_cells_stays_as_it_is() {
    let no_lock = ORDERS.replace(r#","lockedWhen":"=$E2=1""#, "");
    let with_lock = |lock: &str| ORDERS.replace("=$E2=1", lock);

    for range in [
        no_lock,
        with_lock("=$E3=1"),
        with_lock("=[@Status]=1"),
        with_lock("=IsDone"),
        with_lock("=INDIRECT($F$1)=1"),
        with_lock(READS_BY_ROW),
    ] {
        let model = Model::default().protect(&range);
        let cut = |cells: &str| refused_cut(&model, a1(cells), position(7, 0));

        for (cells, name) in [
            (cut("A2:C3"), "a part of the rows"),
            (cut("A2:F3"), "whole rows"),
            (refused_sort(&model, a1("A2:F6")), "a sort of whole rows"),
            (refused_removal(&model, a1("B4")), "one deleted cell"),
            (
                refused(&model, a1("A3:F3"), |_| Touch::MoveLines),
                "a moved row",
            ),
        ] {
            assert!(!cells.is_empty(), "{range}: {name}");
        }
    }
}

fn random_model(random: &mut Random) -> Model {
    let mut model = Model::default();
    for _ in 0..random.below(24) {
        let at = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        model = model.with("s1", at, "Number(1.0)");
    }

    let choices = [r#""A2:C6""#, r#""B1:C8""#, r#""A1:B4","A5:B7""#];
    let areas = choices[usize_from_u32(random.below(3))];
    let first_cell_column = if areas.starts_with("\"B1") { "B" } else { "A" };
    let row = if areas.starts_with("\"A2") { 2 } else { 1 };
    let lock = match random.below(4) {
        0 => format!("=$E{row}=1"),
        1 => format!("=$A{row}=1"),
        2 => format!("={first_cell_column}$8=1"),
        _ => "=$F$1=1".to_owned(),
    };
    model.protect(&format!(
        r#"{{"id":"r1","areas":[{areas}],"lockedWhen":"{lock}"}}"#
    ))
}

fn random_area(random: &mut Random) -> Area {
    let first = (random.below(ROW_COUNT), random.below(COLUMN_COUNT));
    let row_count = random.below(ROW_COUNT - first.0);
    // Often whole rows, which are what may move.
    if random.below(2) == 0 {
        area((first.0, 0), (first.0 + row_count, COLUMN_COUNT - 1))
    } else {
        let last_column = first.1 + random.below(COLUMN_COUNT - first.1);
        area(first, (first.0 + row_count, last_column))
    }
}

/// The new place of each row of the sorted cells.
fn random_order(random: &mut Random, count: u32) -> Vec<u32> {
    let mut places: Vec<u32> = (0..count).collect();
    for place in (1..count).rev() {
        places.swap(
            usize_from_u32(place),
            usize_from_u32(random.below(place + 1)),
        );
    }

    places
}

#[test]
fn no_allowed_sort_opens_a_locked_cell() {
    let mut random = Random(5);
    let (mut allowed_with_locks, mut refused) = (0, 0);

    for _ in 0..20_000 {
        let model = random_model(&mut random);
        let sorted = random_area(&mut random);
        let first_row = sorted.first().row.index();
        let order = random_order(&mut random, sorted.lines(Axis::Row).count());
        let place_after = |at: CellPos| CellPos {
            row: Row::new(first_row + order[usize_from_u32(at.row.index() - first_row)]).unwrap(),
            col: at.col,
        };

        let locked: Vec<CellPos> = cells_of(sorted).filter(|&at| model.is_closed(at)).collect();
        if !refused_sort(&model, sorted).is_empty() {
            assert!(!locked.is_empty(), "{sorted:?}: nothing is locked");
            refused += 1;
            continue;
        }

        let mut after = model.clone();
        let key = |at: CellPos| ("s1".to_owned(), at.row.index(), at.col.index());
        for at in cells_of(sorted) {
            after.cells.remove(&key(at));
        }
        for at in cells_of(sorted) {
            if let Some(held) = model.cells.get(&key(at)) {
                after.cells.insert(key(place_after(at)), held.clone());
            }
        }

        allowed_with_locks += usize::from(!locked.is_empty());
        for at in locked {
            let now = place_after(at);
            assert!(
                after.is_closed(now),
                "{sorted:?} by {order:?}: {at:?} is open at {now:?}"
            );
        }
    }

    assert!(
        allowed_with_locks > 200 && refused > 200,
        "{allowed_with_locks}, {refused}"
    );
}

/// The document refuses such a cut too. The check says why in words, so it must not
/// miss one.
#[test]
fn a_cut_that_the_document_refuses_has_a_reason_in_words() {
    let mut random = Random(9);
    let sheet_id = SheetId::new("s1").unwrap();
    let scope = ObjectScope::Sheet(sheet_id.clone());
    let (mut made, mut refused) = (0, 0);

    for _ in 0..5_000 {
        let model = random_model(&mut random);
        let source = random_area(&mut random);
        let first = position(random.below(ROW_COUNT), random.below(COLUMN_COUNT));
        let Some(cut) = Cut::new(source, first) else {
            continue;
        };

        let mut document = Document::with_sheets(&["s1"]);
        let put = ObjectChange::Put {
            scope: scope.clone(),
            object: DocumentObject::ProtectedRange(model.protected[0].clone()),
        };
        document
            .change(ObjectChanges::new(vec![put]).unwrap().into())
            .unwrap();
        let moved = MovedCells::cut(&sheet_id, &sheet_id, cut);
        let outcome = document.move_cells(&moved, ObjectChanges::default(), &A1Text);

        let in_words = refused_cut(&model, source, first);
        if let Err(refusal) = outcome {
            assert!(matches!(
                refusal,
                DocumentRefusal::Object(ObjectRefusal::PartsCellsFromLock(_))
            ));
            let lock = model.protected[0].locked_when.as_ref().unwrap().as_str();
            assert!(!in_words.is_empty(), "{source:?} to {first:?}, {lock}");
            refused += 1;
        } else {
            made += 1;
        }
    }

    assert!(
        made > 500 && refused > 500,
        "{made} made, {refused} refused"
    );
}
