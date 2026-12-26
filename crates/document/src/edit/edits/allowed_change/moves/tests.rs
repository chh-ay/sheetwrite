use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::Cut;
use sheetwrite_base::shift::LineMove;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::PartShift;
use sheetwrite_base::shift::Shift;

use crate::address::A1Reference;
use crate::cells::block_area::cells_of;
use crate::cells::formula::a1_text::A1Text;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChange;
use crate::document::object::change::ObjectChanges;
use crate::document::object::refusal::ObjectRefusal;
use crate::document::object::DocumentObject;
use crate::document::tests::Random;
use crate::document::Document;
use crate::document::DocumentRefusal;
use crate::edit::edits::allowed_change::AllowedChange;
use crate::edit::edits::apply::Permissions;
use crate::edit::edits::closed_cells::Asked;
use crate::edit::edits::plan::tests::model::area;
use crate::edit::edits::plan::tests::model::position;
use crate::edit::edits::plan::tests::model::Model;
use crate::edit::edits::plan::tests::model::COLUMN_COUNT;
use crate::edit::edits::plan::tests::model::READS_BY_ROW;
use crate::edit::edits::plan::tests::model::ROW_COUNT;
use crate::edit::edits::target::sheet_of;
use crate::edit::edits::target::Target;
use crate::edit::moved_cells::MovedCells;
use crate::problem::Problem;
use crate::record::from_json;
use crate::table::sort_keys::SortKeys;
use crate::table::sorted_rows::RowOrder;

const ORDERS: &str = r#"{"id":"r1","areas":["A2:C6"],"label":"Orders","lockedWhen":"=$E2=1"}"#;

fn on_data(cells: &str) -> A1Reference {
    A1Reference::read(&format!("Data!{cells}")).unwrap()
}

fn messages(problems: &[Problem]) -> Vec<&str> {
    let list = problems.iter();
    list.map(|problem| problem.message.as_str()).collect()
}

fn area_of(cells: &str) -> Area {
    on_data(cells).areas()[0]
}

fn shift(model: &Model, shift: Shift) -> Vec<Problem> {
    let sheet = sheet_of(model, &on_data("A1")).unwrap();
    let judged = AllowedChange::shift(
        &sheet,
        shift,
        model,
        &Asked::for_edit(&Permissions::default()),
    );
    judged.err().unwrap_or_default()
}

fn cut(model: &Model, source: &str, first: &str) -> Vec<Problem> {
    let cut = Cut::new(area_of(source), area_of(first).first()).unwrap();
    shift(model, Shift::Cut(cut))
}

/// Deletes the cells, and those below move up.
fn delete(model: &Model, cells: &str) -> Vec<Problem> {
    let rows = LineShift::Remove(area_of(cells).lines(Axis::Row));
    let part = PartShift::new(rows, area_of(cells).lines(Axis::Column)).unwrap();
    shift(model, Shift::Part(part))
}

fn sort(model: &Model, rows: Area, order: RowOrder) -> Vec<Problem> {
    let sheet = sheet_of(model, &on_data("A1")).unwrap();
    let target = Target {
        sheet: &sheet,
        area: rows,
    };
    let keys = SortKeys::default();
    let judged = AllowedChange::sort(
        &target,
        order,
        &keys,
        model,
        &Asked::for_edit(&Permissions::default()),
    );
    judged.err().unwrap_or_default()
}

fn sort_down(model: &Model, rows: &str) -> Vec<Problem> {
    let area = area_of(rows);
    let places = (0..area.lines(Axis::Row).count()).rev().collect();
    sort(model, area, RowOrder::from_permutation(places).unwrap())
}

#[test]
fn says_which_rows_and_columns_have_to_stay_together() {
    let model = Model::default()
        .with("s1", (3, 4), "Number(1.0)")
        .protect(ORDERS);

    let cut = |cells: &str| cut(&model, cells, "A7");
    assert_eq!(
        messages(&cut("A2:C3")),
        ["Rows 2 to 3 belong together: column E says whether the protected range Orders locks them."]
    );
    assert_eq!(cut("A2:C3")[0].hint, "Move the whole rows instead.");
    assert_eq!(messages(&cut("A2:E3")), [""; 0]);
    assert_eq!(messages(&cut("D2:D3")), [""; 0]);
    assert_eq!(
        messages(&cut("A4:E4")),
        ["Data!A4:C4 is locked by the protected range Orders, because =$E4=1 is true."]
    );

    let sort = |rows: &str| sort_down(&model, rows);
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

    assert_eq!(delete(&model, "A3:A5")[0].location, Some(on_data("A4")));
}

