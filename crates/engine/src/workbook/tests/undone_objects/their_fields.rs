//! I delete the edge of an object, somebody else changes another field of it, and I undo.

use sheetwrite_document::{EditResult, ObjectId, ObjectKey};

use super::*;

const TABLE: &str = r#"{"id":"o","name":"Sales","area":"B2:D6","columns":[{"id":"a","name":"Item"},{"id":"b","name":"Units"},{"id":"c","name":"Price"}]}"#;

fn change_of(object_type: &str, fields: &str) -> String {
    edit_of(
        "setObject",
        object_type,
        &format!(r#""id":"o","object":{fields}"#),
    )
}

/// With the texts that the table has as its headers.
fn start(object_type: &str, object: &str) -> Workbook {
    let mut workbook = with(object_type, object);
    write(&mut workbook, "Data!B2:D2", r#"[["Item","Units","Price"]]"#);
    workbook
}

/// What the others hear when somebody makes `theirs` in a workbook that has `mine`.
pub(super) fn sent_after(mut author: Workbook, mine: &str, theirs: &str) -> Vec<Change> {
    make(&mut author, mine);
    let mut store = author.into_store();
    let (result, made) = apply(&mut store, &format!("[{theirs}]"));
    let back = made.unwrap_or_else(|| panic!("{theirs}: {result:?}"));
    let sent = store.make_undo(&back.changes.undo).unwrap().undo;
    changes_of(&sent)
}

fn key_of_last(result: &EditResult) -> ObjectKey {
    let (key, _) = result.changed_objects.iter().last().unwrap();
    key.clone()
}

/// I insert rows, put an object there, and they change something in it. It stays when I undo
/// both, and I hear about it.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table of edits for every kind of object"
)]
fn what_others_changed_in_my_new_object_is_never_lost() {
    let insert = r#"{"action":"insertCells","target":"Data!2:6"}"#;
    let add = |object_type: &str, object: &str| {
        edit_of("setObject", object_type, &format!(r#""object":{object}"#))
    };
    let rule = r#""areas":["B2:B6"],"condition":{"formula":"=$A2>1"}"#;
    let total = r#"{"name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}}}"#;
    let query = r#"{"name":"Mine","source":{"host":{"sourceId":"form","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[],"output":{"tableId":"t1","tableName":"Rows","startCell":{"sheetId":"s1","cell":"B2"}}}"#;
    for (object_type, mine, field, theirs) in [
        (
            "note",
            add("note", r#"{"cell":"B3","text":"Mine"}"#),
            r#"{"text":"Theirs"}"#,
            "Theirs",
        ),
        (
            "link",
            add(
                "link",
                r#"{"areas":["B3"],"target":{"web":"https://example.com/"}}"#,
            ),
            r#"{"target":{"web":"https://example.com/theirs"}}"#,
            "theirs",
        ),
        (
            "validationRule",
            add(
                "validationRule",
                &format!(r#"{{{rule},"alert":{{"style":"stop"}}}}"#),
            ),
            r#"{"alert":{"style":"warning"}}"#,
            "Warning",
        ),
        (
            "conditionalFormat",
            add("conditionalFormat", &format!(r#"{{{rule},"priority":1}}"#)),
            r#"{"stop":true}"#,
            "stops_others: true",
        ),
        (
            "protectedRange",
            add("protectedRange", r#"{"areas":["B2:B6"]}"#),
            r#"{"label":"Theirs"}"#,
            "Theirs",
        ),
        (
            "name",
            add("name", total),
            r#"{"comment":"Theirs"}"#,
            "Theirs",
        ),
        (
            "table",
            r#"{"action":"createTable","target":"Data!B2:D6","hasHeaderRow":true,"name":"Sales"}"#
                .to_owned(),
            r#"{"name":"Theirs"}"#,
            "Theirs",
        ),
        (
            "savedQuery",
            format!(r#"{{"action":"setObject","type":"savedQuery","object":{query}}}"#),
            r#"{"name":"Theirs"}"#,
            "Theirs",
        ),
    ] {
        let mut workbook = empty();
        make(&mut workbook, insert);
        let key = key_of_last(&make(&mut workbook, &mine));
        let id = key.id.as_str();
        let change = if object_type == "savedQuery" {
            format!(r#"{{"action":"setObject","type":"savedQuery","id":"{id}","object":{field}}}"#)
        } else {
            edit_of(
                "setObject",
                object_type,
                &format!(r#""id":"{id}","object":{field}"#),
            )
        };
        let mut author = empty();
        make(&mut author, insert);
        workbook
            .make_confirmed(sent_after(author, &mine, &change))
            .unwrap();

        let undone = [0, 1].map(|_| workbook.undo(&UndoOptions::default()));

        let object = workbook.store.shown().document().objects().object(&key);
        let left = format!("{object:?}");
        assert!(left.contains(theirs), "{object_type}: {left}\n{undone:?}");
        let told: Vec<_> = undone.iter().flat_map(codes).collect();
        assert!(
            told.contains(&ProblemCode::ChangedByOther),
            "{object_type}: {undone:?}"
        );
        // A query isn't on any cells, so the rows may go.
        if object_type != "savedQuery" {
            assert_eq!(undone[1].status, EditStatus::Refused, "{object_type}");
            assert!(!left.contains("#REF!"), "{object_type}: {left}");
        }
    }
}

/// They have only corrected its text, so the note may go back to where I had cut it.
#[test]
fn an_undone_cut_takes_a_note_back_with_their_text() {
    let cut = r#"{"action":"moveCells","source":"Data!B2:B3","startCell":"Data!E2"}"#;
    let mut workbook = with("note", NOTE);
    make(&mut workbook, cut);
    let change = change_of("note", r#"{"text":"Theirs"}"#);
    let sent = sent_after(with("note", NOTE), cut, &change);
    workbook.make_confirmed(sent).unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Changed, "{undone:?}");
    assert_eq!(
        objects(&workbook, "note"),
        r#"[{"id":"o","cell":"B2","text":"Theirs"}]"#
    );
}

/// Mine came in place of a rule that the undo would bring back onto the same cells.
#[test]
fn an_old_rule_does_not_come_back_onto_one_that_others_changed() {
    let rule = |id: &str, formula: &str| {
        format!(
            r#"{{{id}"areas":["B3:C4"],"condition":{{"formula":"{formula}"}},"alert":{{"style":"stop"}}}}"#
        )
    };
    let start = || with("validationRule", &rule(r#""id":"o","#, "=$A3>1"));
    let remove = edit_of("removeObject", "validationRule", r#""id":"o""#);
    let object = format!(r#""object":{}"#, rule("", "=$A3>2"));
    let add = edit_of("setObject", "validationRule", &object);
    let mut workbook = start();
    make(&mut workbook, &remove);
    let key = key_of_last(&make(&mut workbook, &add));
    let field = format!(
        r#""id":"{}","object":{{"alert":{{"style":"warning"}}}}"#,
        key.id.as_str()
    );
    let mut author = start();
    make(&mut author, &remove);
    let change = edit_of("setObject", "validationRule", &field);
    workbook
        .make_confirmed(sent_after(author, &add, &change))
        .unwrap();

    let undone = [0, 1].map(|_| workbook.undo(&UndoOptions::default()));

    let left = objects(&workbook, "validationRule");
    assert_eq!(left.matches(r#""areas""#).count(), 1, "{left}\n{undone:?}");
    assert!(left.contains("warning"), "{left}");
    for result in &undone {
        assert!(
            codes(result).contains(&ProblemCode::ChangedByOther),
            "{result:?}"
        );
    }
}

/// Two people change different things of one object at the same moment. An edit that wrote the
/// whole object would take the other one's change back.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table of edits for every kind of object"
)]
fn an_edit_writes_only_what_it_changes() {
    const SALES: [&str; 2] = [r#""name":"Sales""#, r#""name":"Theirs""#];
    const LABEL: [&str; 2] = [r#""label":"Old""#, r#""label":"Theirs""#];
    let sort = r#"{"action":"sortRows","target":"Data!B3:D6","keys":[{"column":"C","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
    let rule =
        r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=$A2<9"},"alert":{"style":"stop"}}"#;
    let format = r#"{"id":"o","areas":["B2:B6"],"priority":1,"condition":{"formula":"=$A2>1"}}"#;
    let fewer = r#"{"areas":["B2:B4"]}"#;
    let text = [r#""text":"Old""#, r#""text":"Theirs""#];
    let web = ["example.com/\"", "example.com/theirs\""];
    let of_table = |mine: &str| ("table", TABLE, mine.to_owned(), SALES);
    let of = |object_type, object, mine: &str, theirs| {
        (object_type, object, change_of(object_type, mine), theirs)
    };
    for (object_type, object, mine, [old, new]) in [
        of_table(sort),
        of_table(r#"{"action":"resizeTable","name":"Sales","target":"Data!B2:D5"}"#),
        of_table(r#"{"action":"setTableRows","name":"Sales","totals":true}"#),
        of_table(r#"{"action":"setTableRows","name":"Sales","header":false}"#),
        of_table(r#"{"action":"writeCells","target":"Data!D2","values":"Cost"}"#),
        of_table(&delete("4:4")),
        of_table(&delete("C:C")),
        of("note", NOTE, r#"{"cell":"C5"}"#, text),
        of("link", LINK, r#"{"areas":["C5"]}"#, web),
        of("validationRule", rule, fewer, [r#""stop""#, r#""warning""#]),
        of(
            "conditionalFormat",
            format,
            fewer,
            [r#""priority":1"#, r#""priority":2"#],
        ),
        of(
            "protectedRange",
            r#"{"id":"o","areas":["B2:B6"],"label":"Old"}"#,
            fewer,
            LABEL,
        ),
        of(
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}},"comment":"Old"}"#,
            r#"{"target":{"cells":{"sheetId":"s1","area":"B2:B4"}}}"#,
            [r#""comment":"Old""#, r#""comment":"Theirs""#],
        ),
    ] {
        let start = || {
            if object_type != "table" {
                return with(object_type, object);
            }
            let mut workbook = start(object_type, object);
            write(&mut workbook, "Data!C3:C6", "[[1],[4],[2],[3]]");
            workbook
        };
        let field = match object_type {
            "link" => r#"{"target":{"web":"https://example.com/theirs"}}"#.to_owned(),
            "validationRule" => r#"{"alert":{"style":"warning"}}"#.to_owned(),
            _ => format!("{{{new}}}"),
        };
        let theirs = change_of(object_type, &field);
        let beside = r#"{"action":"writeCells","target":"Data!H9","values":1}"#;
        // `sent_after` undoes the edit once, and an undo keeps the number of a used id.
        let seen = |workbook: &Workbook| {
            objects(workbook, object_type).replace(r#","lastRemovedNumber":3"#, "")
        };
        let with_theirs = |workbook: &Workbook| seen(workbook).replace(old, new);
        let before = with_theirs(&start());
        let mut mine_first = start();
        make(&mut mine_first, &mine);
        let both = with_theirs(&mine_first);
        assert_ne!(both, before, "{mine}");

        mine_first
            .make_confirmed(sent_after(start(), beside, &theirs))
            .unwrap();
        assert_eq!(seen(&mine_first), both, "{mine}, then theirs");

        let mut theirs_first = start();
        make(&mut theirs_first, &theirs);
        theirs_first
            .make_confirmed(sent_after(start(), beside, &mine))
            .unwrap();
        assert_eq!(seen(&theirs_first), both, "theirs, then {mine}");

        let undone = mine_first.undo(&UndoOptions::default());
        assert_eq!(seen(&mine_first), before, "{mine}, undone: {undone:?}");
    }
}

/// The refresh changes the query and its table, and they give both another name.
#[test]
fn a_refresh_writes_only_what_it_changes() {
    let definition = r#""name":"Signups","source":{"host":{"sourceId":"form","columns":[{"id":"a","name":"A","type":"text"}]}},"steps":[]"#;
    let refresh = |rows: &str| {
        format!(
            r#"{{"action":"setQueryResult","id":"q1","definitions":[{{"id":"q1","object":{{{definition}}}}}],"columnNames":["Name","Meal"],"rows":{rows}}}"#
        )
    };
    let start = || {
        let mut workbook = empty();
        let output = r#""output":{"tableId":"t1","tableName":"Signups","startCell":{"sheetId":"s1","cell":"B2"}}"#;
        let put = format!(r#"[{{"type":"savedQuery","put":{{"id":"q1",{definition},{output}}}}}]"#);
        let answer = workbook.store.bound().change_objects(&put);
        assert!(!answer.contains("\"code\""), "{answer}");
        make(&mut workbook, &refresh(r#"[["Ana","Soup"]]"#));
        workbook
    };
    let mine = refresh(r#"[["Ana","Soup"],["Ben","Rice"]]"#);
    let theirs = r#"{"action":"setObject","type":"savedQuery","id":"q1","object":{"name":"Theirs"}},{"action":"setObject","sheetName":"Data","type":"table","id":"t1","object":{"name":"Orders"}}"#;
    let beside = r#"{"action":"writeCells","target":"Data!H9","values":1}"#;
    let key = ObjectKey {
        scope: ObjectScope::Workbook,
        object_type: ObjectType::SavedQuery,
        id: ObjectId::new("q1").unwrap(),
    };
    let check = |workbook: &Workbook, area: &str, when: &str| {
        let query = workbook.store.shown().document().objects().object(&key);
        assert!(format!("{query:?}").contains("Theirs"), "{when}: {query:?}");
        let table = objects(workbook, "table");
        assert!(table.contains(r#""name":"Orders""#), "{when}: {table}");
        assert!(table.contains(area), "{when}: {table}");
    };

    let mut mine_first = start();
    make(&mut mine_first, &mine);
    mine_first
        .make_confirmed(sent_after(start(), beside, theirs))
        .unwrap();
    check(&mine_first, r#""area":"B2:C4""#, "mine, then theirs");

    let mut theirs_first = start();
    make(&mut theirs_first, theirs);
    theirs_first
        .make_confirmed(sent_after(start(), beside, &mine))
        .unwrap();
    check(&theirs_first, r#""area":"B2:C4""#, "theirs, then mine");

    mine_first.undo(&UndoOptions::default());
    check(&mine_first, r#""area":"B2:C3""#, "undone");
}

/// A table remembers by which keys all its rows were sorted. That is all that a sort says
/// about it, whoever comes first.
#[test]
fn a_sort_leaves_what_others_changed_in_the_table() {
    let sort = r#"{"action":"sortRows","target":"Data!B3:D6","keys":[{"column":"C","by":{"value":{"isCaseSensitive":false}},"isDescending":true}]}"#;
    let start = || {
        let mut workbook = start("table", TABLE);
        write(&mut workbook, "Data!C3:C6", "[[1],[4],[2],[3]]");
        workbook
    };
    let beside = r#"{"action":"writeCells","target":"Data!H9","values":1}"#;
    for theirs in [
        change_of("table", r#"{"name":"Orders"}"#),
        r#"{"action":"setTableRows","name":"Sales","totals":true}"#.to_owned(),
    ] {
        let mut only_theirs = start();
        make(&mut only_theirs, &theirs);
        let without_sort = objects(&only_theirs, "table");

        let mut workbook = start();
        make(&mut workbook, sort);
        let sent = sent_after(start(), sort, &theirs);
        workbook.make_confirmed(sent).unwrap();
        let sorted = objects(&workbook, "table");

        let undone = workbook.undo(&UndoOptions::default());
        assert_eq!(undone.status, EditStatus::Changed, "{theirs}: {undone:?}");
        assert_eq!(objects(&workbook, "table"), without_sort, "{theirs}");
        let redone = workbook.redo(&UndoOptions::default());
        assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{theirs}");
        assert_eq!(objects(&workbook, "table"), without_sort, "{theirs}");

        only_theirs
            .make_confirmed(sent_after(start(), beside, sort))
            .unwrap();
        assert_eq!(objects(&only_theirs, "table"), sorted, "{theirs} first");
    }
}

/// Such as `o C1:C5 | old B1:B10`. A rule that they made is called `new`.
fn rules_and_cells(workbook: &Workbook) -> String {
    let json = objects(workbook, "validationRule");
    let rules = json.split(r#"{"id":""#).skip(1).map(|rule| {
        let id = rule.split('"').next().unwrap();
        let from_areas = rule.split(r#""areas":["#).nth(1).unwrap();
        let areas = from_areas.split(']').next().unwrap().replace('"', "");
        let name = if ["o", "old"].contains(&id) {
            id
        } else {
            "new"
        };
        format!("{name} {areas}")
    });
    let mut all: Vec<_> = rules.collect();
    all.sort();
    all.join(" | ")
}

/// A cell has at most one rule, so mine takes cells from another one when it grows. Who has
/// which cells after an undo is decided by where the rules are then.
#[test]
fn every_cell_has_its_one_rule_after_an_undo_beside_others() {
    let rule = |id: &str, areas: &str| {
        format!(
            r#"{{{id}"areas":[{areas}],"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
        )
    };
    let start = |own: &str, other: &str| {
        let mut workbook = with("validationRule", &rule(r#""id":"o","#, own));
        let old = rule(r#""id":"old","#, other);
        let put = format!(r#"[{{"type":"validationRule","sheetId":"s1","put":{old}}}]"#);
        let answer = workbook.store.bound().change_objects(&put);
        assert!(!answer.contains("\"code\""), "{answer}");
        workbook
    };
    let (small, large) = (r#""C1:C5""#, r#""C1:C5","B6:B10""#);
    let areas = |own: &str| change_of("validationRule", &format!(r#"{{"areas":[{own}]}}"#));
    let alert = change_of("validationRule", r#"{"alert":{"style":"warning"}}"#);
    let remove = edit_of("removeObject", "validationRule", r#""id":"o""#);
    let object = format!(r#""object":{}"#, rule("", r#""B6:B10""#));
    let add = edit_of("setObject", "validationRule", &object);
    let add_and_alert = format!("{add},{alert}");

    let grows = (small, r#""B1:B10""#, areas(large));
    let shrinks = (large, r#""B1:B5""#, areas(small));
    for ((own, other, mine), theirs, left) in [
        (&grows, None, "o C1:C5 | old B1:B10"),
        (&grows, Some(&alert), "o C1:C5 | old B1:B10"),
        (&grows, Some(&areas(r#""D1:D5""#)), "o D1:D5 | old B1:B10"),
        (&grows, Some(&remove), "old B1:B10"),
        (&shrinks, None, "o C1:C5,B6:B10 | old B1:B5"),
        (&shrinks, Some(&alert), "o C1:C5,B6:B10 | old B1:B5"),
        (&shrinks, Some(&areas(r#""D1:D5""#)), "o D1:D5 | old B1:B5"),
        (&shrinks, Some(&remove), "old B1:B5"),
        (&shrinks, Some(&add), "new B6:B10 | o C1:C5 | old B1:B5"),
        (
            &shrinks,
            Some(&add_and_alert),
            "new B6:B10 | o C1:C5 | old B1:B5",
        ),
    ] {
        let mut workbook = start(own, other);
        make(&mut workbook, mine);
        if let Some(edits) = theirs {
            let sent = sent_after(start(own, other), mine, edits);
            workbook.make_confirmed(sent).unwrap();
        }
        let before_undo = objects(&workbook, "validationRule");

        for _ in 0..2 {
            let undone = workbook.undo(&UndoOptions::default());
            let message = format!("{mine} | {theirs:?}: {undone:?}");
            assert_eq!(rules_and_cells(&workbook), left, "{message}");

            let redone = workbook.redo(&UndoOptions::default());
            let after_redo = objects(&workbook, "validationRule");
            assert_eq!(after_redo, before_undo, "{message}\n{redone:?}");
        }
    }
}

/// My merge can't come back onto theirs, so I hear where theirs is.
#[test]
fn a_refused_undo_names_the_merge_in_the_way() {
    let mut workbook = with("merge", r#"{"id":"o","area":"A1:B1"}"#);
    let remove = edit_of("removeObject", "merge", r#""id":"o""#);
    make(&mut workbook, &remove);
    let their_merge = r#"{"action":"mergeCells","target":"Data!B1:C1"}"#;
    let author = with("merge", r#"{"id":"o","area":"A1:B1"}"#);
    workbook
        .make_confirmed(sent_after(author, &remove, their_merge))
        .unwrap();

    let undone = workbook.undo(&UndoOptions::default());

    assert_eq!(undone.status, EditStatus::Refused, "{undone:?}");
    let place = undone.problems[0]
        .location
        .as_ref()
        .map(ToString::to_string);
    assert_eq!(place.as_deref(), Some("Data!B1:C1"), "{undone:?}");
}

#[test]
fn an_edge_comes_back_and_their_field_stays() {
    let cut = |source: &str, to: &str| {
        format!(r#"{{"action":"moveCells","source":"Data!{source}","startCell":"Data!{to}"}}"#)
    };
    let last_row = || {
        vec![
            delete("6:6"),
            pull("B6:D6", "up"),
            cut("B5:B6", "F5"),
            cut("B4", "F4"),
            cut("B2:B6", "F2"),
            cut("B2:D6", "B9"),
            cut("F1:F5", "B2"),
        ]
    };
    for (object_type, object, mine, field, theirs, area) in [
        (
            "table",
            TABLE,
            [last_row(), vec![delete("B:B"), delete("D:D")]].concat(),
            r#"{"name":"Orders"}"#,
            r#""name":"Orders""#,
            r#""area":"B2:D6""#,
        ),
        (
            "validationRule",
            r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=B2>1"},"alert":{"style":"stop"}}"#,
            last_row(),
            r#"{"alert":{"style":"warning"}}"#,
            "warning",
            r#""areas":["B2:B6"]"#,
        ),
        (
            "conditionalFormat",
            r#"{"id":"o","areas":["B2:B6"],"priority":1,"condition":{"formula":"=B2>1"},"style":{}}"#,
            last_row(),
            r#"{"stop":true}"#,
            r#""stop":true"#,
            r#""areas":["B2:B6"]"#,
        ),
        (
            "name",
            r#"{"id":"o","name":"Total","target":{"cells":{"sheetId":"s1","area":"B2:B6"}}}"#,
            last_row(),
            r#"{"comment":"Theirs"}"#,
            "Theirs",
            r#""area":"B2:B6""#,
        ),
    ] {
        for edit in mine {
            let mut workbook = start(object_type, object);
            make(&mut workbook, &edit);
            let change = change_of(object_type, field);
            let sent = sent_after(start(object_type, object), &edit, &change);
            workbook.make_confirmed(sent).unwrap();

            let undone = workbook.undo(&UndoOptions::default());

            let message = format!("{object_type} after {edit}: {undone:?}");
            let left = objects(&workbook, object_type);
            assert_eq!(undone.status, EditStatus::Changed, "{message}");
            assert!(left.contains(theirs), "{message}\n{left}");
            assert!(left.contains(area), "{message}\n{left}");

            let redone = workbook.redo(&UndoOptions::default());
            assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{message}");
            assert_eq!(objects(&workbook, object_type), left, "{message}");
        }
    }
}

/// The sum followed their cut. A redo with its own text would show 0 without a word.
#[test]
fn a_redo_leaves_a_sum_that_others_have_moved() {
    let sum_of = |workbook: &Workbook| {
        let store = workbook.store();
        (formula_text(store, 0, 0, 7), store.get_cell(0, 0, 7).num())
    };
    for row in [4, 5, 7] {
        let start = || {
            let mut workbook = with("note", r#"{"id":"n","cell":"H9","text":"Far away"}"#);
            write(&mut workbook, "Data!B4:B7", "[[2],[3],[5],[7]]");
            write(&mut workbook, "Data!H1", r#"[[{"formula":"=SUM(B4:B7)"}]]"#);
            workbook
        };
        let mine = delete(&format!("{row}:{row}"));
        let their_cut = r#"{"action":"moveCells","source":"Data!B4:B6","startCell":"Data!B9"}"#;
        let mut workbook = start();
        make(&mut workbook, &mine);
        let sent = sent_after(start(), &mine, their_cut);
        workbook.make_confirmed(sent).unwrap();
        workbook.undo(&UndoOptions::default());
        let undone = sum_of(&workbook);

        let redone = workbook.redo(&UndoOptions::default());

        assert_eq!(codes(&redone), [ProblemCode::ChangedByOther], "{mine}");
        assert_eq!(sum_of(&workbook), undone, "{mine}");
    }
}

/// My cut takes the rule along that it was pasted over, and brings it back.
#[test]
fn a_rule_that_i_pasted_over_comes_back_beside_any_edit_of_others() {
    let rule =
        r#"{"id":"o","areas":["B2:B6"],"condition":{"formula":"=B2>1"},"alert":{"style":"stop"}}"#;
    for source in ["F1:F5", "F1:F2"] {
        for (theirs, is_of_rule) in [
            (
                r#"{"action":"writeCells","target":"Data!H9","values":1}"#.to_owned(),
                false,
            ),
            (
                change_of("validationRule", r#"{"alert":{"style":"warning"}}"#),
                true,
            ),
        ] {
            let mine = format!(
                r#"{{"action":"moveCells","source":"Data!{source}","startCell":"Data!B2"}}"#
            );
            let mut workbook = start("validationRule", rule);
            let before = objects(&workbook, "validationRule");
            make(&mut workbook, &mine);
            let sent = sent_after(start("validationRule", rule), &mine, &theirs);
            workbook.make_confirmed(sent).unwrap();

            let undone = workbook.undo(&UndoOptions::default());

            assert_eq!(codes(&undone), [], "{mine} | {theirs}");
            let left = objects(&workbook, "validationRule");
            assert!(left.contains(r#""areas":["B2:B6"]"#), "{left}");
            assert!(left.contains(r#""formula":"=B2>1""#), "{left}");
            assert_eq!(left.contains("warning"), is_of_rule, "{left}");
            assert_eq!(left == before, !is_of_rule, "{left}");
        }
    }
}

/// Both have changed where the table is, so theirs stays, and I hear that mine is gone.
#[test]
fn an_undo_says_when_both_have_changed_the_same_part() {
    let resize = r#"{"action":"resizeTable","name":"Sales","target":"Data!B2:C5"}"#;
    for mine in [delete("6:6"), pull("B6:D6", "up")] {
        let mut workbook = start("table", TABLE);
        make(&mut workbook, &mine);
        let sent = sent_after(start("table", TABLE), &mine, resize);
        workbook.make_confirmed(sent).unwrap();

        let undone = workbook.undo(&UndoOptions::default());

        let left = objects(&workbook, "table");
        assert!(left.contains(r#""area":"B2:C5""#), "{mine}: {left}");
        let told = codes(&undone);
        assert!(
            told.contains(&ProblemCode::ChangedByOther),
            "{mine}: {undone:?}"
        );
    }
}
