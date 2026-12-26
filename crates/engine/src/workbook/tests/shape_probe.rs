use sheetwrite_document::{from_json, SheetProtection};

use super::*;

const OPEN_CELLS: &str = r#"{"action":"setCellStyle","target":"Data!A1:D8","style":{"protection":{"locked":false}}}"#;

fn put_object(workbook: &mut Workbook, object_type: &str, json: &str) {
    let change = format!(r#"[{{"type":"{object_type}","sheetId":"s1","put":{json}}}]"#);
    let answer = workbook.store.change_objects(&change);
    assert!(!answer.contains("\"code\""), "{answer}");
}

fn protect_sheet(workbook: &mut Workbook, allowed: &str) {
    let protection: SheetProtection = from_json(allowed).unwrap();
    let on_sheet = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Protection(Some(Box::new(protection))),
        )],
        ..DocumentChanges::default()
    };
    workbook
        .make_confirmed(vec![Change::Document(on_sheet)])
        .unwrap();
}

fn try_edit(workbook: &mut Workbook, edits: &str, skips: bool) -> EditResult {
    let options = EditOptions {
        on_refused_cell: if skips {
            OnRefusedCell::Skip
        } else {
            OnRefusedCell::RejectBatch
        },
        ..EditOptions::default()
    };
    workbook.edit(
        edits_from_json(&format!("[{edits}]")).unwrap(),
        &options,
    )
}

fn say(name: &str, workbook: &Workbook, result: &EditResult) {
    let of = |kind: &str| workbook.store.sheet_objects(0, kind).unwrap_or_default();
    println!(
        "PROBE {name}: {:?} {:?} | cells {:?} | merges {} | notes {} | rules {} | ranges {}",
        result.status,
        codes(result),
        shown(workbook),
        of("merge"),
        of("note"),
        of("validationRule"),
        of("protectedRange"),
    );
}

const MERGE: &str = r#"{"action":"mergeCells","target":"Data!A1:B2"}"#;

