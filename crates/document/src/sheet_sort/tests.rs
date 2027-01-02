use sheetwrite_base::{Axis, LineMove, LineShift, Lines, PartShift, Shift};

use super::SheetSort;
use crate::record::{from_json, to_json};

/// The rows 3 to 8 in the columns B to E, sorted by D and then by C.
const SORT: &str = r#"{"area":"B3:E8","keys":[
    {"column":"D","by":{"value":{}},"isDescending":true},{"column":"C","by":{"value":{}}}]}"#;

fn sort() -> SheetSort {
    from_json(SORT).unwrap()
}

fn lines(axis: Axis, first: u32, count: u32) -> Lines {
    Lines::new(axis, first - 1, count).unwrap()
}

/// The area and the columns of the keys.
fn shown(sort: &SheetSort) -> String {
    let columns = sort.keys().as_slice().iter().map(|key| key.column);
    let keys: Vec<_> = columns.map(|column| to_json(&column)).collect();
    format!("{} {}", to_json(&sort.area()), keys.join(" ")).replace('"', "")
}

#[test]
fn a_sort_follows_its_rows_and_columns_and_goes_with_a_key() {
    let insert = |axis, first| Shift::Lines(LineShift::Insert(lines(axis, first, 1)));
    let remove = |axis, first, count| Shift::Lines(LineShift::Remove(lines(axis, first, count)));
    let moved = |from: u32, to: u32| {
        let column = lines(Axis::Column, from, 1);
        Shift::Lines(LineShift::Move(LineMove::new(column, to - 1).unwrap()))
    };
    let up = |first: u32, last: u32| {
        let across = Lines::between(Axis::Column, first - 1, last - 1).unwrap();
        let row = LineShift::Remove(lines(Axis::Row, 1, 1));
        Shift::Part(PartShift::new(row, across).unwrap())
    };

    for (name, shift, expected) in [
        ("row above", insert(Axis::Row, 1), Some("B4:E9 D C")),
        ("row inside", insert(Axis::Row, 5), Some("B3:E9 D C")),
        ("no row 2", remove(Axis::Row, 2, 1), Some("B2:E7 D C")),
        ("no rows", remove(Axis::Row, 3, 6), None),
        ("column before", insert(Axis::Column, 1), Some("C3:F8 E D")),
        ("column inside", insert(Axis::Column, 4), Some("B3:F8 E C")),
        ("no column E", remove(Axis::Column, 5, 1), Some("B3:D8 D C")),
        ("no first key", remove(Axis::Column, 4, 1), None),
        ("no second key", remove(Axis::Column, 3, 1), None),
        ("key out of the area", moved(4, 10), None),
        ("first key before the area", moved(4, 2), None),
        ("keys change places", moved(3, 4), Some("B3:E8 C D")),
        ("all cells up", up(1, 6), Some("B2:E7 D C")),
        ("some cells up", up(2, 3), Some("B3:E8 D C")),
    ] {
        let after = sort().after_shift(shift);
        assert_eq!(after.as_ref().map(shown).as_deref(), expected, "{name}");
    }
}

#[test]
fn a_sort_has_a_key_and_each_one_in_its_area() {
    for refused in [
        r#"{"area":"B3:E8","keys":[]}"#,
        r#"{"area":"B3:E8","keys":[{"column":"F","by":{"value":{}}}]}"#,
    ] {
        assert!(from_json::<SheetSort>(refused).is_err(), "{refused}");
    }
}
