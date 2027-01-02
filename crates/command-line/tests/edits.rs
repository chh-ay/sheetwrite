//! Runs the built program with lists of edits and checks its output and the files it writes.

// Clippy lets only test code unwrap, and it knows that code by this attribute.
#[cfg(test)]
#[path = "commands/support.rs"]
mod support;

#[cfg(test)]
#[path = "edits/files.rs"]
mod files;

#[cfg(test)]
#[path = "edits/locks.rs"]
mod locks;

use std::path::PathBuf;
use std::process::Command;
use std::{fs, io};

use serde_json::{json, Value};

use crate::files::{new_path, sheet_xml, write_edits};
use crate::support::{one_sheet, run, run_for_json, write_workbook, Written};

const ROWS: &str = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>A1+1</f><v>2</v></c></row>\
                    <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\"><f>B1*A2</f><v>4</v></c></row>";

#[test]
fn edits_show_every_changed_cell_and_save_only_when_asked() {
    let book = one_sheet("edit-preview.xlsx", ROWS);
    let original = fs::read(&book).unwrap();
    let edits = write_edits(
        "edit-preview.json",
        &json!([
            {"action": "writeCells", "target": "data!A1", "values": 5},
            {"action": "writeCells", "target": "Data!C1:C2", "values": {"formula": "=B1&\"<\""}},
            {"action": "clearCells", "target": "Data!A2"},
        ]),
    );
    let expected = |saved_to: Value| {
        json!({
            "savedTo": saved_to, "status": "changed", "problems": [], "omittedProblemCount": 0,
            "writtenCount": 4, "omittedWrittenCount": 0,
            "written": [
                {"cell": "Data!A1", "before": 1, "after": 5},
                {"cell": "Data!C1", "before": null, "after": {"formula": "=B1&\"<\""}},
                {"cell": "Data!A2", "before": 2, "after": null},
                {"cell": "Data!C2", "before": null, "after": {"formula": "=B2&\"<\""}},
            ],
            "results": {
                "now": "2026-01-01T00:00:00", "seed": 0, "formulaCount": 4, "changedCount": 4,
                "otherLastDigitsCount": 0, "changesByItselfCount": 0, "circularCount": 0,
                "omittedCount": 0,
                "changes": [
                    {"cell": "Data!B1", "formula": "=A1+1", "saved": 2, "calculated": 6},
                    {"cell": "Data!C1", "formula": "=B1&\"<\"", "saved": null, "calculated": "6<"},
                    {"cell": "Data!B2", "formula": "=B1*A2", "saved": 4, "calculated": 0},
                    {"cell": "Data!C2", "formula": "=B2&\"<\"", "saved": null, "calculated": "0<"},
                ],
            },
        })
    };

    let command = [
        "edit",
        &book,
        "--edits",
        &edits,
        "--now",
        "2026-01-01T00:00",
    ];
    assert_eq!(run_for_json(&command), (0, expected(Value::Null)));

    let output = new_path("edit-saved.xlsx");
    let save = [&command[..], &["--output", &output]].concat();
    assert_eq!(run_for_json(&save), (0, expected(json!(output))));
    assert!(sheet_xml(&output).ends_with(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>5</v></c><c r=\"B1\"><f>A1+1</f><v>6</v></c>\
         <c r=\"C1\" t=\"str\"><f>B1&amp;&quot;&lt;&quot;</f><v>6&lt;</v></c></row>\
         <row r=\"2\"><c r=\"B2\"><f>B1*A2</f><v>0</v></c>\
         <c r=\"C2\" t=\"str\"><f>B2&amp;&quot;&lt;&quot;</f><v>0&lt;</v></c></row></sheetData></worksheet>"
    ));
    assert_eq!(
        fs::read(&book).unwrap(),
        original,
        "the workbook itself stays"
    );

    let again = run(&save);
    assert_eq!(again.exit_code, 4);
    assert!(
        again.messages.contains("exists already"),
        "{}",
        again.messages
    );
}

#[test]
fn recalc_and_edit_can_save_in_place() {
    let stale = ROWS.replace("<v>4</v>", "<v>99</v>");
    let book = one_sheet("in-place.xlsx", &stale);

    assert_eq!(run(&["recalc", &book, "--in-place"]).exit_code, 0);
    assert!(sheet_xml(&book).contains("<f>B1*A2</f><v>4</v>"));

    let edits = write_edits(
        "in-place.json",
        &json!([{"action": "writeCells", "target": "Data!A2", "values": 10}]),
    );
    assert_eq!(
        run(&["edit", &book, "--edits", &edits, "--in-place"]).exit_code,
        0
    );
    assert!(sheet_xml(&book).contains("<f>B1*A2</f><v>20</v>"));

    let bytes = fs::read(&book).unwrap();
    let ran = run(&["edit", &book, "--edits", &edits, "--in-place"]);
    assert_eq!(ran.exit_code, 0);
    assert!(ran.output.contains("Nothing to save"), "{}", ran.output);
    assert_eq!(fs::read(&book).unwrap(), bytes);
}

