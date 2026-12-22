use crate::a1_notation::read_written_area;
use crate::{partly_edited_array, Area, CellPos, Col, Row};

fn areas(text: &str) -> Vec<Area> {
    text.split(',')
        .map(|part| read_written_area(part).expect(part))
        .collect()
}

#[test]
fn an_array_is_edited_whole_or_not_at_all() {
    let arrays = areas("D1:D4,F1,H2:I3");

    for (edited, refused) in [
        ("D2", Some("D1:D4")),
        ("A3:Z3", Some("D1:D4")),
        ("D1:D3", Some("D1:D4")),
        ("H3:H9", Some("H2:I3")),
        ("D1:D4", None),
        ("C1:E5", None),
        ("D1:D2,D3:D4", None),
        ("D1:D3,D2:D4", None),
        ("D1:D2,D4", Some("D1:D4")),
        ("H2:H3,I2:I3", None),
        ("H2:I2,I3", Some("H2:I3")),
        ("F1", None),
        ("E1:G1", None),
        ("A1:C4,E1:G9", None),
    ] {
        assert_eq!(
            partly_edited_array(arrays.iter().copied(), &areas(edited)),
            refused.map(|area| areas(area)[0]),
            "{edited}"
        );
    }
}

/// The rule cell by cell, for every pair of areas in a small sheet.
#[test]
fn two_edited_areas_follow_the_rule_of_their_cells() {
    const SIDE: u32 = 4;

    let cell = |row, column| CellPos {
        row: Row::new(row).unwrap(),
        col: Col::new(column).unwrap(),
    };
    let every_area: Vec<Area> = (0..SIDE.pow(4))
        .map(|code| {
            let digit = |place: u32| code / SIDE.pow(place) % SIDE;
            Area::new(cell(digit(0), digit(1)), cell(digit(2), digit(3)))
        })
        .collect();
    let array = Area::new(cell(1, 1), cell(2, 3));

    for &one in &every_area {
        for &other in &every_area {
            let edited = (1..=2)
                .flat_map(|row| (1..=3).map(move |column| (row, column)))
                .filter(|&(row, column)| {
                    one.contains(cell(row, column)) || other.contains(cell(row, column))
                })
                .count();
            let expected = (1..6).contains(&edited).then_some(array);

            assert_eq!(
                partly_edited_array([array], &[one, other]),
                expected,
                "{one:?} {other:?}"
            );
        }
    }
}
