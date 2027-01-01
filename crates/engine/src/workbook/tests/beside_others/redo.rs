//! A redo that moves cells is made exactly as its edit was, or refused when somebody has changed
//! what it changes.

use super::*;

const DELETE_ROWS_3_AND_4: &str = r#"{"action":"deleteCells","target":"Data!3:4"}"#;

fn objects(workbook: &Workbook, object_type: &str) -> String {
    let objects = workbook.store().sheet_objects(0, object_type);
    objects.unwrap_or_default()
}

/// Each cell with its formula or its value, and the table.
pub(super) fn whole_sheet(workbook: &Workbook) -> Vec<String> {
    let places = (0..8).flat_map(|row| (0..4).map(move |column| (row, column)));
    let cells = places.map(|(row, column)| {
        let cell = workbook.store().get_cell(0, row, column);
        let value = cell.string().unwrap_or_else(|| cell.num().to_string());
        format!("{}{value}", formula(workbook, row, column))
    });
    cells.chain([objects(workbook, "table")]).collect()
}

fn with_numbers_in_d() -> Workbook {
    let mut workbook = empty();
    write(&mut workbook, "Data!D1:D6", "[[1],[2],[7],[4],[5],[6]]");
    workbook
}

#[test]
fn a_redo_is_refused_when_somebody_has_cut_a_cell_out_of_its_rows() {
    for is_edited_before_the_undo in [false, true] {
        let mut workbook = with_numbers_in_d();
        write(&mut workbook, "Data!B2", r#"[[{"formula":"=D3"}]]"#);
        let rule =
            r#"{"id":"c1","areas":["A1:A2"],"priority":1,"condition":{"formula":"=$D$3>5"}}"#;
        put_as_other(&mut workbook, "conditionalFormat", rule);
        make(&mut workbook, DELETE_ROWS_3_AND_4);
        if is_edited_before_the_undo {
            insert_row_as_other(&mut workbook, 5);
        }
        workbook.undo(&UndoOptions::default());

        cut_as_other(&mut workbook, Area::new(at(2, 3), at(2, 3)), at(7, 2));
        let before = whole_sheet(&workbook);
        let rules = objects(&workbook, "conditionalFormat");
        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(redone.status, EditStatus::Refused, "{redone:?}");
        assert_eq!(codes(&redone), [ProblemCode::ChangedByOther]);
        assert_eq!(whole_sheet(&workbook), before);
        assert_eq!(objects(&workbook, "conditionalFormat"), rules);
    }
}

#[test]
fn a_second_undo_gives_what_the_first_one_gave() {
    for edits in [
        DELETE_ROWS_3_AND_4,
        r#"{"action":"writeCells","target":"Data!D3","values":[[70]]},
            {"action":"deleteCells","target":"Data!3:3"}"#,
        r#"{"action":"writeCells","target":"Data!D1","values":[[70]]},
            {"action":"deleteCells","target":"Data!3:3"}"#,
        r#"{"action":"insertCells","target":"Data!3:3"},
            {"action":"writeCells","target":"Data!D3","values":[[70]]}"#,
        r#"{"action":"deleteCells","target":"Data!B:B"}"#,
        r#"{"action":"moveCells","source":"Data!D3","startCell":"Data!D5"}"#,
    ] {
        let mut workbook = with_table();
        write(&mut workbook, "Data!D1:D6", "[[1],[2],[7],[4],[5],[6]]");
        write(&mut workbook, "Data!B2:B3", "[[8],[9]]");
        write(
            &mut workbook,
            "Data!C1:C2",
            r#"[[{"formula":"=D3"}],[{"formula":"=B3+D5"}]]"#,
        );
        write(
            &mut workbook,
            "Data!D7",
            r#"[[{"formula":"=SUM(Sales[Count])"}]]"#,
        );
        let before = whole_sheet(&workbook);
        make(&mut workbook, edits);
        let edited = whole_sheet(&workbook);

        for _ in 0..2 {
            workbook.undo(&UndoOptions::default());
            assert_eq!(whole_sheet(&workbook), before, "undo of {edits}");
            workbook.redo(&UndoOptions::default());
            assert_eq!(whole_sheet(&workbook), edited, "redo of {edits}");
        }
    }
}

/// The rules after an edit, and after its undo and redo.
fn rules_edited_and_redone(
    object_type: &str,
    condition: &str,
    edit: &str,
    has_others: bool,
) -> [String; 2] {
    let mut workbook = with_numbers_in_d();
    for (id, area) in [("r1", "B2:B3"), ("r2", "D2:D3")] {
        let rule = format!(r#"{{"id":"{id}","areas":["{area}"],{condition}}}"#);
        put_as_other(&mut workbook, object_type, &rule);
    }
    make(&mut workbook, edit);
    let edited = objects(&workbook, object_type);

    workbook.undo(&UndoOptions::default());
    if has_others {
        write_as_other(&mut workbook, (7, 0), Content::Number(1.0));
    }
    workbook.redo(&UndoOptions::default());
    [edited, objects(&workbook, object_type)]
}

/// A move joins rules that are equal by then: one takes the cells of the other, which goes.
#[test]
fn equal_rules_keep_all_of_their_cells_in_a_redo() {
    let decimal = r#""alert":{"style":"stop"},"condition":{"decimal":{"compare":{"less":"=9"}}}"#;
    let format = r#""priority":1,"condition":{"formula":"=TRUE"}"#;
    for (object_type, condition) in [("validationRule", decimal), ("conditionalFormat", format)] {
        for edit in [
            r#"{"action":"deleteCells","target":"Data!1:1"}"#,
            r#"{"action":"insertCells","target":"Data!4:4"}"#,
        ] {
            for has_others in [false, true] {
                let [edited, redone] =
                    rules_edited_and_redone(object_type, condition, edit, has_others);
                assert_eq!(redone, edited, "{edit}, others: {has_others}");
            }
        }
    }
}

/// My insert joins both rules. After its undo, somebody changes or removes one of them.
#[test]
fn a_redo_loses_no_rule_when_somebody_has_changed_one_of_two_equal_ones() {
    let changed = r#""priority":1,"condition":{"formula":"=FALSE"}"#;
    let format = r#""priority":1,"condition":{"formula":"=TRUE"}"#;
    for (id, is_removed, kept) in [
        ("r1", false, "D2:D3"),
        ("r1", true, "D2:D3"),
        ("r2", false, "B2:B3"),
        ("r2", true, "B2:B3"),
    ] {
        let mut workbook = with_numbers_in_d();
        for (id, area) in [("r1", "B2:B3"), ("r2", "D2:D3")] {
            let rule = format!(r#"{{"id":"{id}","areas":["{area}"],{format}}}"#);
            put_as_other(&mut workbook, "conditionalFormat", &rule);
        }
        make(
            &mut workbook,
            r#"{"action":"insertCells","target":"Data!4:4"}"#,
        );
        workbook.undo(&UndoOptions::default());
        if is_removed {
            remove_as_other(&mut workbook, "conditionalFormat", id);
        } else {
            let area = if id == "r1" { "B2:B3" } else { "D2:D3" };
            let rule = format!(r#"{{"id":"{id}","areas":["{area}"],{changed}}}"#);
            put_as_other(&mut workbook, "conditionalFormat", &rule);
        }

        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(redone.status, EditStatus::Refused, "{id}, {is_removed}");
        let rules = objects(&workbook, "conditionalFormat");
        let count = rules.matches(r#""id""#).count();
        assert!(rules.contains(kept), "{id}, {is_removed}: {rules}");
        assert_eq!(count, if is_removed { 1 } else { 2 }, "{rules}");
    }
}

fn remove_as_other(workbook: &mut Workbook, object_type: &str, id: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"s1","remove":"{id}"}}]"#);
    let removed: ObjectChanges = from_json(&change).unwrap();
    let change = Change::Document(DocumentChanges::from(removed));
    workbook.make_confirmed(vec![change]).unwrap();
}

/// They make it while my rows 5 and 6 are in, so it can begin or end there.
#[test]
fn an_object_at_the_edge_of_my_rows_has_its_cells_again_after_a_redo() {
    let rule = r#""priority":1,"condition":{"formula":"=TRUE"}"#;
    for area in ["B3:B4", "B3:B5", "B3:B6", "B5:B8", "B6:B8"] {
        for (object_type, object) in [
            ("merge", format!(r#"{{"id":"m9","area":"{area}"}}"#)),
            (
                "conditionalFormat",
                format!(r#"{{"id":"c9","areas":["{area}"],{rule}}}"#),
            ),
        ] {
            let mut workbook = empty();
            make(
                &mut workbook,
                r#"{"action":"insertCells","target":"Data!5:6"}"#,
            );
            put_as_other(&mut workbook, object_type, &object);

            workbook.undo(&UndoOptions::default());
            write_as_other(&mut workbook, (7, 3), Content::Number(1.0));
            workbook.redo(&UndoOptions::default());

            let redone = objects(&workbook, object_type);
            assert!(redone.contains(&format!("\"{area}\"")), "{area}: {redone}");
        }
    }
}

/// My edit had extended the rule over its new rows.
#[test]
fn a_redo_is_refused_when_somebody_has_pushed_a_rule_that_it_extends() {
    let mut workbook = empty();
    let rule = r#"{"id":"c1","areas":["B3:B4"],"priority":1,"condition":{"formula":"=TRUE"}}"#;
    put_as_other(&mut workbook, "conditionalFormat", rule);
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!5:6"}"#,
    );
    workbook.undo(&UndoOptions::default());
    push_down_as_other(&mut workbook, 2, 1);
    let rules = objects(&workbook, "conditionalFormat");
    assert!(rules.contains("B5:B6"), "{rules}");

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Refused, "{redone:?}");
    assert_eq!(objects(&workbook, "conditionalFormat"), rules);
}

/// The deletion alone makes the rule shorter, so the redo writes nothing of it.
#[test]
fn a_redo_shortens_a_rule_as_somebody_has_made_it_since() {
    let mut workbook = empty();
    let rule = r#"{"id":"c1","areas":["B2:B8"],"priority":1,"condition":{"formula":"=TRUE"}}"#;
    put_as_other(&mut workbook, "conditionalFormat", rule);
    make(
        &mut workbook,
        r#"{"action":"deleteCells","target":"Data!3:3"}"#,
    );
    workbook.undo(&UndoOptions::default());
    push_down_as_other(&mut workbook, 6, 1);

    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
    let rules = objects(&workbook, "conditionalFormat");
    assert!(rules.contains("B2:B9"), "{rules}");
}

/// My rows 5 and 6 extend the rule on B3:B4, and there is one on all of column A.
#[test]
fn a_redo_is_made_when_others_have_worked_beside_what_it_changes() {
    let others: [(&str, fn(&mut Workbook), &str); 6] = [
        ("nothing", |_| {}, "B3:B6"),
        (
            "typed",
            |own| write_as_other(own, (3, 1), Content::Number(1.0)),
            "B3:B6",
        ),
        ("row above", |own| insert_row_as_other(own, 0), "B4:B7"),
        (
            "row right above",
            |own| insert_row_as_other(own, 2),
            "B4:B7",
        ),
        ("row below", |own| insert_row_as_other(own, 8), "B3:B6"),
        (
            "rule elsewhere",
            |own| {
                let rule = r#"{"id":"c9","areas":["D1:D2"],"priority":9,
                    "condition":{"formula":"=TRUE"}}"#;
                put_as_other(own, "conditionalFormat", rule);
            },
            "B3:B6",
        ),
    ];
    for (name, theirs, area) in others {
        let mut workbook = empty();
        for (id, area, priority) in [("c1", "B3:B4", 1), ("c2", "A:A", 2)] {
            let rule = format!(
                r#"{{"id":"{id}","areas":["{area}"],"priority":{priority},
                "condition":{{"formula":"=FALSE"}}}}"#
            );
            put_as_other(&mut workbook, "conditionalFormat", &rule);
        }
        make(
            &mut workbook,
            r#"{"action":"insertCells","target":"Data!5:6"}"#,
        );
        workbook.undo(&UndoOptions::default());
        theirs(&mut workbook);

        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(redone.status, EditStatus::Changed, "{name}: {redone:?}");
        assert_eq!(redone.problems, [], "{name}");
        let rules = objects(&workbook, "conditionalFormat");
        assert!(rules.contains(&format!("\"{area}\"")), "{name}: {rules}");
    }
}