/// The file's result of a replaced formula is what the others read, also where ours is another one.
/// `F9` has a wrong result too, but it reads nothing that changes.
#[test]
fn an_edit_renews_every_result_that_depends_on_it() {
    let stale = "<row r=\"9\"><c r=\"F9\"><f>1+1</f><v>99</v></c></row>";
    for (name, rows, edited, values, emptied, renewed) in [
        (
            "replaced",
            "<row r=\"1\"><c r=\"A1\"><f>1+1</f><v>99</v></c>\
             <c r=\"B1\"><f>A1*2</f><v>198</v></c></row>",
            "A1",
            json!(2),
            json!([]),
            json!([["Data!B1", 198, 4]]),
        ),
        (
            "same-result",
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\"><f>IF(A1&gt;0,5,6)</f><v>7</v></c></row>",
            "A1",
            json!(2),
            json!([]),
            json!([["Data!B1", 7, 5]]),
        ),
        (
            "chosen-while-running",
            "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
             <c r=\"B1\"><f>IF(INDIRECT(\"A1\")&gt;0,5,6)</f><v>7</v></c></row>",
            "A1",
            json!(2),
            json!([]),
            json!([["Data!B1", 7, 5]]),
        ),
        (
            "hidden-row",
            "<row r=\"1\"><c r=\"A1\"><v>10</v></c></row>\
             <row r=\"2\" hidden=\"1\"><c r=\"A2\"><v>5</v></c></row>\
             <row r=\"3\"><c r=\"A3\"><f>SUBTOTAL(109,A1:A2)</f><v>10</v></c>\
             <c r=\"B3\"><f>A3*2</f><v>20</v></c></row>",
            "A3",
            json!(15),
            json!([]),
            json!([["Data!B3", 20, 30]]),
        ),
        (
            "old-array",
            "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:A2\">1+2</f><v>3</v></c>\
             <c r=\"B1\"><f>A2+1</f><v>4</v></c></row><row r=\"2\"><c r=\"A2\"><v>3</v></c></row>",
            "A1:A2",
            json!([[3], [null]]),
            json!([["Data!A2", 3]]),
            json!([["Data!B1", 4, 1]]),
        ),
        (
            "unknown-array",
            "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" ref=\"A1:A2\">MYMACRO(1)</f><v>1</v></c>\
             <c r=\"B1\"><f>A2+1</f><v>3</v></c></row><row r=\"2\"><c r=\"A2\"><v>2</v></c></row>",
            "A1",
            json!(1),
            json!([["Data!A2", 2]]),
            json!([["Data!B1", 3, 1]]),
        ),
    ] {
        let edits = json!([{
            "action": "writeCells", "target": format!("Data!{edited}"), "values": values
        }]);
        let all_rows = format!("{rows}{stale}");
        let (report, xml) = edit_and_save(&format!("depends-{name}"), &all_rows, &edits);

        let written = report["written"].as_array().unwrap().iter();
        let blank = written.filter(|one| one["after"].is_null());
        let found_empty: Vec<_> = blank.map(|one| json!([one["cell"], one["before"]])).collect();
        let changes = report["results"]["changes"].as_array().unwrap().iter();
        let found: Vec<_> = changes
            .map(|one| json!([one["cell"], one["saved"], one["calculated"]]))
            .collect();
        assert_eq!((json!(found_empty), json!(found)), (emptied, renewed), "{name}");
        assert!(xml.contains(stale), "{name}: {xml}");
    }
}

/// `B3` shows 3 before and after, but then it holds a value of its own that blocks the array.
/// `C2` is wrong in the file, behind a first cell that is right.
#[test]
fn the_cells_that_arrays_fill_are_compared_and_reported() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
                <c r=\"B1\" cm=\"1\"><f t=\"array\" ref=\"B1:B3\">A1*{1;2;3}</f><v>1</v></c>\
                <c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C2\">{1;2}</f><v>1</v></c></row>\
                <row r=\"2\"><c r=\"B2\"><v>2</v></c><c r=\"C2\"><v>9</v></c></row>\
                <row r=\"3\"><c r=\"B3\"><v>3</v></c></row>";
    let edits = json!([{"action": "writeCells", "target": "Data!B3", "values": 3}]);
    let (report, _) = edit_and_save("filled-cells", rows, &edits);

    assert_eq!(
        report["written"],
        json!([{"cell": "Data!B3", "before": 3, "after": 3}])
    );
    let problem = &report["problems"][0];
    assert_eq!(
        (&problem["location"], &problem["message"]),
        (
            &json!("Data!C2"),
            &json!(
                "This program gets 2 where the file has 9. The cell doesn't depend on the edits, \
                 so it stays as it was."
            )
        )
    );
}

fn changed_results(report: &Value) -> (&Value, &Value) {
    let results = &report["results"];
    (&results["changedCount"], &results["changes"])
}

/// Whoever names a new file opens it next.
#[test]
fn an_edit_that_changes_nothing_still_writes_the_named_file() {
    let stale = ROWS.replace("<v>4</v>", "<v>99</v>");
    let book = one_sheet("same-values.xlsx", &stale);
    let edits = write_edits(
        "same-values.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 1}]),
    );
    let output = new_path("same-values-saved.xlsx");

    let (exit_code, report) =
        run_for_json(&["edit", &book, "--edits", &edits, "--output", &output]);
    assert_eq!(
        (exit_code, &report["status"], &report["savedTo"]),
        (0, &json!("unchanged"), &json!(output))
    );
    assert_eq!(
        changed_results(&report),
        (&json!(0), &json!([])),
        "{report}"
    );
    assert_eq!(fs::read(&output).unwrap(), fs::read(&book).unwrap());
}

#[test]
fn the_report_counts_only_cells_that_hold_something_else_now() {
    let book = one_sheet("partly-same.xlsx", ROWS);
    let edits = write_edits(
        "partly-same.json",
        &json!([{"action": "writeCells", "target": "Data!A1:A2", "values": [[1], [7]]}]),
    );

    let (_, report) = run_for_json(&["edit", &book, "--edits", &edits]);
    let expected = json!([{"cell": "Data!A2", "before": 2, "after": 7}]);
    assert_eq!(
        (&report["writtenCount"], &report["written"]),
        (&json!(1), &expected)
    );
}

#[test]
fn a_saved_file_is_no_failure_when_nobody_reads_the_report() {
    let book = one_sheet("closed-output.xlsx", ROWS);
    let edits = write_edits(
        "closed-output.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]),
    );
    let output = new_path("closed-output-saved.xlsx");

    let (_, closed_pipe) = io::pipe().unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_sheetwrite"))
        .args(["edit", &book, "--edits", &edits, "--output", &output])
        .stdout(closed_pipe)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(0));
    assert!(sheet_xml(&output).contains("<f>B1*A2</f><v>12</v>"));
}

/// Both runs are in one process, whose clock no other test here may set.
#[test]
fn each_run_calculates_with_its_own_time() {
    let book = one_sheet(
        "two-times.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>YEAR(NOW())</f></c></row>",
    );
    for year in [2020, 2031] {
        let now = format!("{year}-05-01T00:00");
        let command_line = ["sheetwrite", "recalc", &book, "--now", &now, "--json"];
        let mut output = Vec::new();
        sheetwrite_command_line::run(command_line.map(Into::into), &mut output, &mut io::sink());
        let report: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(report["changes"][0]["calculated"], json!(year));
    }
}

