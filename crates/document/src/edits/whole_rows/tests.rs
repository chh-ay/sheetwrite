use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::{Area, Axis, CellPos, Cut, Row};

use super::{check_cut, check_removal, check_sort};
use crate::address::A1Reference;
use crate::document::tests::Random;
use crate::edits::apply::Permissions;
use crate::edits::plan::tests::model::{
    area, position, Model, COLUMN_COUNT, READS_BY_ROW, ROW_COUNT,
};
use crate::edits::result::Problems;
use crate::edits::target::cells_of;
use crate::formula::a1_text::A1Text;
use crate::ids::{ObjectScope, SheetId};
use crate::moved_cells::MovedCells;
use crate::object::change::{ObjectChange, ObjectChanges};
use crate::object::refusal::ObjectRefusal;
use crate::object::DocumentObject;
use crate::Document;
use crate::DocumentRefusal;

const ORDERS: &str = r#"{"id":"r1","areas":["A2:C6"],"label":"Orders","lockedWhen":"=$E2=1"}"#;

fn on_data(cells: &str) -> A1Reference {
    A1Reference::read(&format!("Data!{cells}")).unwrap()
}

fn messages(problems: &Problems) -> Vec<&str> {
    let list = problems.as_slice().iter();
    list.map(|problem| problem.message.as_str()).collect()
}

#[test]
fn says_which_rows_and_columns_have_to_stay_together() {
    let options = Permissions::default();
    let model = Model::default()
        .with("s1", (3, 4), "Number(1.0)")
        .protect(ORDERS);

    let cut = |cells: &str| check_cut(&on_data(cells), &on_data("A8"), &model, &options);
    assert_eq!(
        messages(&cut("A2:C3")),
        ["Rows 2 to 3 belong together: column E says whether the protected range Orders locks them."]
    );
    assert_eq!(
        cut("A2:C3").as_slice()[0].hint,
        "Move the whole rows instead."
    );
    assert_eq!(messages(&cut("A2:E3")), [""; 0]);
    assert_eq!(messages(&cut("D2:D3")), [""; 0]);
    assert_eq!(
        messages(&cut("A4:E4")),
        ["Data!A4:C4 is locked by the protected range Orders, because =$E4=1 is true."]
    );

    let sort = |rows: &str| check_sort(&on_data(rows), &model, &options);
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

    let removal = check_removal(&on_data("A3:A5"), &model, &options);
    assert_eq!(removal.as_slice()[0].location, Some(on_data("A4")));
}

/// A table, a name and a function can read any cell, so nobody could say which
/// cells have to stay together.
#[test]
fn a_range_whose_lock_does_not_name_its_cells_stays_as_it_is() {
    let options = Permissions::default();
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
        let cut = |cells: &str| check_cut(&on_data(cells), &on_data("A8"), &model, &options);

        for (problems, name) in [
            (cut("A2:C3"), "a part of the rows"),
            (cut("A2:F3"), "whole rows"),
            (
                check_sort(&on_data("A2:F6"), &model, &options),
                "a sort of whole rows",
            ),
            (
                check_removal(&on_data("B4"), &model, &options),
                "one deleted cell",
            ),
        ] {
            assert!(!problems.as_slice().is_empty(), "{range}: {name}");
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
        let rows = A1Reference::new(Some("Data"), sorted);
        let problems = check_sort(&rows, &model, &Permissions::default());
        if !problems.as_slice().is_empty() {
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
            .change_as_this_person(ObjectChanges::new(vec![put]).unwrap().into())
            .unwrap();
        let moved = MovedCells::cut(&sheet_id, &sheet_id, cut);
        let outcome = document.move_cells(&moved, ObjectChanges::default(), &A1Text);

        let named = |cells| A1Reference::new(Some("Data"), cells);
        let options = Permissions::default();
        let problems = check_cut(&named(source), &named(cut.target()), &model, &options);
        if let Err(refusal) = outcome {
            assert!(matches!(
                refusal,
                DocumentRefusal::Object(ObjectRefusal::PartsCellsFromLock(_))
            ));
            let lock = model.protected[0].locked_when.as_ref().unwrap().as_str();
            assert!(
                !problems.as_slice().is_empty(),
                "{source:?} to {first:?}, {lock}"
            );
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
