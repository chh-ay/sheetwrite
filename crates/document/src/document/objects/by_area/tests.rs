use sheetwrite_base::place::Area;
use sheetwrite_base::place::Axis;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::place::Col;
use sheetwrite_base::place::Lines;
use sheetwrite_base::place::Row;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::{IdsByArea, PlacedArea};
use crate::cells::formula::a1_text::A1Text;
use crate::document::ids::ObjectId;
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::object::change::ObjectChanges;
use crate::document::object::DocumentObject;
use crate::document::object_type::ObjectType;
use crate::document::tests::Random;
use crate::document::Document;
use crate::edit::moved_cells::MovedCells;

fn area(first: (u32, u32), last: (u32, u32)) -> Area {
    let cell = |(row, column)| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };

    Area::new(cell(first), cell(last))
}

/// Mostly small, some as tall as a list, whole rows and whole columns.
fn random_area(random: &mut Random) -> Area {
    let (row, column) = (random.below(60), random.below(12));
    let (last_row, last_column) = (Axis::Row.length() - 1, Axis::Column.length() - 1);

    match random.below(8) {
        0 => area((0, column), (last_row, column + random.below(3))),
        1 => area((row, 0), (row, last_column)),
        2 => area((row, column), (row + random.below(5_000), column)),
        3 => area((0, column), (last_row - 1, column)),
        _ => area(
            (row, column),
            (row + random.below(4), column + random.below(4)),
        ),
    }
}

fn a1(cells: Area) -> String {
    let letters = |column: Col| {
        let mut number = column.index() + 1;
        let mut text = String::new();
        while number > 0 {
            number -= 1;
            text.insert(0, char::from(b'A' + u8::try_from(number % 26).unwrap()));
            number /= 26;
        }
        text
    };
    let (first, last) = (cells.first(), cells.last());
    let is_whole = |axis: Axis| cells.lines(axis).count() == axis.length();
    let place = |cell: CellPos| {
        let mut text = String::new();
        if !is_whole(Axis::Column) {
            text.push_str(&letters(cell.col));
        }
        if !is_whole(Axis::Row) {
            text.push_str(&(cell.row.index() + 1).to_string());
        }
        text
    };

    if first == last {
        place(first)
    } else {
        format!("{}:{}", place(first), place(last))
    }
}

/// Puts one link, or several at once, which goes another way through the list.
fn put_links(document: &mut Document, random: &mut Random) {
    let count = 1 + random.below(3) * 4;
    let first_id = random.below(20);
    let puts: Vec<_> = (0..count)
        .map(|number| {
            // No id twice.
            let id = (first_id + number * 3) % 20;
            // The areas of one link don't overlap.
            let mut own: Vec<Area> = Vec::new();
            for _ in 0..=random.below(3) {
                let next = random_area(random);
                own.extend((!own.iter().any(|other| other.intersects(next))).then_some(next));
            }
            let areas: Vec<_> = own.into_iter().map(|cells| format!("\"{}\"", a1(cells))).collect();
            format!(
                r#"{{"type":"link","sheetId":"s1","put":{{"id":"l{id}","areas":[{}],"target":{{"name":"N"}}}}}}"#,
                areas.join(",")
            )
        })
        .collect();

    document
        .change_from_json(&format!("[{}]", puts.join(",")))
        .unwrap();
}

/// One of them may not be there.
fn remove_a_link(document: &mut Document, random: &mut Random) {
    let id = random.below(20);
    let removal = format!(r#"[{{"type":"link","sheetId":"s1","remove":"l{id}"}}]"#);
    _ = document.change_from_json(&removal);
}

fn shift_rows(document: &mut Document, random: &mut Random) {
    let sheet_id = SheetId::new("s1").unwrap();
    let lines = Lines::new(Axis::Row, random.below(50), 1 + random.below(3)).unwrap();
    let shift =
        [LineShift::Insert(lines), LineShift::Remove(lines)][usize::from(random.below(2) == 0)];

    let moved = MovedCells::on_sheet(&sheet_id, Shift::Lines(shift));
    document
        .move_objects(&moved, ObjectChanges::default(), &A1Text)
        .unwrap();
}

fn is_on(object: &DocumentObject, cells: Area) -> bool {
    let DocumentObject::Link(link) = object else {
        return false;
    };

    link.areas
        .as_slice()
        .iter()
        .any(|own| own.intersects(cells))
}

/// Links can have several areas, and can lie on each other.
#[test]
fn finds_what_a_look_at_every_object_finds() {
    let mut random = Random(5);
    let scope = ObjectScope::Sheet(SheetId::new("s1").unwrap());
    let mut found_count = 0;

    for _ in 0..60 {
        let mut document = Document::with_sheets(&["s1"]);
        for _ in 0..25 {
            put_links(&mut document, &mut random);
            match random.below(4) {
                0 => remove_a_link(&mut document, &mut random),
                1 => shift_rows(&mut document, &mut random),
                _ => {}
            }

            let cells = random_area(&mut random);
            let all = document.objects().iter(&scope, ObjectType::Link);
            let expected: Vec<&ObjectId> = all
                .filter(|link| is_on(link, cells))
                .map(DocumentObject::id)
                .collect();
            let met = document
                .objects()
                .meeting(&scope, ObjectType::Link, &[cells]);
            let found: Vec<_> = met.iter().map(|object| object.id()).collect();

            assert_eq!(found, expected, "{}", a1(cells));
            found_count += found.len();
        }
    }

    assert!(found_count > 1_000);
}

/// Counted in entries that a question looks at, with 20 areas of whole columns.
#[test]
fn a_question_doesnt_cost_what_is_elsewhere() {
    let looked_at = [1_600, 3_200, 6_400].map(|count: u32| {
        let small = (0..count).map(|number| {
            let row = number * 3;
            area((row, number % 40), (row + 1, number % 40 + 1))
        });
        let whole = (0..20).map(|column| area((0, column), (Axis::Row.length() - 1, column)));
        let id = ObjectId::new("a").unwrap();
        let placed: Vec<_> = small
            .chain(whole)
            .map(|own| PlacedArea::new(own, &id))
            .collect();

        let mut near_count = 0;
        IdsByArea::of_placed(&placed).near(area((count, 5), (count, 5)), &mut |_| near_count += 1);
        near_count
    });

    assert!(looked_at[2] < 10, "{looked_at:?}");
}