#[test]
fn a_refusal_says_how_many_problems_it_leaves_out() {
    let book = one_sheet("many-problems.xlsx", ROWS);
    let edit = json!({"action": "writeCells", "target": "Other!A1", "values": 1});
    let edits = write_edits("many-problems.json", &json!(vec![edit; 1_003]));
    let command = ["edit", &book, "--edits", &edits];

    let (exit_code, report) = run_for_json(&command);
    let listed_count = report["problems"].as_array().unwrap().len();
    assert_eq!(
        (exit_code, listed_count, &report["omittedProblemCount"]),
        (4, 1_000, &json!(3))
    );
    assert!(run(&command).messages.ends_with("and 3 more problems\n"));
}

/// Each refusal leaves no new file.
#[test]
fn what_cannot_be_done_is_refused_with_its_reason() {
    let array = "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:A2\">{1;2}</f><v>1</v></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>";
    let write = |target: &str, values: Value| json!([{"action": "writeCells", "target": target, "values": values}]);

    for (name, rows, edits, exit_code, code) in [
        (
            "array",
            array,
            write("Data!A2", json!(5)),
            4,
            "splits-spill",
        ),
        (
            "sheet",
            ROWS,
            write("Other!A2", json!(5)),
            4,
            "sheet-not-found",
        ),
        (
            "syntax",
            ROWS,
            write("Data!A2", json!({"formula": "=SUM("})),
            4,
            "formula-syntax",
        ),
        (
            "dynamic",
            ROWS,
            write("Data!D1", json!({"formula": "=SEQUENCE(3)"})),
            4,
            "edit-not-supported",
        ),
        (
            "height",
            ROWS,
            json!([{"action": "setRowLayout", "target": "Data!1:1", "hidden": true}]),
            4,
            "edit-not-supported",
        ),
        (
            "unknown",
            ROWS,
            json!([{"action": "paint"}]),
            2,
            "unknown-edit",
        ),
        (
            "macro",
            ROWS,
            write("Data!D1", json!({"formula": "=MYMACRO(1)"})),
            4,
            "unknown-name",
        ),
    ] {
        let book = one_sheet(&format!("refused-{name}.xlsx"), rows);
        let list = write_edits(&format!("refused-{name}.json"), &edits);
        let output = new_path(&format!("refused-{name}-saved.xlsx"));

        let (exit, report) = run_for_json(&["edit", &book, "--edits", &list, "--output", &output]);

        assert_eq!(
            (exit, &report["problems"][0]["code"]),
            (exit_code, &json!(code)),
            "{name}"
        );
        assert!(!PathBuf::from(&output).exists(), "{name}");
    }
}

#[test]
fn the_column_names_of_a_table_stay() {
    let book = write_workbook(&Written {
        file_name: "table-header.xlsx",
        after_sheets: "",
        sheets: &[(
            "Data",
            "<sheetData><row r=\"1\"><c r=\"B1\" t=\"str\"><v>Price</v></c></row></sheetData>",
        )],
        table: Some(
            "ref=\"B1:B2\"><tableColumns count=\"1\"><tableColumn id=\"1\" name=\"Price\"/>\
             </tableColumns>",
        ),
        pivot: None,
        formats: None,
    });

    for (target, exit_code) in [
        ("Data!B1", 4),
        ("Data!A1:B1", 4),
        ("Data!B2", 0),
        ("Data!C1", 0),
    ] {
        let edits = write_edits(
            "table-header.json",
            &json!([{"action": "writeCells", "target": target, "values": "New"}]),
        );
        let ran = run(&["edit", book.to_str().unwrap(), "--edits", &edits]);
        assert_eq!(ran.exit_code, exit_code, "{target}: {}", ran.messages);
    }
}

/// Excel shows only the part of the result that fits the area.
#[test]
fn recalc_refuses_an_old_array_formula_whose_result_has_another_size() {
    for (name, formula, area, exit_code) in [
        ("fits", "{1;2}", "C1:C2", 0),
        ("one-cell", "{1;2}", "C1", 4),
        ("too-small", "{1;2;3}", "C1:C2", 4),
        ("one-value", "SUM({1;2})", "C1", 0),
    ] {
        let book = one_sheet(
            &format!("old-array-{name}.xlsx"),
            &format!(
                "<row r=\"1\"><c r=\"C1\"><f t=\"array\" ref=\"{area}\">{formula}</f><v>1</v></c></row>"
            ),
        );

        assert_eq!(run(&["recalc", &book]).exit_code, exit_code, "{name}");
    }
}

#[test]
fn a_new_file_keeps_the_ending_of_the_workbook() {
    let book = one_sheet("ending.xlsx", ROWS);

    let in_capitals = new_path("ending-in-capitals.XLSX");
    assert_eq!(
        run(&["recalc", &book, "--output", &in_capitals]).exit_code,
        0
    );

    let ran = run(&["recalc", &book, "--output", &new_path("ending.xlsm")]);

    assert_eq!(ran.exit_code, 2);
    assert!(
        ran.messages.contains("needs the ending .xlsx"),
        "{}",
        ran.messages
    );
}

/// A wrong result in the file, such as 99 for `1+1`, stands for one where the engine differs from
/// Excel: an edit of another cell must not replace it.
#[test]
fn an_edit_writes_only_the_results_that_it_changes() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>A1*2</f><v>2</v></c>\
                <c r=\"C1\"><f>1+1</f><v>99</v></c>\
                <c r=\"D1\"><f t=\"array\" ref=\"D1:D2\">{1;2}</f><v>7</v></c>\
                <c r=\"E1\"><f>A1+C1</f><v>100</v></c></row>\
                <row r=\"2\"><c r=\"C2\"><f>C1*A2</f><v>98</v></c><c r=\"D2\"><v>8</v></c></row>";
    let book = one_sheet("unreached.xlsx", rows);
    let edits = write_edits(
        "unreached.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]),
    );
    let output = new_path("unreached-saved.xlsx");

    let (exit_code, report) =
        run_for_json(&["edit", &book, "--edits", &edits, "--output", &output]);

    assert_eq!(
        (exit_code, &report["results"]["changedCount"]),
        (0, &json!(2))
    );
    let saved = rows
        .replace(
            "<v>1</v></c><c r=\"B1\"><f>A1*2</f><v>2</v>",
            "<v>5</v></c><c r=\"B1\"><f>A1*2</f><v>10</v>",
        )
        .replace("<v>100</v>", "<v>7</v>");
    let xml = sheet_xml(&output);
    assert!(xml.contains(&saved), "{xml}");
}