#[test]
fn shape_1_merge_that_skips_what_is_refused() {
    for skips in [false, true] {
        for allowed in ["{}", r#"{"allowsEditingObjects":true}"#] {
            let mut workbook = empty();
            write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
            put_object(&mut workbook, "note", r#"{"id":"n","cell":"B2","text":"T"}"#);
            make(&mut workbook, OPEN_CELLS);
            protect_sheet(&mut workbook, allowed);
            let result = try_edit(&mut workbook, MERGE, skips);
            say(&format!("1 skips={skips} {allowed}"), &workbook, &result);
        }
    }
}

#[test]
fn shape_2_clear_whole_columns() {
    for (kind, part, object) in [
        (
            "validationRule",
            "validationRules",
            r#"{"id":"v","areas":["B:B"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}"#,
        ),
        (
            "conditionalFormat",
            "styles",
            r#"{"id":"c","areas":["B:B"],"priority":1,"condition":{"formula":"=TRUE"},"style":{}}"#,
        ),
        (
            "link",
            "links",
            r#"{"id":"l","areas":["B:B"],"target":{"web":"https://example.com/"}}"#,
        ),
        (
            "link",
            "content",
            r#"{"id":"l","areas":["B:B"],"target":{"web":"https://example.com/"}}"#,
        ),
        ("note", "notes", r#"{"id":"n","cell":"B5000","text":"T"}"#),
    ] {
        for target in ["B:B", "B1:B1048576", "2:3"] {
            let mut workbook = empty();
            write(&mut workbook, "Data!B1", "5");
            put_object(&mut workbook, kind, object);
            let clear =
                format!(r#"{{"action":"clearCells","target":"Data!{target}","parts":["{part}"]}}"#);
            let result = try_edit(&mut workbook, &clear, false);
            println!(
                "PROBE 2 {kind} clear {part} {target}: {:?} {:?} left {}",
                result.status,
                codes(&result),
                workbook.store.sheet_objects(0, kind).unwrap_or_default()
            );
        }
    }
}

#[test]
fn shape_3_undo_of_a_merge_on_a_sheet_protected_since() {
    for skips in [false, true] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
        make(&mut workbook, OPEN_CELLS);
        let result = make(&mut workbook, MERGE);
        say("3 merged", &workbook, &result);
        protect(&mut workbook, r#"{"id":"r","areas":["B2"]}"#);
        let options = if skips { skipping() } else { UndoOptions::default() };
        let undone = workbook.undo(&options);
        say(&format!("3 undone skips={skips}"), &workbook, &undone);
        let again = workbook.redo(&options);
        say(&format!("3 undone again skips={skips}"), &workbook, &again);
    }
}

#[test]
fn shape_4_two_areas_and_two_edits() {
    for (name, before, edits) in [
        ("apart", "", r#"{"action":"mergeCells","target":"Data!A1:A2,B1:B2"}"#),
        ("overlap", "", r#"{"action":"mergeCells","target":"Data!A1:B2,B2:C3"}"#),
        (
            "both grow into one",
            r#"{"id":"m","area":"A2:C2"}"#,
            r#"{"action":"mergeCells","target":"Data!A1:A2,C2:C3"}"#,
        ),
        (
            "two edits",
            "",
            r#"{"action":"mergeCells","target":"Data!A1:B1"},{"action":"mergeCells","target":"Data!B1:B2"}"#,
        ),
        (
            "write then merge",
            "",
            r#"{"action":"writeCells","target":"Data!A1:B2","values":[[null,8],[9,7]]},{"action":"mergeCells","target":"Data!A1:B2"}"#,
        ),
    ] {
        let mut workbook = empty();
        write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
        if !before.is_empty() {
            put_object(&mut workbook, "merge", before);
        }
        let result = try_edit(&mut workbook, edits, false);
        say(&format!("4 {name}"), &workbook, &result);
        if result.status == EditStatus::Changed {
            let undone = workbook.undo(&UndoOptions::default());
            say(&format!("4 {name} undone"), &workbook, &undone);
            let redone = workbook.redo(&UndoOptions::default());
            say(&format!("4 {name} redone"), &workbook, &redone);
        }
    }
}

#[test]
fn shape_5_own_range_with_a_permission_that_i_lack() {
    for (name, before, edit) in [
        (
            "new",
            "",
            r#"{"action":"setObject","sheetName":"Data","type":"protectedRange","object":{"areas":["A1:B2"],"permission":"finance"}}"#,
        ),
        (
            "gets one",
            r#"{"id":"r","areas":["A1:B2"]}"#,
            r#"{"action":"setObject","sheetName":"Data","type":"protectedRange","id":"r","object":{"permission":"finance"}}"#,
        ),
    ] {
        let mut workbook = empty();
        if !before.is_empty() {
            protect(&mut workbook, before);
        }
        let result = try_edit(&mut workbook, edit, false);
        say(&format!("5 {name}"), &workbook, &result);
        let undone = workbook.undo(&UndoOptions::default());
        say(&format!("5 {name} undone"), &workbook, &undone);
        let redone = workbook.redo(&UndoOptions::default());
        say(&format!("5 {name} redone"), &workbook, &redone);
    }
}

#[test]
fn shape_6_undo_beside_others() {
    let other = |workbook: &mut Workbook, kind: &str, json: &str| {
        let change = format!(r#"[{{"type":"{kind}","sheetId":"s1","put":{json}}}]"#);
        let objects: ObjectChanges = from_json(&change).unwrap();
        workbook
            .make_confirmed(vec![Change::Document(objects.into())])
            .unwrap();
    };

    // I clear two notes, somebody writes a new one in the first cell.
    let mut workbook = empty();
    put_object(&mut workbook, "note", r#"{"id":"n1","cell":"A1","text":"1"}"#);
    put_object(&mut workbook, "note", r#"{"id":"n2","cell":"A2","text":"2"}"#);
    make(
        &mut workbook,
        r#"{"action":"clearCells","target":"Data!A1:A2","parts":["notes"]}"#,
    );
    other(&mut workbook, "note", r#"{"id":"x","cell":"A1","text":"theirs"}"#);
    let undone = workbook.undo(&UndoOptions::default());
    say("6 two notes, one place taken", &workbook, &undone);

    // I merge, somebody writes into a covered cell, I undo.
    let mut workbook = empty();
    write(&mut workbook, "Data!A1:B2", "[[1,2],[3,4]]");
    make(&mut workbook, MERGE);
    write_as_other(&mut workbook, (1, 1), Content::Number(9.0));
    let undone = workbook.undo(&UndoOptions::default());
    say("6 merge, their value in B2", &workbook, &undone);

    // I set a rule that takes cells, somebody puts one on the same cells, I undo.
    let mut workbook = empty();
    put_object(
        &mut workbook,
        "validationRule",
        r#"{"id":"v","areas":["B1:B4"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}"#,
    );
    make(
        &mut workbook,
        r#"{"action":"setObject","sheetName":"Data","type":"validationRule","object":{"areas":["B2"],"condition":{"formula":"=FALSE"},"alert":{"style":"stop"}}}"#,
    );
    other(
        &mut workbook,
        "validationRule",
        r#"{"id":"x","areas":["B2"],"condition":{"formula":"=1=1"},"alert":{"style":"stop"}}"#,
    );
    let undone = workbook.undo(&UndoOptions::default());
    say("6 rule, theirs on the same cell", &workbook, &undone);

    // The same, as their edit really is: it takes the cell from my rule.
    let mut mine = empty();
    put_object(
        &mut mine,
        "validationRule",
        r#"{"id":"v","areas":["B1:B4"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}"#,
    );
    make(
        &mut mine,
        r#"{"action":"setObject","sheetName":"Data","type":"validationRule","object":{"areas":["B2"],"condition":{"formula":"=FALSE"},"alert":{"style":"stop"}}}"#,
    );
    let rules = mine.store.sheet_objects(0, "validationRule").unwrap();
    let theirs = r#"[{"type":"validationRule","sheetId":"s1","remove":"n0000000000000001-0000000001"},{"type":"validationRule","sheetId":"s1","put":{"id":"x","areas":["B2"],"condition":{"formula":"=1=1"},"alert":{"style":"stop"}}}]"#;
    println!("PROBE 6 rules before theirs: {rules}");
    match from_json::<ObjectChanges>(theirs) {
        Ok(objects) => {
            mine.make_confirmed(vec![Change::Document(objects.into())])
                .unwrap();
            let undone = mine.undo(&UndoOptions::default());
            say("6 rule, theirs took the cell from mine", &mine, &undone);
        }
        Err(error) => println!("PROBE 6 unreadable: {error:?}"),
    }
}

#[test]
fn shape_8_whole_edits_that_skip() {
    let table = r#"{"id":"t1","name":"Sales","area":"A1:B3","columns":[{"id":"c1","name":"Item"},{"id":"c2","name":"Count"}]}"#;
    for (name, has_table, edit) in [
        (
            "createTable",
            false,
            r#"{"action":"createTable","target":"Data!A1:B3","hasHeaderRow":true}"#,
        ),
        (
            "createTable without header",
            false,
            r#"{"action":"createTable","target":"Data!A1:B3","hasHeaderRow":false}"#,
        ),
        (
            "setTableRows totals",
            true,
            r#"{"action":"setTableRows","name":"Sales","totals":true}"#,
        ),
        (
            "setTableRows header",
            true,
            r#"{"action":"setTableRows","name":"Sales","header":false}"#,
        ),
        (
            "resizeTable",
            true,
            r#"{"action":"resizeTable","name":"Sales","target":"Data!A1:C3"}"#,
        ),
        (
            "tableToCells",
            true,
            r#"{"action":"tableToCells","name":"Sales"}"#,
        ),
    ] {
        for closed in ["sheet", "range"] {
            let mut workbook = empty();
            write(&mut workbook, "Data!A2:B4", "[[1,2],[3,4],[5,6]]");
            if has_table {
                put_object(&mut workbook, "table", table);
                write(&mut workbook, "Data!A1:B1", r#"[["Item","Count"]]"#);
            }
            make(&mut workbook, OPEN_CELLS);
            if closed == "sheet" {
                protect_sheet(&mut workbook, "{}");
            } else {
                protect(&mut workbook, r#"{"id":"r","areas":["B3"]}"#);
            }
            let cells = |workbook: &Workbook| -> Vec<String> {
                (0..5)
                    .flat_map(|row| (0..3).map(move |column| (row, column)))
                    .map(|(row, column)| {
                        let cell = workbook.store().get_cell(0, row, column);
                        cell.string().unwrap_or_else(|| cell.num().to_string())
                    })
                    .collect()
            };
            let before = cells(&workbook);
            let tables = |workbook: &Workbook| {
                workbook.store.sheet_objects(0, "table").unwrap_or_default()
            };
            let table_before = tables(&workbook);
            let result = try_edit(&mut workbook, edit, true);
            println!(
                "PROBE 8 {name} closed={closed}: {:?} {:?} | cells changed {} table changed {} | {:?}",
                result.status,
                codes(&result),
                before != cells(&workbook),
                table_before != tables(&workbook),
                cells(&workbook),
            );
        }
    }
}

#[test]
fn shape_7_growth_of_a_staircase() {
    for count in [250_u32, 500, 1000, 2000] {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4 * 1024, 4 * 1024);
        store.set_sheet_name(sheet, "s1", "Data");
        let mut workbook = workbook_of(store);
        // Each sticks out of the area of the ones before it by one row and column.
        let mut puts = Vec::new();
        for step in 0..count {
            let (row, column) = (step, step % 2);
            let first = sheetwrite_base::CellPos {
                row: sheetwrite_base::Row::new(row).unwrap(),
                col: sheetwrite_base::Col::new(column).unwrap(),
            };
            let last = sheetwrite_base::CellPos {
                row: sheetwrite_base::Row::new(row + 1).unwrap(),
                col: sheetwrite_base::Col::new(column).unwrap(),
            };
            puts.push(format!(
                r#"{{"type":"merge","sheetId":"s1","put":{{"id":"m{step:05}","area":{}}}}}"#,
                sheetwrite_document::to_json(&sheetwrite_base::Area::new(first, last))
            ));
        }
        let answer = workbook
            .store
            .change_objects(&format!("[{}]", puts.join(",")));
        let begin = std::time::Instant::now();
        let edits = r#"{"action":"mergeCells","target":"Data!A1:B1"}"#;
        let result = try_edit(&mut workbook, edits, false);
        println!(
            "PROBE 7 {count}: put {} {:?} {:?} {} ms, merges left {}",
            &answer[..answer.len().min(60)],
            result.status,
            codes(&result),
            begin.elapsed().as_millis(),
            workbook
                .store
                .sheet_objects(0, "merge")
                .unwrap_or_default()
                .matches("area")
                .count()
        );
    }
}
