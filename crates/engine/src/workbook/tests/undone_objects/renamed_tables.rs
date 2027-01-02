//! I delete cells, somebody else gives a table, a column or a defined name another name, and I
//! undo.

use sheetwrite_document::{edits_from_json, EditOptions};

use super::their_fields::sent_after;
use super::*;

/// The formulas read two tables whose columns have the same names.
fn start() -> Workbook {
    let mut workbook = with(
        "table",
        r#"{"id":"t1","name":"Sales","area":"A1:C3","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Twice"}]}"#,
    );
    for object in [
        r#"{"type":"table","sheetId":"s1","put":{"id":"t2","name":"Other","area":"A5:B7","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"}]}}"#,
        r#"{"type":"name","put":{"id":"n1","name":"Total","target":{"formula":"=SUM(Sales[Units])"}}}"#,
    ] {
        let answer = workbook
            .store
            .bound()
            .change_objects(&format!("[{object}]"));
        assert!(!answer.contains("\"code\""), "{answer}");
    }

    for (target, values) in [
        ("A1:B3", r#"[["Item","Units"],["a",8],["b",9]]"#),
        ("A5:B7", r#"[["Item","Units"],["c",1],["d",2]]"#),
        ("C1", r#"[["Twice"]]"#),
        (
            "C2:C3",
            r#"[[{"formula":"=[@Units]*2"}],[{"formula":"=[@Units]*2"}]]"#,
        ),
        (
            "D1:D3",
            r#"[[{"formula":"=SUM(Sales[Units])"}],[{"formula":"=COUNTA(Sales)"}],[{"formula":"=Total+1"}]]"#,
        ),
        ("D5", r#"[[{"formula":"=SUM(Other[Units])"}]]"#),
        (
            "D8",
            r#"[[{"formula":"=SUM(Sales[Units])-SUM(Other[Units])"}]]"#,
        ),
    ] {
        write(&mut workbook, &format!("Data!{target}"), values);
    }
    workbook
}

/// Every formula with its value. That of the defined name shows in D3.
fn formulas(workbook: &Workbook) -> Vec<String> {
    let store = workbook.store();
    let places = (0..8).flat_map(|row| (0..4).map(move |column| (row, column)));
    let formulas = places.filter_map(|(row, column)| {
        let text = formula_text(store, 0, row, column);
        let cell = store.get_cell(0, row, column);
        (!text.is_empty()).then(|| format!("{text} {} {:?}", cell.num(), cell.string()))
    });
    formulas.collect()
}

fn rename(id: &str, name: &str) -> String {
    format!(
        r#"{{"action":"setObject","sheetName":"Data","type":"table","id":"{id}","object":{{"name":"{name}"}}}}"#
    )
}

/// Nobody names these formulas in the edit, and some change without a move beside them.
#[test]
fn what_others_write_over_a_formula_that_changed_along_stays() {
    for (mine, place, cell) in [
        (
            r#"{"action":"tableToCells","name":"Sales"}"#.to_owned(),
            "D1",
            (0, 3),
        ),
        (rename("t1", "Orders"), "D2", (1, 3)),
        (
            r#"{"action":"writeCells","target":"Data!B1","values":[["Count"]]}"#.to_owned(),
            "D1",
            (0, 3),
        ),
        (
            r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:A3"}"#.to_owned(),
            "D1",
            (0, 3),
        ),
        (
            r#"{"action":"moveCells","source":"Data!A1:C3","startCell":"Data!A5"}"#.to_owned(),
            "D5",
            (4, 3),
        ),
        (delete("8:8"), "D1", (0, 3)),
    ] {
        for content in [r#""theirs""#, "7"] {
            let theirs = format!(
                r#"{{"action":"writeCells","target":"Data!{place}","values":[[{content}]]}}"#
            );
            let mut workbook = start();
            make(&mut workbook, &mine);
            let sent = sent_after(start(), &mine, &theirs);
            workbook.make_confirmed(sent).unwrap();
            let held = |workbook: &Workbook| {
                let store = workbook.store();
                let own = store.get_cell(0, cell.0, cell.1);
                let text = formula_text(store, 0, cell.0, cell.1);
                (text, own.string(), own.num())
            };
            let with_theirs = held(&workbook);

            let undone = workbook.undo(&UndoOptions::default());

            assert_eq!(
                held(&workbook),
                with_theirs,
                "{mine} | {theirs}: {undone:?}"
            );
        }
    }
}

/// The second undo is that of a redo, which has saved its formulas itself.
#[test]
fn an_undo_after_a_redo_has_the_names_of_now() {
    let orders = rename("t1", "Orders");
    let mut alone = start();
    make(&mut alone, &orders);

    for mine in [delete("3:3"), delete("B:B"), pull("A3:C3", "up")] {
        let mut workbook = start();
        make(&mut workbook, &mine);
        workbook.undo(&UndoOptions::default());
        workbook.redo(&UndoOptions::default());
        let sent = sent_after(start(), &mine, &orders);
        workbook.make_confirmed(sent).unwrap();

        let undone = workbook.undo(&UndoOptions::default());

        assert_eq!(formulas(&workbook), formulas(&alone), "{mine}: {undone:?}");
    }
}

/// The table can only be cut there again together with the other one's leaving, and the name
/// that reads the other one changes with it.
#[test]
fn a_table_is_pasted_over_another_one_again() {
    let mut workbook = start();
    let gone = r#"[{"type":"name","put":{"id":"n2","name":"Gone","target":{"formula":"=SUM(Other[Units])"}}}]"#;
    let answer = workbook.store.bound().change_objects(gone);
    assert!(!answer.contains("\"code\""), "{answer}");
    write(&mut workbook, "Data!D4", r#"[[{"formula":"=Gone+1"}]]"#);
    let before = formulas(&workbook);
    make(
        &mut workbook,
        r#"{"action":"moveCells","source":"Data!A1:C3","startCell":"Data!A5"}"#,
    );
    let pasted = (formulas(&workbook), objects(&workbook, "name"));

    for turn in 1..=2 {
        workbook.undo(&UndoOptions::default());
        assert_eq!(formulas(&workbook), before, "undo {turn}");
        let redone = workbook.redo(&UndoOptions::default());
        assert_eq!(redone.status, EditStatus::Changed, "{redone:?}");
        let now = (formulas(&workbook), objects(&workbook, "name"));
        assert_eq!(now, pasted, "redo {turn}");
    }
}

/// The second edit renames what the first one has saved formulas of.
#[test]
fn two_edits_of_one_step_take_back_their_own_names() {
    for theirs in [None, Some(rename("t1", "Orders"))] {
        let mut alone = start();
        if let Some(edit) = &theirs {
            make(&mut alone, edit);
        }

        let mut workbook = start();
        let first = make(&mut workbook, &delete("8:8"));
        let header = r#"[{"action":"writeCells","target":"Data!B1","values":[["Mine"]]}]"#;
        let options = EditOptions {
            completes: Some(first.version),
            ..EditOptions::default()
        };
        workbook.edit(edits_from_json(header).unwrap(), &options);
        if let Some(edit) = &theirs {
            let sent = sent_after(start(), &delete("8:8"), edit);
            workbook.make_confirmed(sent).unwrap();
        }

        let undone = workbook.undo(&UndoOptions::default());
        let expected = formulas(&alone);
        assert_eq!(formulas(&workbook), expected, "{theirs:?}: {undone:?}");
    }
}

#[test]
fn formulas_that_come_back_have_the_names_of_now() {
    let header = |cell: &str, name: &str| {
        format!(r#"{{"action":"writeCells","target":"Data!{cell}","values":[["{name}"]]}}"#)
    };
    let orders = rename("t1", "Orders");
    let traded = [
        rename("t1", "Waiting"),
        rename("t2", "Sales"),
        rename("t1", "Other"),
    ]
    .join(",");

    let mut cases = Vec::new();
    let deletions = ["A:A", "B:B", "C:C", "3:3", "7:7", "8:8"].map(delete);
    for mine in deletions.into_iter().chain([pull("A3:C3", "up")]) {
        for theirs in [&orders, &traded] {
            cases.push((mine.clone(), theirs.clone(), theirs.clone()));
        }
    }
    // Where the header is beside what I have deleted, and where it is without that.
    for (mine, beside) in [("A:A", "A1"), ("C:C", "B1"), ("3:3", "B1"), ("8:8", "B1")] {
        cases.push((delete(mine), header(beside, "Count"), header("B1", "Count")));
    }

    // They have moved the table as well, and `[@Units]` doesn't say which one it is.
    let moved_down = [
        r#"{"action":"insertCells","target":"Data!1:3"}"#,
        &header("B4", "Count"),
    ]
    .join(",");
    for mine in ["2:2", "3:3"] {
        cases.push((delete(mine), moved_down.clone(), moved_down.clone()));
    }
    // The name comes back as a whole object.
    let without_name = r#"{"action":"removeObject","type":"name","id":"n1"}"#;
    cases.push((without_name.to_owned(), orders.clone(), orders.clone()));

    // What I have renamed myself gets its old name back, unless they have renamed it, too.
    cases.push((header("B1", "Mine"), orders.clone(), orders.clone()));
    cases.push((rename("t1", "Mine"), orders.clone(), orders));
    let count = header("B1", "Count");
    cases.push((rename("t1", "Mine"), count.clone(), count));
    // A new table with the old name isn't the one that the formulas have read.
    let made_anew = [
        &pull("A1:C3", "up"),
        r#"{"action":"writeCells","target":"Data!A5:B6","values":[["Item","Units"],["e",50]]}"#,
        r#"{"action":"createTable","target":"Data!A5:B6","hasHeaderRow":true,"name":"Sales"}"#,
    ]
    .join(",");
    for theirs in [delete("B:B"), made_anew] {
        cases.push((delete("8:8"), theirs.clone(), theirs));
    }

    assert_names_of_now(cases);
}

/// D3 reads the defined name `Total`.
#[test]
fn formulas_that_come_back_read_a_defined_name_by_its_name_of_now() {
    let rename_name = |name: &str| {
        format!(r#"{{"action":"setObject","type":"name","id":"n1","object":{{"name":"{name}"}}}}"#)
    };
    let [whole, mine_alone] = ["Whole", "Mine"].map(rename_name);
    let cleared = r#"{"action":"clearCells","target":"Data!D3"}"#.to_owned();
    let deletions = [cleared, delete("3:3"), delete("D:D"), mine_alone];
    let mut cases: Vec<_> = deletions
        .into_iter()
        .map(|mine| (mine, whole.clone(), whole.clone()))
        .collect();
    // The name takes the table's, which has got another one.
    let passed_on = [rename("t1", "Orders"), rename_name("Sales")].join(",");
    cases.push((delete("3:3"), passed_on.clone(), passed_on));

    assert_names_of_now(cases);
}

/// Gets my edit, theirs as it is beside mine, and theirs without mine.
fn assert_names_of_now(cases: Vec<(String, String, String)>) {
    for (mine, beside_mine, theirs) in cases {
        let in_place = ["setObject", "removeObject", "writeCells", "clearCells"];
        let moves_cells = !in_place.iter().any(|action| mine.contains(action));
        let mut alone = start();
        make(&mut alone, &theirs);
        let expected = formulas(&alone);

        let mut workbook = start();
        make(&mut workbook, &mine);
        let sent = sent_after(start(), &mine, &beside_mine);
        workbook.make_confirmed(sent).unwrap();
        let with_both = formulas(&workbook);

        for turn in 1..=2 {
            let undone = workbook.undo(&UndoOptions::default());
            let message = format!("{mine} beside {beside_mine}, turn {turn}: {undone:?}");
            assert_eq!(formulas(&workbook), expected, "undo of {message}");
            if undone.status != EditStatus::Changed {
                break;
            }

            let redone = workbook.redo(&UndoOptions::default());
            if moves_cells {
                assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{message}");
                assert_eq!(formulas(&workbook), expected, "redo of {message}");
                break;
            }
            assert_eq!(formulas(&workbook), with_both, "redo of {message}");
        }
    }
}