/// Edits the workbook with one sheet, and gives the report and the sheet's XML afterwards.
fn edit_and_save(name: &str, rows: &str, edits: &Value) -> (Value, String) {
    let book = one_sheet(&format!("{name}.xlsx"), rows);
    let edits_path = write_edits(&format!("{name}.json"), edits);
    let output = new_path(&format!("{name}-saved.xlsx"));

    let (exit_code, report) =
        run_for_json(&["edit", &book, "--edits", &edits_path, "--output", &output]);

    assert_eq!(exit_code, 0, "{name}: {report}");
    (report, sheet_xml(&output))
}

#[test]
fn a_result_that_changes_by_very_little_is_saved() {
    let (report, xml) = edit_and_save(
        "little-change",
        "<row r=\"1\"><c r=\"A1\"><v>10000000000</v></c>\
         <c r=\"B1\"><f>A1</f><v>10000000000</v></c></row>",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 10_000_000_001_i64}]),
    );

    assert_eq!(report["results"]["changedCount"], 1);
    assert!(xml.contains("<f>A1</f><v>10000000001</v>"), "{xml}");
}

#[test]
fn clearing_the_last_cell_of_a_sheet_reaches_the_formulas_that_read_it() {
    let (report, xml) = edit_and_save(
        "cleared-last-cell",
        "<row r=\"1\"><c r=\"A1\"><f>SUM(B:B)</f><v>5</v></c></row>\
         <row r=\"10\"><c r=\"B10\"><v>5</v></c></row>",
        &json!([{"action": "clearCells", "target": "Data!B10"}]),
    );

    assert_eq!(report["results"]["changedCount"], 1);
    assert!(xml.contains("<f>SUM(B:B)</f><v>0</v>"), "{xml}");
}

#[test]
fn a_spill_can_grow_past_the_last_used_row_and_column() {
    let sequence = |area: &str, rows: &str, columns: &str| {
        format!(
            "<c r=\"A2\" cm=\"1\"><f t=\"array\" ref=\"{area}\">_xlfn.SEQUENCE({rows},{columns})</f>\
             <v>1</v></c>"
        )
    };
    let before = format!(
        "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>SUM(A2:B9)</f><v>1</v></c></row>\
         <row r=\"2\">{}</row>",
        sequence("A2", "A1", "A1")
    );

    let (_, xml) = edit_and_save(
        "grown-spill",
        &before,
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 12}]),
    );

    assert!(xml.contains(&sequence("A2:L13", "A1", "A1")), "{xml}");
    assert!(xml.contains("<c r=\"L13\"><v>144</v></c>"), "{xml}");
}

/// The first cell stays 1 in all of them.
#[test]
fn an_array_that_changes_behind_its_first_cell_is_listed() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\"><v>7</v></c>\
                <c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C2\">_xlfn.SEQUENCE(A1)</f><v>1</v></c>\
                <c r=\"D1\" cm=\"1\"><f t=\"array\" ref=\"D1:E1\">_xlfn.HSTACK(1,B1)</f><v>1</v></c>\
                <c r=\"E1\"><v>7</v></c></row><row r=\"2\"><c r=\"C2\"><v>2</v></c></row>";

    for (name, target, value, cell, saved_area, area) in [
        ("grows", "Data!A1", 3, "Data!C1", "Data!C1:C2", "Data!C1:C3"),
        ("shrinks", "Data!A1", 1, "Data!C1", "Data!C1:C2", "Data!C1"),
        ("other", "Data!B1", 8, "Data!D1", "Data!D1:E1", "Data!D1:E1"),
    ] {
        let edits = json!([{"action": "writeCells", "target": target, "values": value}]);

        let (report, _) = edit_and_save(&format!("array-{name}"), rows, &edits);

        assert_eq!(report["results"]["changedCount"], 1, "{name}");
        let change = &report["results"]["changes"][0];
        assert_eq!(change["cell"], cell, "{name}");
        assert_eq!(
            (&change["savedArea"], &change["area"]),
            (&json!(saved_area), &json!(area)),
            "{name}"
        );
    }
}

/// Row 1,048,577 is missing in Excel too, so `#SPILL!`, saved as `#VALUE!`, is right.
#[test]
fn a_spill_past_the_end_of_an_excel_sheet_is_an_error() {
    let rows = "<row r=\"2\"><c r=\"A2\" cm=\"1\" t=\"e\"><f t=\"array\" ref=\"A2\">\
                _xlfn.SEQUENCE(1048576)</f><v>#VALUE!</v></c></row>";
    let book = one_sheet("past-excels-end.xlsx", rows);

    let (exit_code, report) = run_for_json(&["recalc", &book]);

    assert_eq!((exit_code, &report["changedCount"]), (0, &json!(0)));
}

/// Another program changed A1 and left the old result in B1.
#[test]
fn recalc_saves_other_last_digits_without_calling_them_a_change() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>10000000001</v></c>\
                <c r=\"B1\"><f>A1</f><v>10000000000</v></c></row>";
    let book = one_sheet("last-digits.xlsx", rows);

    let (exit_code, report) = run_for_json(&["recalc", &book, "--in-place"]);

    let counts = [&report["changedCount"], &report["otherLastDigitsCount"]];
    assert_eq!((exit_code, counts), (0, [&json!(0), &json!(1)]));
    let xml = sheet_xml(&book);
    assert!(xml.contains("<f>A1</f><v>10000000001</v>"), "{xml}");
}

/// The text of a formula can spell an error.
#[test]
fn a_text_that_reads_like_an_error_stays_a_text() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
                <c r=\"B1\" t=\"str\"><f>IF(A1=1,\"\",\"#N/A\")</f><v></v></c>\
                <c r=\"C1\"><f>IF(A1=1,0,NA())</f><v>0</v></c></row>";

    let (report, xml) = edit_and_save(
        "error-text",
        rows,
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 2}]),
    );

    let changes = report["results"]["changes"].as_array().unwrap();
    let calculated: Vec<_> = changes.iter().map(|change| &change["calculated"]).collect();
    assert_eq!(calculated, [&json!("#N/A"), &json!({"error": "#N/A"})]);
    assert!(xml.contains("<c r=\"B1\" t=\"str\">"), "{xml}");
    assert!(xml.contains("<c r=\"C1\" t=\"e\">"), "{xml}");
}