#[test]
fn a_refused_redo_takes_the_later_ones_with_it() {
    let mut workbook = with_numbers_in_d();
    write(&mut workbook, "Data!A1", "[[1]]");
    make(&mut workbook, DELETE_ROWS_3_AND_4);
    write(&mut workbook, "Data!A2", "[[2]]");
    for _ in 0..3 {
        workbook.undo(&UndoOptions::default());
    }
    cut_as_other(&mut workbook, Area::new(at(2, 3), at(2, 3)), at(7, 2));

    let first = workbook.redo(&UndoOptions::default());
    assert_eq!(first.status, EditStatus::Changed, "{first:?}");
    let second = workbook.redo(&UndoOptions::default());

    assert_eq!(second.status, EditStatus::Refused);
    let last = second.problems.last().unwrap();
    assert!(last.message.contains("later steps to redo"), "{second:?}");
    assert!(!workbook.can_redo());
    assert_eq!(number(&workbook, 0, 0, 0), 1.0);
    workbook.undo(&UndoOptions::default());
    assert_eq!(number(&workbook, 0, 0, 0), 0.0);
}

/// The new rows belong to the rule above them, wherever somebody has pushed it.
#[test]
fn a_redo_extends_a_rule_where_it_is_by_now() {
    let mut workbook = empty();
    let rule = r#"{"id":"c1","areas":["B4:B5"],"priority":1,"condition":{"formula":"=TRUE"}}"#;
    put_as_other(&mut workbook, "conditionalFormat", rule);
    make(
        &mut workbook,
        r#"{"action":"insertCells","target":"Data!5:6"}"#,
    );
    workbook.undo(&UndoOptions::default());
    insert_row_as_other(&mut workbook, 0);

    workbook.redo(&UndoOptions::default());

    let rules = objects(&workbook, "conditionalFormat");
    assert!(rules.contains("B5:B8"), "{rules}");
}

#[test]
fn a_redo_deletes_no_row_that_somebody_has_written_into_since() {
    let mut workbook = with_numbers_in_d();
    make(&mut workbook, DELETE_ROWS_3_AND_4);
    workbook.undo(&UndoOptions::default());

    write_as_other(&mut workbook, (2, 3), Content::Number(99.0));
    let before = whole_sheet(&workbook);
    let redone = workbook.redo(&UndoOptions::default());

    assert_eq!(codes(&redone), [ProblemCode::ChangedByOther]);
    assert_eq!(whole_sheet(&workbook), before);
}
