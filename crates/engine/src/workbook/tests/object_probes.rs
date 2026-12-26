//! Prints what edits do to merges, rules and protected ranges, and whether undo and redo
//! bring everything back.

use super::undo::{paged, protect_sheet, put_as_other, two_sheets};
use super::*;

const KINDS: [&str; 6] = [
    "merge",
    "validationRule",
    "conditionalFormat",
    "protectedRange",
    "note",
    "link",
];

struct Story {
    name: &'static str,
    objects: &'static [(&'static str, &'static str)],
    edits: &'static str,
}

fn rule(id: &str, areas: &str) -> String {
    format!(
        r#"{{"id":"{id}","areas":[{areas}],"condition":{{"formula":"=TRUE"}},"alert":{{"style":"stop"}}}}"#
    )
}

fn state_of(workbook: &Workbook) -> String {
    let store = workbook.store();
    let mut lines = Vec::new();
    for sheet in 0..2 {
        for kind in KINDS {
            let objects = store.sheet_objects(sheet, kind).unwrap_or_default();
            if objects != "[]" {
                lines.push(format!("    {sheet} {kind}: {objects}"));
            }
        }
        for row in 0..12 {
            for column in 0..6 {
                let cell = store.get_cell(sheet, row, column);
                let formula = formula_text(store, sheet, row, column);
                let text = cell.string().unwrap_or_default();
                if cell.num() != 0.0 || !text.is_empty() || !formula.is_empty() {
                    lines.push(format!(
                        "    {sheet} r{row}c{column}: {} {text} {formula}",
                        cell.num()
                    ));
                }
            }
        }
    }
    lines.join("\n")
}

fn edit(workbook: &mut Workbook, edits: &str) -> EditResult {
    workbook.edit(edits_from_json(edits).unwrap(), &EditOptions::default())
}

fn summary(result: &EditResult) -> String {
    let problems = result.problems.iter().map(|problem| {
        let place = problem.location.as_ref().map(ToString::to_string);
        format!("{:?} at {place:?}: {}", problem.code, problem.message)
    });
    format!(
        "{:?} {:?}",
        result.status,
        problems.collect::<Vec<_>>()
    )
}

fn run_and_take_back(name: &str, workbook: &mut Workbook, edits: &str) {
    let before = state_of(workbook);
    let made = edit(workbook, edits);
    let after = state_of(workbook);
    println!("\n== {name}\n  {}", summary(&made));
    if after == before {
        println!("  nothing changed");
        return;
    }
    println!("{after}");

    let undone = workbook.undo(&UndoOptions::default());
    let is_back = state_of(workbook) == before;
    println!("  undo {} same as before: {is_back}", summary(&undone));
    if !is_back {
        println!("{}", state_of(workbook));
    }
    let redone = workbook.redo(&UndoOptions::default());
    let is_again = state_of(workbook) == after;
    println!("  redo {} same as after: {is_again}", summary(&redone));
    if made.status == EditStatus::Refused {
        println!("  !! REFUSED BUT CHANGED");
    }
}