/// Before the edit, `SUMM` can't be calculated here.
#[test]
fn a_corrected_formula_reaches_the_cells_that_read_it() {
    let rows = "<row r=\"1\"><c r=\"A1\" t=\"e\"><f>SUMM(1,2)</f><v>#NAME?</v></c>\
                <c r=\"B1\" t=\"e\"><f>A1+1</f><v>#NAME?</v></c>\
                <c r=\"C1\"><f>1+1</f><v>99</v></c></row>";
    let book = one_sheet("corrected.xlsx", rows);
    let edits = write_edits(
        "corrected.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": {"formula": "=SUM(1,2)"}}]),
    );
    let output = new_path("corrected-saved.xlsx");

    let ran = run(&["edit", &book, "--edits", &edits, "--output", &output]);

    assert_eq!(ran.exit_code, 0, "{}", ran.messages);
    let xml = sheet_xml(&output);
    assert!(
        xml.contains(
            "<c r=\"A1\"><f>SUM(1,2)</f><v>3</v></c><c r=\"B1\"><f>A1+1</f><v>4</v></c>\
             <c r=\"C1\"><f>1+1</f><v>99</v></c>"
        ),
        "{xml}"
    );
}

/// An edit would go in beside the old cell, which this and other programs then read.
#[test]
fn a_row_with_cells_out_of_order_or_twice_is_refused() {
    for (name, cells) in [
        ("order", "<c r=\"B1\"><v>2</v></c><c r=\"A1\"><v>1</v></c>"),
        ("twice", "<c r=\"A1\"><v>1</v></c><c r=\"A1\"><v>2</v></c>"),
    ] {
        let book = one_sheet(
            &format!("cells-{name}.xlsx"),
            &format!("<row r=\"1\">{cells}</row>"),
        );
        let edits = write_edits(
            &format!("cells-{name}.json"),
            &json!([{"action": "writeCells", "target": "Data!A1", "values": 9}]),
        );
        let output = new_path(&format!("cells-{name}-saved.xlsx"));

        let ran = run(&["edit", &book, "--edits", &edits, "--output", &output]);

        assert_eq!(ran.exit_code, 4, "{name}");
        assert!(ran.messages.contains("not in order"), "{}", ran.messages);
        assert!(!PathBuf::from(&output).exists(), "{name}");
    }
}

#[test]
fn a_read_only_file_is_not_replaced() {
    let book = one_sheet("read-only.xlsx", &ROWS.replace("<v>4</v>", "<v>99</v>"));
    let original = fs::read(&book).unwrap();
    let mut permissions = fs::metadata(&book).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&book, permissions).unwrap();

    let ran = run(&["recalc", &book, "--in-place"]);

    assert_eq!(ran.exit_code, 4);
    assert!(ran.messages.contains("read-only"), "{}", ran.messages);
    assert_eq!(fs::read(&book).unwrap(), original);
    fs::remove_file(&book).unwrap();
}

/// The file's 100 stands for a result of Excel where the engine gets another one. A new result built
/// on the engine's own is saved, but not in silence.
#[test]
fn a_new_result_is_doubtful_where_the_old_one_already_differed() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>1+1</f><v>99</v></c>\
                <c r=\"C1\"><f>A1+B1</f><v>100</v></c><c r=\"D1\"><f>A1*2</f><v>2</v></c>\
                <c r=\"E1\"><f>F1+A1</f><v>0</v></c><c r=\"F1\"><f>E1</f><v>0</v></c></row>";
    let book = one_sheet("doubtful.xlsx", rows);
    let edits = write_edits(
        "doubtful.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 2}]),
    );

    let (exit_code, report) = run_for_json(&["edit", &book, "--edits", &edits]);

    assert_eq!(exit_code, 0);
    let problems: Vec<_> = report["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| (&problem["code"], &problem["message"]))
        .collect();
    assert_eq!(
        problems,
        [
            (
                &json!("saved-result-differs"),
                &json!(
                    "Before the edits this program already got 3 where the file has 100, so the new \
                     result may be wrong too."
                )
            ),
            (
                &json!("saved-result-differs"),
                &json!(
                    "This program gets 2 where the file has 99. The cell doesn't depend on the \
                     edits, so it stays as it was."
                )
            ),
            (
                &json!("circular-reference"),
                &json!("The formula is part of a circular reference and keeps its old result.")
            ),
        ]
    );
}

/// Excel calculates them with every edit. If they kept the file's results, a new sum over them
/// would not fit the cells that it adds.
#[test]
fn results_that_follow_the_clock_are_renewed_with_an_edit() {
    let unrelated = "<c r=\"B1\"><f>1+1</f><v>99</v></c>";
    let yesterday = [
        json!({"cell": "Data!C1", "formula": "=TODAY()+A1", "saved": 46_024, "calculated": 46_025}),
        json!({"cell": "Data!D1", "formula": "=C1*2", "saved": 92_048, "calculated": 92_050}),
    ];
    let sum =
        json!({"cell": "Data!H1", "formula": "=SUM(C1:D1)", "saved": null, "calculated": 138_075});

    for (saved_days, renewed) in [([46_024, 92_048], &yesterday[..]), ([46_025, 92_050], &[])] {
        for (value, new_result) in [
            (json!({"formula": "=SUM(C1:D1)"}), Some(&sum)),
            (json!(5), None),
        ] {
            let rows = format!(
                "<row r=\"1\"><c r=\"A1\"><v>2</v></c>{unrelated}\
                 <c r=\"C1\"><f>TODAY()+A1</f><v>{}</v></c>\
                 <c r=\"D1\"><f>C1*2</f><v>{}</v></c></row>",
                saved_days[0], saved_days[1]
            );
            let book = one_sheet("clock.xlsx", &rows);
            let edits = write_edits(
                "clock.json",
                &json!([{"action": "writeCells", "target": "Data!H1", "values": value}]),
            );
            let output = new_path("clock-saved.xlsx");
            let command = [
                "edit",
                &book,
                "--edits",
                &edits,
                "--now",
                "2026-01-01T00:00",
            ];

            let (exit_code, report) =
                run_for_json(&[&command[..], &["--output", &output]].concat());

            assert_eq!(exit_code, 0, "{report}");
            let expected: Vec<_> = renewed.iter().chain(new_result).collect();
            assert_eq!(report["results"]["changes"], json!(expected), "{report}");
            let xml = sheet_xml(&output);
            let saved = "<f>TODAY()+A1</f><v>46025</v></c><c r=\"D1\"><f>C1*2</f><v>92050</v></c>";
            assert!(xml.contains(saved), "{xml}");
            assert!(xml.contains(unrelated), "{xml}");
        }
    }
}

