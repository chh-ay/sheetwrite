//! What an undo does beside each kind of change by somebody else.

use super::*;

type Theirs = fn(&mut Workbook);

/// What they do, then A1:A5 and C1:C2 after my undo, and how what I hear begins.
const CHANGES: [(&str, Theirs, [f64; 7], &str); 14] = [
    (
        "value beside",
        |own| write_as_other(own, (4, 0), Content::Number(9.0)),
        [1.0, 2.0, 3.0, 4.0, 9.0, 0.0, 0.0],
        "",
    ),
    (
        "value on one",
        |own| write_as_other(own, (2, 0), Content::Number(9.0)),
        [1.0, 2.0, 9.0, 4.0, 5.0, 0.0, 0.0],
        "Data!A3",
    ),
    (
        "format beside",
        |own| style_as_other(own, 4, 0),
        [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
        "",
    ),
    (
        "format on one",
        |own| style_as_other(own, 2, 0),
        [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
        "",
    ),
    (
        "format on both",
        |own| {
            style_as_other(own, 1, 0);
            style_as_other(own, 2, 0);
        },
        [1.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0],
        "",
    ),
    (
        "cut beside",
        |own| cut_as_other(own, Area::new(at(3, 0), at(4, 0)), at(0, 2)),
        [1.0, 2.0, 3.0, 0.0, 0.0, 4.0, 5.0],
        "",
    ),
    (
        "cut of one",
        |own| cut_as_other(own, Area::new(at(2, 0), at(3, 0)), at(0, 2)),
        [1.0, 2.0, 0.0, 0.0, 5.0, 30.0, 4.0],
        "Data!C1",
    ),
    (
        "cut of both",
        |own| cut_as_other(own, Area::new(at(1, 0), at(2, 0)), at(0, 2)),
        [1.0, 0.0, 0.0, 4.0, 5.0, 20.0, 30.0],
        "Data!C1:C2",
    ),
    (
        "row gone beside",
        |own| remove_row_as_other(own, 4),
        [1.0, 2.0, 3.0, 4.0, 0.0, 0.0, 0.0],
        "",
    ),
    (
        "row gone with one",
        |own| remove_row_as_other(own, 2),
        [1.0, 2.0, 4.0, 5.0, 0.0, 0.0, 0.0],
        "A part of this edit",
    ),
    (
        "rows gone with both",
        |own| {
            remove_row_as_other(own, 1);
            remove_row_as_other(own, 1);
        },
        [1.0, 4.0, 5.0, 0.0, 0.0, 0.0, 0.0],
        "Nothing of this edit is left to undo",
    ),
    (
        "sort beside",
        |own| sort_as_other(own, 3, &[1, 0]),
        [1.0, 2.0, 3.0, 5.0, 4.0, 0.0, 0.0],
        "",
    ),
    (
        "sort with one",
        |own| sort_as_other(own, 2, &[1, 2, 0]),
        [1.0, 2.0, 4.0, 5.0, 30.0, 0.0, 0.0],
        "Data!A3",
    ),
    (
        "sort with both",
        |own| sort_as_other(own, 0, &[4, 3, 2, 1, 0]),
        [5.0, 4.0, 30.0, 20.0, 1.0, 0.0, 0.0],
        "Data!A2:A3",
    ),
];

/// I write 20 and 30 over the 2 and 3 in A2:A3. Somebody else changes cells beside them, one of
/// them, or both. The redo leads back to what was there before the undo.
#[test]
fn what_the_undo_of_two_values_does_beside_each_change() {
    for (name, theirs, expected, told) in CHANGES {
        let mut workbook = empty();
        set_style(&mut workbook, "Data!D8", BOLD);
        write(&mut workbook, "Data!A1:A5", "[[1],[2],[3],[4],[5]]");
        write(&mut workbook, "Data!A2:A3", "[[20],[30]]");
        theirs(&mut workbook);
        let values = |own: &Workbook| {
            let places = [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (0, 2), (1, 2)];
            places.map(|(row, column)| number(own, 0, row, column))
        };
        let styles =
            |own: &Workbook| [0, 1, 2, 3, 4].map(|row| own.store().cell_style_id(0, row, 0));
        let before = (values(&workbook), styles(&workbook));

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(
            (values(&workbook), styles(&workbook)),
            (expected, before.1),
            "{name}"
        );
        let told_one_by_one = undone.problems.iter().map(|own| match &own.location {
            Some(place) => place.to_string(),
            None => own.message.clone(),
        });
        let heard = told_one_by_one.collect::<Vec<_>>().join(", ");
        assert!(
            heard.starts_with(told) && heard.is_empty() == told.is_empty(),
            "{name}: {heard}"
        );
        let is_made = expected != before.0;
        assert_eq!(undone.status == EditStatus::Changed, is_made, "{name}");

        assert_eq!(workbook.can_redo(), is_made, "{name}");
        workbook.redo(&UndoOptions::default());
        assert_eq!(
            (values(&workbook), styles(&workbook)),
            before,
            "{name}, redo"
        );
    }
}

/// I make an edit, somebody puts an object at `at`, and I take my edit back.
/// `held`: the undo isn't made. `out`: my old value stays out. `made`: all of it comes back.
#[test]
fn what_an_undo_does_beside_each_kind_of_object() {
    let in_row = r#"{"action":"insertCells","target":"Data!2:2"}"#;
    let push = r#"{"action":"insertCells","target":"Data!A2:B2","shift":"down"}"#;
    let cut = r#"{"action":"moveCells","source":"Data!C1:D2","startCell":"Data!A2"}"#;
    let clear = r#"{"action":"clearCells","target":"Data!A1:B3"}"#;
    let restored = r#"{"action":"deleteCells","target":"Data!2:2"}"#;
    let kinds = ["merge", "table", "conditionalFormat", "link"];
    for (mine, at, expected) in [
        // The rows of a table are its header and at least one more, so it ends below mine.
        (in_row, "A2:B2", ["held", "", "held", "held"]),
        (in_row, "A1:B3", ["made", "made", "made", "made"]),
        (in_row, "A3:B4", ["made", "made", "made", "made"]),
        (push, "A2:B3", ["held", "held", "held", "held"]),
        (push, "C2:D3", ["made", "made", "made", "made"]),
        (cut, "A2:B3", ["held", "held", "held", "held"]),
        (cut, "A4:B5", ["made", "made", "made", "made"]),
        (clear, "A1:B3", ["out", "out", "made", "made"]),
        (restored, "A1:B2", ["out", "made", "made", "made"]),
    ] {
        for (kind, expected) in kinds.into_iter().zip(expected) {
            if expected.is_empty() {
                continue;
            }
            let mut workbook = empty();
            write(&mut workbook, "Data!A1:B3", "[[1,2],[3,4],[5,6]]");
            make(&mut workbook, mine);
            let json = match kind {
                "merge" => format!(r#"{{"id":"o9","area":"{at}"}}"#),
                "table" => format!(
                    r#"{{"id":"o9","name":"Theirs","area":"{at}",
                    "columns":[{{"id":"a","name":"a"}},{{"id":"b","name":"b"}}]}}"#
                ),
                "conditionalFormat" => format!(
                    r#"{{"id":"o9","areas":["{at}"],"priority":1,
                    "condition":{{"formula":"=TRUE"}}}}"#
                ),
                _ => format!(
                    r#"{{"id":"o9","areas":["{at}"],"target":{{"web":"https://example.com"}}}}"#
                ),
            };
            put_as_other(&mut workbook, kind, &json);

            let undone = workbook.undo(&UndoOptions::default());

            let outcome = match (undone.status, undone.problems.is_empty()) {
                (EditStatus::Refused, _) => "held",
                (_, false) => "out",
                (_, true) => "made",
            };
            let after = workbook.store().sheet_objects(0, kind);
            let is_there = after.is_some_and(|own| own.contains("o9"));
            assert_eq!(
                (outcome, is_there),
                (expected, true),
                "{mine}, {kind} on {at}: {undone:?}"
            );
        }
    }
}