/// Row 4 is locked.
#[test]
fn whole_lines_take_their_locks_along_and_single_cells_push_no_closed_one() {
    let model = Model::default()
        .with("s1", (3, 4), "Number(1.0)")
        .protect(ORDERS);
    let rows = |first, count| Lines::new(Axis::Row, first, count).unwrap();
    let column_a = Lines::new(Axis::Column, 0, 1).unwrap();
    let in_column_a = |shift| Shift::Part(PartShift::new(shift, column_a).unwrap());
    let locked = ["Data!A4:C4 is locked by the protected range Orders, because =$E4=1 is true."];
    let locked_a = ["Data!A4 is locked by the protected range Orders, because =$E4=1 is true."];

    let insert = LineShift::Insert(rows(3, 1));
    assert_eq!(messages(&shift(&model, Shift::Lines(insert))), [""; 0]);
    assert_eq!(messages(&shift(&model, in_column_a(insert))), locked_a);
    let below = LineShift::Insert(rows(4, 1));
    assert_eq!(messages(&shift(&model, in_column_a(below))), [""; 0]);

    let remove = |first| Shift::Lines(LineShift::Remove(rows(first, 1)));
    assert_eq!(messages(&shift(&model, remove(3))), locked);
    assert_eq!(messages(&shift(&model, remove(2))), [""; 0]);

    let drag = Shift::Lines(LineShift::Move(LineMove::new(rows(3, 1), 1).unwrap()));
    assert_eq!(messages(&shift(&model, drag)), [""; 0]);
    let closed_as_a_whole = ORDERS.replace(r#","lockedWhen":"=$E2=1""#, "");
    let model = Model::default().protect(&closed_as_a_whole);
    assert_eq!(shift(&model, drag).len(), 1);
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
        for (problems, name) in [
            (cut(&model, "A2:C3", "A7"), "a part of the rows"),
            (cut(&model, "A2:F3", "A7"), "whole rows"),
            (sort_down(&model, "A2:F6"), "a sort of whole rows"),
            (delete(&model, "B4"), "one deleted cell"),
        ] {
            assert!(!problems.is_empty(), "{range}: {name}");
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
        let judged_order = RowOrder::from_permutation(order.clone()).unwrap();
        if !sort(&model, sorted, judged_order).is_empty() {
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

        let problems = shift(&model, Shift::Cut(cut));
        if let Err(refusal) = outcome {
            assert!(matches!(
                refusal,
                DocumentRefusal::Object(ObjectRefusal::PartsCellsFromLock(_))
            ));
            let lock = model.protected[0].locked_when.as_ref().unwrap().as_str();
            assert!(!problems.is_empty(), "{source:?} to {first:?}, {lock}");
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

#[test]
fn a_protected_sheet_allows_only_what_it_says_and_keeps_its_locked_cells() {
    let protected = |allowed: &str| Model {
        sheet_protection: Some(from_json(allowed).unwrap()),
        // B2:C4
        unlocked: Some(area((1, 1), (3, 2))),
        ..Model::default()
    };
    let rows = |first, count| Lines::new(Axis::Row, first, count).unwrap();
    let insert = Shift::Lines(LineShift::Insert(rows(2, 1)));
    let remove = Shift::Lines(LineShift::Remove(rows(2, 1)));
    let sheet = "The sheet Data is protected and doesn't allow";

    let nothing = protected("{}");
    assert_eq!(
        messages(&shift(&nothing, insert)),
        [format!("{sheet} inserting rows.")]
    );
    assert_eq!(
        shift(&nothing, remove)[0].message,
        format!("{sheet} deleting rows.")
    );
    assert_eq!(
        delete(&nothing, "B2")[0].message,
        format!("{sheet} inserting or deleting single cells.")
    );
    assert_eq!(
        sort_down(&nothing, "B2:C4")[0].message,
        format!("{sheet} sorting.")
    );

    let model =
        protected(r#"{"allowsInsertingRows":true,"allowsDeletingRows":true,"allowsSorting":true}"#);
    assert_eq!(messages(&shift(&model, insert)), [""; 0]);
    let locked = "Data!A3 is locked, and the sheet Data is protected.";
    assert_eq!(
        messages(&shift(&model, remove)),
        [locked],
        "row 3 has locked cells"
    );
    assert_eq!(messages(&sort_down(&model, "B2:C4")), [""; 0]);
    assert_eq!(sort_down(&model, "A2:C4").len(), 1);
    assert_eq!(messages(&cut(&model, "B2:B2", "C4")), [""; 0]);
    assert_eq!(cut(&model, "B2:B2", "C6").len(), 1);

    let drag = Shift::Lines(LineShift::Move(LineMove::new(rows(2, 1), 4).unwrap()));
    assert_eq!(
        messages(&shift(&model, drag)),
        [format!("{sheet} moving rows or columns.")]
    );
}

#[test]
fn lines_come_and_go_only_around_a_pivot() {
    let model = Model {
        pivot: Some(area((2, 2), (4, 3))),
        ..Model::default()
    };
    let output = ["Data!C3:D5 shows a pivot table."];

    assert_eq!(messages(&cut(&model, "A1:A1", "C3")), output);
    assert_eq!(messages(&cut(&model, "C3:C3", "A1")), output);
    assert_eq!(messages(&delete(&model, "C1")), output);
    assert_eq!(messages(&delete(&model, "A1")), [""; 0]);
    assert_eq!(messages(&sort_down(&model, "A1:F8")), output);
    // Rows 3 to 5. Excel answers the same, except that it deletes the pivot with its rows.
    let rows = |first: u32, count| Lines::new(Axis::Row, first - 1, count).unwrap();
    let drag = |first, to: u32| LineShift::Move(LineMove::new(rows(first, 1), to - 1).unwrap());
    for (lines, is_made) in [
        (LineShift::Insert(rows(3, 1)), true),
        (LineShift::Insert(rows(4, 1)), false),
        (LineShift::Insert(rows(6, 1)), true),
        (LineShift::Remove(rows(3, 1)), false),
        (LineShift::Remove(rows(5, 2)), false),
        (LineShift::Remove(rows(2, 5)), false),
        (LineShift::Remove(rows(1, 2)), true),
        (drag(7, 3), true),
        (drag(7, 4), false),
        (drag(4, 1), false),
    ] {
        let problems = shift(&model, Shift::Lines(lines));
        assert_eq!(problems.is_empty(), is_made, "{lines:?}: {problems:?}");
    }
}