/// Their results would be the same at most other times, or differ only beside their own cell.
#[test]
fn a_formula_that_reads_the_clock_is_renewed_whatever_it_gives() {
    // Saved on 1 June 2024, day 45444. The edit is made on 2 January 2026, day 46024.
    let last_30_days = r#"COUNTIFS(A1:A2,"&gt;="&amp;TODAY()-30,A1:A2,"&lt;="&amp;TODAY())"#;
    for (first, more, renewed) in [
        (
            format!("<c r=\"C1\"><f>{last_30_days}</f><v>2</v></c>"),
            "",
            json!([["Data!C1", 2, 0]]),
        ),
        (
            "<c r=\"C1\"><f>IF(YEAR(TODAY())=2024,1,0)</f><v>1</v></c>\
             <c r=\"D1\"><f>C1+1</f><v>2</v></c>"
                .to_owned(),
            "",
            json!([["Data!C1", 1, 0], ["Data!D1", 2, 1]]),
        ),
        (
            "<c r=\"C1\" t=\"str\" cm=\"1\"><f t=\"array\" ref=\"C1:D1\">_xlfn.HSTACK(\"Date\",TODAY())</f>\
             <v>Date</v></c><c r=\"D1\"><v>45444</v></c>"
                .to_owned(),
            "",
            json!([["Data!C1", "Date", "Date"]]),
        ),
        (
            "<c r=\"B1\"><f>TODAY()</f><v>45444</v></c>\
             <c r=\"C1\"><f>INDIRECT(\"B1\")+1</f><v>45445</v></c>\
             <c r=\"D1\"><f>C1+1</f><v>45446</v></c>"
                .to_owned(),
            "",
            json!([
                ["Data!B1", 45_444, 46_024],
                ["Data!C1", 45_445, 46_025],
                ["Data!D1", 45_446, 46_026]
            ]),
        ),
        (
            "<c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1\">_xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c>"
                .to_owned(),
            "",
            json!([["Data!C1", 1, 1]]),
        ),
        // D2 reads a cell that the array fills only now.
        (
            "<c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1\">_xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c>"
                .to_owned(),
            "<c r=\"D2\"><f>C2+1</f><v>1</v></c>",
            json!([["Data!C1", 1, 1], ["Data!D2", 1, 3]]),
        ),
        // D3 reads a cell that the array doesn't fill any more.
        (
            "<c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C3\">_xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c>"
                .to_owned(),
            "<c r=\"C2\"><v>2</v></c></row>\
             <row r=\"3\"><c r=\"C3\"><v>3</v></c><c r=\"D3\"><f>C3+1</f><v>4</v></c>",
            json!([["Data!C1", 1, 1], ["Data!D3", 4, 1]]),
        ),
    ] {
        let rows = format!(
            "<row r=\"1\"><c r=\"A1\"><v>45430</v></c>{first}</row>\
             <row r=\"2\"><c r=\"A2\"><v>45440</v></c>{more}</row>"
        );
        let book = one_sheet("reads-clock.xlsx", &rows);
        let sum = json!([{"action": "writeCells", "target": "Data!H1", "values": {"formula": "=SUM(C1:D2)"}}]);
        let edits = write_edits("reads-clock.json", &sum);
        let output = new_path("reads-clock-saved.xlsx");

        let (_, report) = run_for_json(&[
            "edit", &book, "--edits", &edits, "--now", "2026-01-02", "--output", &output,
        ]);

        let changes = report["results"]["changes"].as_array().unwrap().iter();
        let of_file: Vec<_> = changes
            .filter(|change| change["cell"] != "Data!H1")
            .map(|change| json!([change["cell"], change["saved"], change["calculated"]]))
            .collect();
        assert_eq!(json!(of_file), renewed, "{report}");
        // The date explains the difference.
        assert_eq!(report["problems"], json!([]), "{report}");
        let (_, again) = run_for_json(&["recalc", &output, "--now", "2026-01-02"]);
        assert_eq!(again["changes"], json!([]), "{first}: {again}");
    }
}

/// This program gets 2 in B1, so its results for the cells that read B1 are no better.
#[test]
fn a_right_result_is_not_replaced_by_one_that_reads_a_doubtful_cell() {
    let kept = "<c r=\"B1\"><f>1+1</f><v>99</v></c><c r=\"C1\"><f>B1+TODAY()</f><v>46122</v></c>\
                <c r=\"D1\"><f>B1+RAND()</f><v>99.5</v></c><c r=\"E1\"><f>C1*2</f><v>92244</v></c>\
                <c r=\"G1\"><f>D1*2</f><v>199</v></c>";
    let of_edit = "<c r=\"F2\"><f>B1+A1+TODAY()</f><v>46124</v></c>";
    let rows =
        format!("<row r=\"1\"><c r=\"A1\"><v>2</v></c>{kept}</row><row r=\"2\">{of_edit}</row>");
    let book = one_sheet("held-back.xlsx", &rows);
    let edits = write_edits(
        "held-back.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 3}]),
    );
    let output = new_path("held-back-saved.xlsx");

    let (_, report) = run_for_json(&[
        "edit",
        &book,
        "--edits",
        &edits,
        "--now",
        "2026-01-01",
        "--output",
        &output,
    ]);

    let changed = json!([{"cell": "Data!F2", "formula": "=B1+A1+TODAY()", "saved": 46_124, "calculated": 46_028}]);
    assert_eq!(report["results"]["changes"], changed, "{report}");
    assert!(sheet_xml(&output).contains(kept), "{report}");
    // One warning for the cells that stay, and one for the new result.
    let problems = report["problems"].as_array().unwrap().iter();
    let warned: Vec<_> = problems
        .map(|problem| json!([problem["code"], problem["location"], problem["count"]]))
        .collect();
    let code = "saved-result-differs";
    let expected = json!([[code, "Data!F2", 1], [code, "Data!B1", 5]]);
    assert_eq!(json!(warned), expected, "{report}");
}