const MERGE_B2_C3: (&str, &str) = ("merge", r#"{"id":"m","area":"B2:C3"}"#);
const FORMAT_A1_C4: (&str, &str) = (
    "conditionalFormat",
    r#"{"id":"c","areas":["A1:C4"],"priority":1,"condition":{"formula":"=$A1>1"},"style":{}}"#,
);
const OPEN_RANGE: (&str, &str) = (
    "protectedRange",
    r#"{"id":"r","areas":["A1:A6"],"lockedWhen":"=$F1=\"Done\""}"#,
);

const STORIES: &[Story] = &[
    Story {
        name: "merge that overlaps another partly",
        objects: &[MERGE_B2_C3],
        edits: r#"[{"action":"mergeCells","target":"Data!A1:B2"}]"#,
    },
    Story {
        name: "merge inside an existing merge",
        objects: &[MERGE_B2_C3],
        edits: r#"[{"action":"mergeCells","target":"Data!B2:B3"}]"#,
    },
    Story {
        name: "two areas in one edit that overlap",
        objects: &[],
        edits: r#"[{"action":"mergeCells","target":"Data!A1:B2,B2:C3"}]"#,
    },
    Story {
        name: "two areas in one edit that grow from one merge",
        objects: &[MERGE_B2_C3],
        edits: r#"[{"action":"mergeCells","target":"Data!A2:B2,C3:D3"}]"#,
    },
    Story {
        name: "two merges in two edits of one list that overlap",
        objects: &[],
        edits: r#"[{"action":"mergeCells","target":"Data!A1:B2"},{"action":"mergeCells","target":"Data!B2:C3"}]"#,
    },
    Story {
        name: "clear formats of a merge",
        objects: &[MERGE_B2_C3, FORMAT_A1_C4],
        edits: r#"[{"action":"clearCells","target":"Data!B2:C3","parts":["styles"]}]"#,
    },
    Story {
        name: "merge moves content up in an open range",
        objects: &[OPEN_RANGE],
        edits: r#"[{"action":"clearCells","target":"Data!A1"},{"action":"mergeCells","target":"Data!A1:A2"}]"#,
    },
    Story {
        name: "then the moved row is done and is written",
        objects: &[OPEN_RANGE],
        edits: r#"[{"action":"clearCells","target":"Data!A1"},{"action":"mergeCells","target":"Data!A1:A2"},{"action":"writeCells","target":"Data!F2","values":"Done"},{"action":"writeCells","target":"Data!A2","values":7}]"#,
    },
    Story {
        name: "merge where one cell is closed",
        objects: &[("protectedRange", r#"{"id":"r","areas":["B2"]}"#)],
        edits: r#"[{"action":"mergeCells","target":"Data!A1:B2"}]"#,
    },
    Story {
        name: "whole columns with a merge that sticks out",
        objects: &[MERGE_B2_C3],
        edits: r#"[{"action":"mergeCells","target":"Data!A:B"}]"#,
    },
    Story {
        name: "all cells merged",
        objects: &[MERGE_B2_C3],
        edits: r#"[{"action":"mergeCells","target":"Data!A:XFD"}]"#,
    },
];

fn put_all(workbook: &mut Workbook, objects: &[(&str, &str)]) {
    for (kind, object) in objects {
        put_as_other(workbook, kind, object);
    }
}

#[test]
fn probe_stories() {
    for Story {
        name,
        objects,
        edits,
    } in STORIES
    {
        let mut workbook = two_sheets();
        put_all(&mut workbook, objects);
        run_and_take_back(name, &mut workbook, edits);
    }
}

#[test]
fn probe_rules_that_two_people_put_on_the_same_cells() {
    for (name, change) in [
        ("shrink the first", r#"{"areas":["B2:B3"]}"#),
        ("move the first away", r#"{"areas":["E2:E3"]}"#),
        ("only the alert of the first", r#"{"alert":{"style":"warning"}}"#),
    ] {
        let mut workbook = two_sheets();
        put_as_other(&mut workbook, "validationRule", &rule("v1", r#""B2:B5""#));
        put_as_other(&mut workbook, "validationRule", &rule("v2", r#""B4:B8""#));
        let edits = format!(
            r#"[{{"action":"setObject","sheetName":"Data","type":"validationRule","id":"v1","object":{change}}}]"#
        );
        run_and_take_back(name, &mut workbook, &edits);
    }
}

const WRITE_A1: &str = r#"[{"action":"writeCells","target":"Data!A1","values":7}]"#;
const WRITE_B2: &str = r#"[{"action":"writeCells","target":"Data!B2","values":7}]"#;

#[test]
fn probe_second_who_may_close_cells_for_everybody() {
    let mut workbook = two_sheets();
    let close_all = r#"[{"action":"setObject","sheetName":"Data","type":"protectedRange","object":{"areas":["A:Z"],"permission":"nobody has this"}}]"#;
    println!("\n== close all: {}", summary(&edit(&mut workbook, close_all)));
    println!("  write: {}", summary(&edit(&mut workbook, WRITE_A1)));
    let remove = r#"[{"action":"removeObject","sheetName":"Data","type":"protectedRange","id":"n0000000000000001-0000000001"}]"#;
    println!("  remove: {}", summary(&edit(&mut workbook, remove)));
    println!(
        "  undo: {}",
        summary(&workbook.undo(&UndoOptions::default()))
    );
}

#[test]
fn probe_second_undo_beside_others() {
    let second_rule = r#"[{"action":"setObject","sheetName":"Data","type":"validationRule","object":{"areas":["B4:B5"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}}]"#;
    let clear_rule =
        r#"[{"action":"clearCells","target":"Data!B4","parts":["validationRules"]}]"#;
    let remove_merge =
        r#"[{"action":"removeObject","sheetName":"Data","type":"merge","id":"m"}]"#;
    let changed_v1 = r#"{"id":"v1","areas":["B2:B3","B6:B10"],"condition":{"formula":"=FALSE"},"alert":{"style":"stop"}}"#;
    let new_v3 = rule("v3", r#""B4:B5""#);
    for (name, mine, kind, theirs) in [
        ("my rule took cells, they change the first", second_rule, "validationRule", changed_v1),
        ("I cleared B4, they put a rule on B4:B5", clear_rule, "validationRule", new_v3.as_str()),
        ("I unmerged, they merge B1:B2", remove_merge, "merge", r#"{"id":"m2","area":"B1:B2"}"#),
        ("I unmerged, they note B2", remove_merge, "note", r#"{"id":"n","cell":"C3","text":"Theirs"}"#),
    ] {
        let mut workbook = two_sheets();
        put_as_other(&mut workbook, "validationRule", &rule("v1", r#""B2:B10""#));
        put_all(&mut workbook, &[MERGE_B2_C3]);
        println!("\n== {name}\n  {}", summary(&edit(&mut workbook, mine)));
        put_as_other(&mut workbook, kind, theirs);
        let undone = workbook.undo(&UndoOptions::default());
        println!("  undo {}\n{}", summary(&undone), state_of(&workbook));
        let redone = workbook.redo(&UndoOptions::default());
        println!("  redo {}\n{}", summary(&redone), state_of(&workbook));
    }
}

#[test]
fn probe_second_partly() {
    for (name, range, edits) in [
        (
            "one of two areas is pushed off",
            r#"{"id":"r","areas":["F1048576","A1"],"lockedWhen":"=FALSE"}"#,
            r#"[{"action":"insertCells","target":"Data!F3","shift":"down"}]"#,
        ),
        (
            "all of it is pushed off",
            r#"{"id":"r","areas":["F1048576"],"lockedWhen":"=FALSE"}"#,
            r#"[{"action":"insertCells","target":"Data!F3","shift":"down"}]"#,
        ),
        (
            "two rules on the same cells in one list",
            r#"{"id":"r","areas":["D1"]}"#,
            r#"[{"action":"setObject","sheetName":"Data","type":"validationRule","object":{"areas":["B2:B5"],"condition":{"formula":"=TRUE"},"alert":{"style":"stop"}}},{"action":"setObject","sheetName":"Data","type":"validationRule","object":{"areas":["B4:B8"],"condition":{"formula":"=FALSE"},"alert":{"style":"stop"}}}]"#,
        ),
    ] {
        let mut workbook = two_sheets();
        put_as_other(&mut workbook, "protectedRange", range);
        run_and_take_back(name, &mut workbook, edits);
    }

    for edits in [
        r#"[{"action":"mergeCells","target":"Data!A1:B2"}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:B3","parts":["content","validationRules","styles","notes","links"]}]"#,
    ] {
        let mut workbook = two_sheets();
        put_as_other(&mut workbook, "validationRule", &rule("v1", r#""A1:B6""#));
        put_as_other(&mut workbook, "protectedRange", r#"{"id":"r","areas":["B2"]}"#);
        let before = state_of(&workbook);
        let options = EditOptions {
            on_refused_cell: OnRefusedCell::Skip,
            ..EditOptions::default()
        };
        let made = workbook.edit(edits_from_json(edits).unwrap(), &options);
        println!("\n== skip: {edits}\n  {}\n{}", summary(&made), state_of(&workbook));
        workbook.undo(&UndoOptions::default());
        println!("  undo same as before: {}", state_of(&workbook) == before);
    }
}

/// Column D isn't loaded.
#[test]
fn probe_second_cells_that_are_not_loaded() {
    for target in ["Data!A1:B2", "Data!C1:D2", "Data!A:B", "Data!D:D"] {
        let mut workbook = paged();
        let edits = format!(r#"[{{"action":"mergeCells","target":"{target}"}}]"#);
        let made = edit(&mut workbook, &edits);
        println!("\n== not loaded, {target}: {}", summary(&made));
    }
}

/// A value under a merge that I make again.
#[test]
fn probe_second_a_redone_merge_hides_somebody_elses_value() {
    let mut workbook = two_sheets();
    edit(
        &mut workbook,
        r#"[{"action":"writeCells","target":"Data!E1","values":{"formula":"=SUM(A1:B2)"}}]"#,
    );
    edit(
        &mut workbook,
        r#"[{"action":"mergeCells","target":"Data!A1:B2"}]"#,
    );
    workbook.undo(&UndoOptions::default());
    write_as_other(&mut workbook, (1, 1), Content::Number(99.0));
    let redone = workbook.redo(&UndoOptions::default());
    let sum = workbook.store().get_cell(0, 0, 4).num();
    println!("\n== redo of my merge over their 99: {}, sum {sum}", summary(&redone));
    println!("{}", state_of(&workbook));
    println!("  my own write there: {}", summary(&edit(&mut workbook, WRITE_B2)));
}

#[test]
fn probe_a_protected_sheet() {
    for edits in [
        r#"[{"action":"setObject","sheetName":"Data","type":"protectedRange","object":{"areas":["A1"]}}]"#,
        r#"[{"action":"removeObject","sheetName":"Data","type":"protectedRange","id":"r"}]"#,
        r#"[{"action":"removeObject","sheetName":"Data","type":"merge","id":"m"}]"#,
        r#"[{"action":"clearCells","target":"Data!A1:D8","parts":["notes","validationRules","styles"]}]"#,
    ] {
        let mut workbook = two_sheets();
        put_all(
            &mut workbook,
            &[
                MERGE_B2_C3,
                ("protectedRange", r#"{"id":"r","areas":["D8"]}"#),
                ("note", r#"{"id":"n","cell":"D8","text":"Old"}"#),
            ],
        );
        protect_sheet(&mut workbook);
        run_and_take_back(edits, &mut workbook, edits);
    }
}

/// My merge is undone after somebody has written into it, or has put a rule there.
#[test]
fn probe_the_undo_of_a_merge_beside_somebody_else() {
    for kind in ["value in a covered cell", "value in the corner", "rule"] {
        let mut workbook = two_sheets();
        put_as_other(&mut workbook, "validationRule", &rule("v1", r#""A1:B6""#));
        let made = edit(
            &mut workbook,
            r#"[{"action":"mergeCells","target":"Data!A1:B2"}]"#,
        );
        match kind {
            "value in a covered cell" => {
                write_as_other(&mut workbook, (1, 1), Content::Number(99.0));
            }
            "value in the corner" => {
                write_as_other(&mut workbook, (0, 0), Content::Number(99.0));
            }
            _ => put_as_other(&mut workbook, "validationRule", &rule("v2", r#""B1:B2""#)),
        }
        println!("\n== merge, then {kind}\n  {}", summary(&made));
        let undone = workbook.undo(&UndoOptions::default());
        println!("  undo {}\n{}", summary(&undone), state_of(&workbook));
        let redone = workbook.redo(&UndoOptions::default());
        println!("  redo {}\n{}", summary(&redone), state_of(&workbook));
    }
}