#[test]
fn random_numbers_are_renewed_without_a_warning() {
    for formula in ["RAND()", "RANDBETWEEN(1,1000000)", "_xlfn.RANDARRAY(1,1)"] {
        let rows = format!("<row r=\"1\"><c r=\"A1\"><f>{formula}</f><v>0.5</v></c></row>");
        let book = one_sheet("random.xlsx", &rows);
        let edit = json!([{"action": "writeCells", "target": "Data!B1", "values": 5}]);
        let edits = write_edits("random.json", &edit);

        let (_, report) = run_for_json(&["edit", &book, "--edits", &edits]);

        assert_eq!(report["problems"], json!([]), "{report}");
        assert_eq!(
            report["results"]["changes"][0]["cell"], "Data!A1",
            "{report}"
        );
    }
}

/// What a circle shows depends on what was done before, so nobody can calculate it again.
#[test]
fn a_result_that_reads_a_circle_stays_also_when_it_follows_the_clock() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f>B1+TODAY()</f><v>7</v></c><c r=\"B1\"><f>A1-TODAY()</f><v>7</v></c>\
                <c r=\"C1\"><f>A1+TODAY()</f><v>46029</v></c><c r=\"D1\"><f>RAND()</f><v>0.5</v></c></row>";
    let book = one_sheet("circle.xlsx", rows);

    for (value, renewed) in [(5, vec!["Data!D1"]), (0, vec![])] {
        // Clearing a blank cell changes nothing.
        let edit = if value == 0 {
            json!({"action": "clearCells", "target": "Data!H1"})
        } else {
            json!({"action": "writeCells", "target": "Data!H1", "values": value})
        };
        let edits = write_edits("circle.json", &json!([edit]));
        let command = ["edit", &book, "--edits", &edits, "--now", "2026-01-01"];

        let (_, report) = run_for_json(&command);

        let results = &report["results"];
        let changes = results["changes"].as_array().unwrap().iter();
        let cells: Vec<_> = changes
            .map(|change| change["cell"].as_str().unwrap())
            .collect();
        assert_eq!(cells, renewed, "{report}");
        assert_eq!(results["circularCount"], 2, "{report}");
    }
}

/// `NOW()` differs from the file at any time, which says nothing about the engine.
#[test]
fn a_result_that_no_edit_reaches_stays_and_is_named_when_ours_differs() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f>NOW()</f><v>1</v></c>\
                <c r=\"B1\"><f>1+1</f><v>99</v></c></row>";
    let book = one_sheet("doubtful-new.xlsx", rows);

    for (values, message) in [
        (
            json!(5),
            "This program gets 2 where the file has 99. The cell doesn't depend on the edits, so \
             it stays as it was.",
        ),
        (
            json!({"formula": "=B1*2"}),
            "This program gets 2 where the file has 99. The cell doesn't depend on the edits, so \
             it stays as it was. A new formula that reads it may have a wrong result.",
        ),
    ] {
        let edits = write_edits(
            "doubtful-new.json",
            &json!([{"action": "writeCells", "target": "Data!C1", "values": values}]),
        );

        let (exit_code, report) = run_for_json(&["edit", &book, "--edits", &edits]);

        assert_eq!(exit_code, 0);
        let problems = report["problems"].as_array().unwrap().iter();
        let found: Vec<_> = problems
            .map(|problem| problem["message"].as_str().unwrap())
            .collect();
        assert_eq!(found, [message]);
    }
}

/// The answer of the engine names at most 1,000 places.
#[test]
fn every_one_of_many_scattered_cells_is_saved() {
    let edits: Vec<_> = (1..=1_001)
        .map(|index| {
            let target = format!("Data!D{}", index * 2);
            json!({"action": "writeCells", "target": target, "values": index})
        })
        .collect();

    let (report, xml) = edit_and_save("scattered", ROWS, &json!(edits));

    assert_eq!(report["writtenCount"], 1_001);
    for index in 1..=1_001 {
        let cell = format!("<c r=\"D{}\"><v>{index}</v></c>", index * 2);
        assert!(xml.contains(&cell), "{cell}");
    }
}

#[test]
fn an_edit_of_more_than_content_is_refused_and_saves_nothing() {
    for edit in [
        json!({"action": "setCellStyle", "target": "Data!A1", "style": {"font": {"bold": true}}}),
        json!({"action": "copyCells", "source": "Data!A1", "target": "Data!C1"}),
        // What the engine calculates must not become fixed content.
        json!({"action": "copyCells", "source": "Data!B1", "target": "Data!B1", "parts": ["values"]}),
        json!({"action": "fillCells", "source": "Data!B1", "target": "Data!B2", "parts": ["values"]}),
        json!({"action": "clearCells", "target": "Data!A1", "parts": ["content", "styles"]}),
        json!({"action": "insertCells", "target": "Data!1:1"}),
        json!({"action": "deleteCells", "target": "Data!A:A"}),
        json!({"action": "moveCells", "source": "Data!A1", "startCell": "Data!C1"}),
        json!({"action": "sortRows", "target": "Data!A1:B2", "keys": [{"column": "A", "by": {"value": {}}}]}),
        json!({"action": "enterText", "target": "Data!A1", "text": "5%"}),
    ] {
        let book = one_sheet("more-than-content.xlsx", ROWS);
        // The first edit could be saved alone.
        let list = json!([{"action": "writeCells", "target": "Data!A1", "values": 7}, edit]);
        let edits = write_edits("more-than-content.json", &list);
        let output = new_path("more-than-content-saved.xlsx");

        let (exit_code, report) =
            run_for_json(&["edit", &book, "--edits", &edits, "--output", &output]);

        assert_eq!(
            (exit_code, &report["problems"][0]["code"]),
            (4, &json!("edit-not-supported")),
            "{edit}: {report}"
        );
        assert!(!PathBuf::from(&output).exists(), "{edit}");
    }
}

#[test]
fn content_can_be_typed_and_copied() {
    let (_, xml) = edit_and_save(
        "typed-and-copied",
        ROWS,
        &json!([
            {"action": "enterText", "target": "Data!A1", "text": "12"},
            {"action": "copyCells", "source": "Data!B1", "target": "Data!C1", "parts": ["content"]},
        ]),
    );

    for cell in [
        "<c r=\"A1\"><v>12</v></c>",
        "<f>A1+1</f><v>13</v>",
        "<f>B1+1</f><v>14</v>",
    ] {
        assert!(xml.contains(cell), "{cell}: {xml}");
    }
}

/// Excel changes all cells of an array entered with Ctrl+Shift+Enter, or none.
#[test]
fn a_whole_old_array_can_be_replaced() {
    let rows = "<row r=\"1\"><c r=\"A1\"><f t=\"array\" ref=\"A1:A2\">{1;2}</f><v>1</v></c></row>\
                <row r=\"2\"><c r=\"A2\"><v>2</v></c></row>";
    let (_, xml) = edit_and_save(
        "whole-array",
        rows,
        &json!([{"action": "writeCells", "target": "Data!A1:A2", "values": [[5], [6]]}]),
    );

    assert!(!xml.contains("<f"), "{xml}");
    assert!(xml.contains("<c r=\"A1\"><v>5</v></c>"), "{xml}");
    assert!(xml.contains("<c r=\"A2\"><v>6</v></c>"), "{xml}");
}

#[test]
fn a_cell_beside_a_spill_or_in_it_can_be_written() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>2</v></c>\
                <c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C2\">_xlfn.SEQUENCE(A1)</f><v>1</v></c></row>\
                <row r=\"2\"><c r=\"C2\"><v>2</v></c></row>";

    for (target, first_shows) in [
        ("Data!D1", json!(null)),
        ("Data!C2", json!({"error": "#SPILL!"})),
    ] {
        let edits = json!([{"action": "writeCells", "target": target, "values": 9}]);
        let (report, xml) = edit_and_save("beside-a-spill", rows, &edits);

        assert_eq!(report["writtenCount"], 1, "{target}: {report}");
        assert_eq!(
            report["results"]["changes"][0]["calculated"], first_shows,
            "{target}: {report}"
        );
        assert!(xml.contains("<v>9</v>"), "{target}: {xml}");
        assert!(xml.contains("_xlfn.SEQUENCE(A1)"), "{target}: {xml}");
    }
}

#[test]
fn a_formula_fits_the_random_number_that_is_saved_beside_it() {
    let (_, xml) = edit_and_save(
        "random",
        "<row r=\"1\"><c r=\"A1\"><f>RAND()</f><v>0.5</v></c></row>",
        &json!([{"action": "writeCells", "target": "Data!B1", "values": {"formula": "=A1"}}]),
    );

    let results: Vec<&str> = xml
        .split("<v>")
        .skip(1)
        .filter_map(|rest| rest.split("</v>").next())
        .collect();
    assert_eq!(results.len(), 2, "{xml}");
    assert_eq!(results[0], results[1], "{xml}");
}

/// Excel doesn't let anybody write into a pivot table.
#[test]
fn a_write_into_a_pivot_table_is_refused() {
    let book = write_workbook(&Written {
        file_name: "pivot.xlsx",
        after_sheets: "",
        sheets: &[("Data", &format!("<sheetData>{ROWS}</sheetData>"))],
        table: None,
        pivot: Some("ref=\"D3:E6\" rowPageCount=\"1\" colPageCount=\"1\""),
        formats: None,
    });

    for (target, exit_code) in [
        ("Data!E5", 4),
        ("Data!A6:D6", 4),
        // A report filter above the pivot.
        ("Data!E1", 4),
        ("Data!D2", 0),
        ("Data!F5", 0),
    ] {
        let edits = write_edits(
            "pivot.json",
            &json!([{"action": "writeCells", "target": target, "values": 5}]),
        );
        let (exit, report) = run_for_json(&["edit", book.to_str().unwrap(), "--edits", &edits]);

        assert_eq!(exit, exit_code, "{target}: {report}");
        if exit_code != 0 {
            assert_eq!(report["problems"][0]["code"], "pivot-output", "{target}");
        }
    }
}

/// This program would get 4 in C1.
#[test]
fn edits_that_cancel_out_leave_the_file_as_it_is() {
    let rows = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"C1\"><f>D1+1</f><v>77</v></c>\
                <c r=\"D1\"><v>3</v></c></row>";
    let book = one_sheet("cancelled-out.xlsx", rows);
    let edits = write_edits(
        "cancelled-out.json",
        &json!([
            {"action": "writeCells", "target": "Data!A1", "values": 9},
            {"action": "writeCells", "target": "Data!A1", "values": 1},
        ]),
    );
    let output = new_path("cancelled-out-saved.xlsx");

    let (exit_code, report) =
        run_for_json(&["edit", &book, "--edits", &edits, "--output", &output]);

    assert_eq!(
        (exit_code, &report["status"]),
        (0, &json!("unchanged")),
        "{report}"
    );
    assert_eq!(
        changed_results(&report),
        (&json!(0), &json!([])),
        "{report}"
    );
    assert_eq!(fs::read(&output).unwrap(), fs::read(&book).unwrap());
}

#[test]
fn a_damaged_pivot_table_stops_no_command_but_an_edit_names_it() {
    let book = write_workbook(&Written {
        file_name: "damaged-pivot.xlsx",
        after_sheets: "",
        sheets: &[("Data", &format!("<sheetData>{ROWS}</sheetData>"))],
        table: None,
        pivot: Some("ref=\"D3:E6"),
        formats: None,
    });
    let path = book.to_str().unwrap();
    let edits = write_edits(
        "damaged-pivot.json",
        &json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]),
    );

    assert_eq!(run(&["inspect", path]).exit_code, 0);
    let (exit_code, report) = run_for_json(&["edit", path, "--edits", &edits]);
    assert_eq!(exit_code, 0, "{report}");
    let problems = report["problems"].as_array().unwrap();
    let is_named = |problem: &Value| {
        let message = problem["message"].as_str().unwrap();
        problem["code"] == "not-checked" && message.contains("on the sheet Data can't be read")
    };
    assert!(problems.iter().any(is_named), "{report}");
}
