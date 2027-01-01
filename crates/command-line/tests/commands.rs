//! Runs the built program on small workbooks and checks its output and exit code.

// Clippy lets only test code unwrap, and it knows that code by this attribute.
#[cfg(test)]
#[path = "commands/support.rs"]
mod support;

use std::io;
use std::path::PathBuf;
use std::process::Command;

use serde_json::json;

use crate::support::{one_sheet, run, run_command, run_for_json, write_workbook, Ran, Written};

#[test]
fn inspect_describes_the_sheets_and_what_it_did_not_read() {
    let path = write_workbook(&Written {
        file_name: "sheets.xlsx",
        after_sheets:
            "<definedNames><definedName name=\"Rate\">Data!$A$1</definedName></definedNames>",
        sheets: &[
            (
                "Data",
                "<sheetData><row r=\"2\"><c r=\"B2\"><v>1</v></c>\
                 <c r=\"D2\" t=\"e\"><f>1/0</f><v>#DIV/0!</v></c></row></sheetData>\
                 <mergeCells><mergeCell ref=\"A5:B5\"/></mergeCells>",
            ),
            ("Empty", "<sheetData/>"),
        ],
        table: None,
        pivot: None,
        formats: None,
    });

    let (exit_code, report) = run_for_json(&["inspect", path.to_str().unwrap()]);

    assert_eq!(exit_code, 0);
    assert_eq!(
        report,
        json!({
            "sheets": [
                {
                    "name": "Data", "visibility": "visible", "usedRange": "B2:D2",
                    "cellCount": 2, "formulaCount": 1, "errorCount": 1,
                    "notRead": [
                        {"message": "Merged cells can't be read here.", "count": 1, "canChangeResults": false}
                    ],
                },
                {
                    "name": "Empty", "visibility": "visible", "usedRange": null,
                    "cellCount": 0, "formulaCount": 0, "errorCount": 0, "notRead": [],
                },
            ],
            "notRead": [{"message": "Defined names can't be read here.", "count": 1, "canChangeResults": true}],
        })
    );
}

#[test]
fn inspect_shows_the_cells_of_a_range() {
    let path = one_sheet(
        "cells.xlsx",
        "<row r=\"1\"><c r=\"A1\"><v>1.5</v></c><c r=\"B1\"><v>2</v></c>\
         <c r=\"C1\" t=\"b\"><v>1</v></c></row>\
         <row r=\"2\"><c r=\"A2\" t=\"str\"><v>=x</v></c><c r=\"B2\"><f>B1*2</f><v>4</v></c>\
         <c r=\"C2\" t=\"e\"><v>#N/A</v></c></row>",
    );

    let (exit_code, values) = run_for_json(&["inspect", &path, "data!A:B", "Data!C1:D2", "F9"]);
    assert_eq!(exit_code, 0);
    assert_eq!(
        values,
        json!({"ranges": [
            {"range": "Data!A1:B2", "rows": [[1.5, 2], ["=x", 4]]},
            {"range": "Data!C1:C2", "rows": [[true], [{"error": "#N/A"}]]},
            {"range": "Data!F9", "rows": []},
        ]})
    );

    let formulas = run(&["inspect", &path, "A2:B2", "--formulas"]);
    assert_eq!(formulas.output, "Data!A2:B2\n=x\t=B1*2\n");
}

/// The file has the results of `=HSTACK(…)` in A1:B3, and `C3` was typed.
#[test]
fn cells_that_a_formula_fills_show_what_the_file_saved_in_them() {
    let path = one_sheet(
        "filled.xlsx",
        "<row r=\"1\"><c r=\"A1\" cm=\"1\"><f t=\"array\" ref=\"A1:B3\">_xlfn.HSTACK({1;2;3},{\"a\";#N/A;#N/A})</f><v>1</v></c>\
         <c r=\"B1\" t=\"str\"><v>a</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>2</v></c><c r=\"B2\" t=\"e\"><v>#N/A</v></c></row>\
         <row r=\"3\"><c r=\"A3\"><v>3</v></c><c r=\"B3\" t=\"e\"><v>#N/A</v></c>\
         <c r=\"C3\"><v>9</v></c></row>",
    );

    let (_, sheets) = run_for_json(&["inspect", &path]);
    let sheet = &sheets["sheets"][0];
    assert_eq!(
        json!([
            sheet["cellCount"],
            sheet["formulaCount"],
            sheet["errorCount"]
        ]),
        json!([7, 1, 2])
    );

    let (_, values) = run_for_json(&["inspect", &path, "A1:C3"]);
    let missing = json!({"error": "#N/A"});
    assert_eq!(
        values["ranges"][0]["rows"],
        json!([[1, "a", null], [2, missing, null], [3, missing, 9]])
    );
    let formulas = run(&["inspect", &path, "A2:C3", "--formulas"]);
    assert_eq!(formulas.output, "Data!A2:C3\n\t\t\n\t\t9\n");

    let (_, report) = run_for_json(&["validate", &path]);
    let problem = &report["problems"][0];
    assert_eq!(
        json!([problem["location"], problem["count"], problem["message"]]),
        json!([
            "Data!B2:B3",
            2,
            "=HSTACK({1;2;3},{\"a\";#N/A;#N/A}) shows #N/A."
        ])
    );
}

#[test]
fn validate_names_each_formula_that_fills_cells_with_errors() {
    let missing = "<v>#N/A</v></c></row>";
    let path = one_sheet(
        "errors-below-each-other.xlsx",
        &format!(
            "<row r=\"1\"><c r=\"A1\" t=\"e\" cm=\"1\"><f t=\"array\" ref=\"A1:A2\">NA()*{{1;1}}</f>{missing}\
             <row r=\"2\"><c r=\"A2\" t=\"e\">{missing}\
             <row r=\"3\"><c r=\"A3\" t=\"e\" cm=\"1\"><f t=\"array\" ref=\"A3:A4\">MATCH({{7;8}},{{1}},0)</f>{missing}\
             <row r=\"4\"><c r=\"A4\" t=\"e\">{missing}\
             <row r=\"5\"><c r=\"A5\" t=\"e\">{missing}"
        ),
    );

    let (_, report) = run_for_json(&["validate", &path]);
    let problems = report["problems"].as_array().unwrap();
    let found = problems
        .iter()
        .map(|one| (&one["location"], &one["message"]));
    assert_eq!(
        json!(found.collect::<Vec<_>>()),
        json!([
            ["Data!A1:A2", "=NA()*{1;1} shows #N/A."],
            ["Data!A3:A4", "=MATCH({7;8},{1},0) shows #N/A."],
            ["Data!A5", "#N/A was entered."]
        ])
    );
}

#[test]
fn validate_finds_errors_circles_and_results_that_are_out_of_date() {
    let path = one_sheet(
        "problems.xlsx",
        "<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\" t=\"e\"><f>A1/0</f><v>#DIV/0!</v></c>\
         <c r=\"C1\"><f>D1</f><v>0</v></c><c r=\"D1\"><f>C1</f><v>0</v></c></row>\
         <row r=\"2\"><c r=\"A2\"><f>A1*2</f><v>5</v></c>\
         <c r=\"B2\" t=\"e\"><f>A2/0</f><v>#DIV/0!</v></c><c r=\"C2\"><f>A1+1</f></c></row>",
    );

    let (exit_code, report) = run_for_json(&["validate", &path]);

    assert_eq!(exit_code, 1);
    assert_eq!(report["isCalculated"], true);
    let found: Vec<_> = report["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            json!([
                problem["code"],
                problem["location"],
                problem["count"],
                problem["message"]
            ])
        })
        .collect();
    assert_eq!(
        found,
        [
            json!([
                "circular-reference",
                "Data!C1",
                2,
                "A formula reads its own result, through Data!C1, Data!D1."
            ]),
            json!([
                "no-saved-result",
                "Data!C2",
                1,
                "The program that wrote the file saved no results for its formulas."
            ]),
            json!([
                "saved-result-differs",
                "Data!A2",
                1,
                "=A1*2 gives 4, but the file has 5."
            ]),
            json!(["cell-error", "Data!B1:B2", 2, "=A1/0 shows #DIV/0!."]),
        ]
    );

    let fine = one_sheet(
        "fine.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c></row>",
    );
    let ran = run(&["validate", &fine]);
    assert_eq!(
        (ran.exit_code, ran.output.as_str()),
        (0, "No problems in 1 formula.\n")
    );
}

#[test]
fn text_output_shows_control_characters_instead_of_sending_them() {
    let path = one_sheet(
        "controls.xlsx",
        "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>a_x001B_[31m&#9;b&#10;c</v></c></row>",
    );

    let shown = run(&["inspect", &path, "A1"]);

    assert_eq!(shown.output, "Data!A1\na\\u{1b}[31m\\tb\\nc\n");
}

#[test]
fn recalc_lists_the_results_that_change_but_not_those_that_follow_the_clock() {
    let path = one_sheet(
        "changes.xlsx",
        "<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\"><f>A1*2</f><v>5</v></c>\
         <c r=\"C1\"><f>TODAY()+A1</f><v>40000</v></c><c r=\"D1\"><f>RAND()</f><v>0.5</v></c>\
         <c r=\"E1\"><f>A1+0.1</f><v>2.1000000000000001</v></c><c r=\"F1\"><f>TODAY()</f></c></row>",
    );
    let arguments = [
        "recalc",
        path.as_str(),
        "--now",
        "2026-12-31T23:30",
        "--seed",
        "7",
    ];

    let (exit_code, report) = run_for_json(&arguments);

    assert_eq!(exit_code, 0);
    assert_eq!(
        report,
        json!({
            "savedTo": null, "now": "2026-12-31T23:30:00", "seed": 7, "formulaCount": 5,
            "changedCount": 2, "otherLastDigitsCount": 0, "changesByItselfCount": 2,
            "circularCount": 0,
            "changes": [
                {"cell": "Data!B1", "formula": "=A1*2", "saved": 5, "calculated": 4},
                {"cell": "Data!F1", "formula": "=TODAY()", "saved": null, "calculated": 46387},
            ],
            "omittedCount": 0,
        })
    );
}

#[test]
fn the_clock_can_stand_at_excels_last_day() {
    let path = one_sheet(
        "last-day.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>TODAY()</f></c></row>",
    );

    let (_, report) = run_for_json(&["recalc", &path, "--now", "9999-12-31"]);

    assert_eq!(report["changes"][0]["calculated"], json!(2_958_465));
}

#[test]
fn the_seed_decides_the_random_numbers() {
    let path = one_sheet(
        "random.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>RAND()</f></c></row>",
    );
    let number = |seed| run_for_json(&["recalc", &path, "--seed", seed]).1["changes"].clone();

    assert_eq!(number("7"), number("7"));
    assert_ne!(number("7"), number("8"));
}

fn run_in_zone(zone: &str, arguments: &[&str]) -> Ran {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sheetwrite"));
    run_command(command.env("TZ", zone).args(arguments))
}

/// The two zones are 25 hours apart, so their dates differ at any moment. `--now` can't stand in
/// for the clock here, because it also replaces the zone.
#[test]
fn today_is_the_date_in_the_zone_that_tz_names() {
    let path = one_sheet(
        "zones.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>TODAY()</f></c></row>",
    );
    let today_in = |zone| {
        let ran = run_in_zone(zone, &["recalc", &path, "--json"]);
        assert_eq!(ran.messages, "", "{zone} is found");
        let report: serde_json::Value = serde_json::from_str(&ran.output).unwrap();
        report["changes"][0]["calculated"].as_f64().unwrap()
    };

    assert!(today_in("Pacific/Kiritimati") > today_in("Pacific/Pago_Pago"));
}

#[test]
fn a_zone_that_is_not_found_is_named_once_when_a_formula_asks_for_the_date() {
    let with_date = one_sheet(
        "lost-zone.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>NOW()</f></c><c r=\"B1\"><f>TODAY()</f></c></row>",
    );
    let without_date = one_sheet(
        "lost-zone-unasked.xlsx",
        "<row r=\"1\"><c r=\"A1\"><f>1+1</f></c></row>",
    );

    let lost = run_in_zone("Not/AZone", &["recalc", &with_date]);
    assert_eq!(
        lost.messages,
        "warning: The time zone Not/AZone from TZ wasn't found, so NOW and TODAY use UTC.\n"
    );
    assert_eq!(lost.exit_code, 0);
    assert!(!lost.output.contains("zone"), "{}", lost.output);

    let (_, closed_pipe) = io::pipe().unwrap();
    let unheard = Command::new(env!("CARGO_BIN_EXE_sheetwrite"))
        .env("TZ", "Not/AZone")
        .args(["recalc", &with_date])
        .stderr(closed_pipe)
        .output()
        .unwrap();
    assert_ne!(unheard.stdout, b"", "the report comes without the warning");

    for unasked in [
        run_in_zone("Not/AZone", &["recalc", &without_date]),
        run_in_zone("Not/AZone", &["recalc", &with_date, "--now", "2026-12-24"]),
    ] {
        assert_eq!(unasked.messages, "");
    }
}

#[test]
fn a_cell_past_the_used_part_of_a_sheet_reads_blank() {
    let path = write_workbook(&Written {
        file_name: "past-the-end.xlsx",
        after_sheets: "",
        sheets: &[
            (
                "Report",
                "<sheetData><row r=\"1\"><c r=\"A1\" t=\"b\"><f>ISBLANK('It''s'!F80)</f><v>1</v></c>\
                 <c r=\"B1\"><f>COUNTA(Größe!A1:C70)</f><v>1</v></c>\
                 <c r=\"C1\" t=\"str\"><f>\"ü\"&amp;Z50</f><v>ü</v></c></row></sheetData>",
            ),
            ("It's", "<sheetData/>"),
            (
                "Größe",
                "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>",
            ),
        ],
        table: None,
        pivot: None,
        formats: None,
    });

    let ran = run(&["recalc", path.to_str().unwrap()]);

    assert_eq!(ran.output, "0 of 3 results differ from the file.\n");
}

#[test]
fn recalc_refuses_a_workbook_whose_results_could_be_wrong() {
    let names = "<definedNames><definedName name=\"Rate\">Data!$A$1</definedName></definedNames>";
    let formula = "<sheetData><row r=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c></row></sheetData>";
    let hidden = "<sheetData><row r=\"1\" hidden=\"1\"><c r=\"A1\"><v>1</v></c>\
                  <c r=\"B1\"><f>SUBTOTAL(109,A1)</f><v>0</v></c></row></sheetData>";
    let unknown = "<sheetData><row r=\"1\"><c r=\"A1\"><f>IFERROR(MYMACRO(1),0)</f><v>2</v></c>\
                   </row></sheetData>";

    for (file_name, after_sheets, content, table, code, message) in [
        (
            "names.xlsx",
            names,
            formula,
            None,
            "not-calculated",
            "Defined names can't be read here. The results may depend on this.",
        ),
        (
            "table.xlsx",
            "",
            formula,
            Some(
                "ref=\"B1:B2\"><tableColumns count=\"1\"><tableColumn id=\"1\" name=\"Price\"/>\
                 </tableColumns>",
            ),
            "not-calculated",
            "Tables can't be read here. The results may depend on this (on Data).",
        ),
        (
            "hidden.xlsx",
            "",
            hidden,
            None,
            "not-calculated",
            "Hidden rows can't be read here. The results may depend on this (on Data).",
        ),
        (
            "macro.xlsx",
            "",
            unknown,
            None,
            "unknown-name",
            "This program doesn't know MYMACRO, which a formula uses.",
        ),
    ] {
        let path = write_workbook(&Written {
            file_name,
            after_sheets,
            sheets: &[("Data", content)],
            table,
            pivot: None,
            formats: None,
        });

        let (exit_code, report) = run_for_json(&["recalc", path.to_str().unwrap()]);

        assert_eq!(exit_code, 4, "{file_name}");
        assert_eq!(report["problems"][0]["code"], code, "{file_name}");
        assert_eq!(report["problems"][0]["message"], message, "{file_name}");
    }
}

#[test]
fn recalc_calculates_beside_hidden_rows_that_no_formula_asks_about() {
    let path = one_sheet(
        "hidden-unasked.xlsx",
        "<row r=\"1\" hidden=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c></row>",
    );

    let ran = run(&["recalc", &path]);

    assert_eq!(
        (ran.exit_code, ran.output.as_str()),
        (0, "0 of 1 results differ from the file.\n")
    );
}

#[test]
fn recalc_takes_a_function_by_its_name_only_where_the_engine_does() {
    for (formula, exit_code) in [
        ("_xlfn.GROUPBY(A1:A2,B1:B2,_xleta.SUM,0,0)", 0),
        ("_xlfn.BYROW(A1:B2,_xleta.SUM)", 4),
    ] {
        let path = one_sheet(
            &format!("function-by-name-{exit_code}.xlsx"),
            &format!(
                "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><v>2</v></c>\
                 <c r=\"D1\"><f t=\"array\" ref=\"D1:E2\">{formula}</f><v>1</v></c></row>\
                 <row r=\"2\"><c r=\"A2\"><v>3</v></c><c r=\"B2\"><v>4</v></c></row>"
            ),
        );

        assert_eq!(run(&["recalc", &path]).exit_code, exit_code, "{formula}");
    }
}

#[test]
fn recalc_knows_the_names_that_a_formula_gives_a_value() {
    for (name, formula, exit_code) in [
        (
            "optional",
            "_xlfn.LAMBDA(_xlpm.a,_xlop.b,IF(_xlfn.ISOMITTED(_xlpm.b),_xlpm.a,_xlpm.b))(1)",
            0,
        ),
        ("too-early", "IFERROR(_xlfn.LET(_xlpm.x,x+1,_xlpm.x),1)", 4),
        (
            "on-sheet",
            "IFERROR(_xlfn.LET(_xlpm.x,1,_xlpm.x)+Data!x,1)",
            4,
        ),
        (
            "table",
            "IFERROR(_xlfn.LET(_xlpm.sales,1,_xlpm.sales)+SUM(Sales[Price]),1)",
            4,
        ),
    ] {
        let rows = format!("<row r=\"1\"><c r=\"A1\"><f>{formula}</f><v>1</v></c></row>");
        let path = one_sheet(&format!("local-name-{name}.xlsx"), &rows);

        assert_eq!(run(&["recalc", &path]).exit_code, exit_code, "{formula}");
    }
}

#[test]
fn recalc_refuses_a_formula_that_names_a_missing_sheet() {
    for (name, formula, exit_code) in [
        ("missing", "IFERROR(Other!A2,0)", 4),
        ("one-of-two", "IFERROR(SUM('Data:Other'!A2),0)", 4),
        (
            "present",
            "IFERROR(SUM('Data:Data'!A2,DATA!A2,'Data'!A2),0)",
            0,
        ),
    ] {
        let rows = format!("<row r=\"1\"><c r=\"A1\"><f>{formula}</f><v>0</v></c></row>");
        let path = one_sheet(&format!("sheet-{name}.xlsx"), &rows);

        let ran = run(&["recalc", &path]);

        assert_eq!(ran.exit_code, exit_code, "{formula}: {}", ran.messages);
        assert_eq!(ran.messages.contains("has no sheet"), exit_code == 4);
    }
}

#[test]
fn a_name_of_the_workbook_is_not_called_unknown() {
    let path = write_workbook(&Written {
        file_name: "own-name.xlsx",
        after_sheets:
            "<definedNames><definedName name=\"Rate\">Data!$A$1</definedName></definedNames>",
        sheets: &[(
            "Data",
            "<sheetData><row r=\"1\"><c r=\"B1\"><f>RATE*2+Tax</f><v>2</v></c></row></sheetData>",
        )],
        table: None,
        pivot: None,
        formats: None,
    });

    let (_, report) = run_for_json(&["recalc", path.to_str().unwrap()]);

    let messages: Vec<&str> = report["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| problem["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages,
        [
            "Defined names can't be read here. The results may depend on this.",
            "This program doesn't know Tax, which a formula uses.",
        ]
    );
}

#[test]
fn recalc_refuses_a_formula_with_a_name_of_excels_own() {
    let names = "<definedNames>\
                 <definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">Data!$A$1</definedName>\
                 </definedNames>";
    for (formula, exit_code) in [
        ("SUM(Data!_xlnm.Print_Area)", 4),
        ("IFERROR(SUM(_xlnm.Print_Area),0)", 4),
        ("SUM(INDIRECT(\"Print_Area\"))", 4),
        ("IFERROR('[1]Other'!A1,0)", 4),
        ("CELL(\"row\")", 4),
        ("SUM(A1)", 0),
    ] {
        let path = write_workbook(&Written {
            file_name: "excels-own-name.xlsx",
            after_sheets: names,
            sheets: &[(
                "Data",
                &format!(
                    "<sheetData><row r=\"1\"><c r=\"A1\"><v>5</v></c>\
                     <c r=\"B1\"><f>{formula}</f><v>5</v></c></row></sheetData>"
                ),
            )],
            table: None,
            pivot: None,
            formats: None,
        });

        let ran = run(&["recalc", path.to_str().unwrap()]);

        assert_eq!(ran.exit_code, exit_code, "{formula}: {}", ran.output);
    }
}

#[test]
fn failures_have_their_own_exit_codes() {
    let path = one_sheet("small.xlsx", "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>");
    let no_workbook = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("text.xlsx");
    std::fs::write(
        &no_workbook,
        "This is no workbook, only a text of some length.",
    )
    .unwrap();

    for (arguments, exit_code, message) in [
        (
            vec!["inspect", "missing.xlsx"],
            3,
            "Check that the file exists",
        ),
        (
            vec!["inspect", no_workbook.to_str().unwrap()],
            3,
            "Choose an .xlsx file.",
        ),
        (
            vec!["inspect", &path, "Other!A1"],
            2,
            "No sheet is named Other. There are: Data.",
        ),
        (
            vec!["inspect", &path, "A0"],
            2,
            "Write cells as in Data!B2:C5.",
        ),
        (vec!["recalc", &path, "--now", "yesterday"], 2, "--now"),
        (vec!["sort", &path], 2, "sort"),
    ] {
        let ran = run(&arguments);

        assert_eq!(ran.exit_code, exit_code, "{arguments:?}");
        assert!(
            ran.messages.contains(message),
            "{arguments:?}: {}",
            ran.messages
        );
        assert_eq!(ran.output, "", "{arguments:?}");
    }
}

#[test]
fn help_that_nobody_reads_to_the_end_is_no_failure() {
    let (_, closed_pipe) = io::pipe().unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_sheetwrite"))
        .arg("--help")
        .stdout(closed_pipe)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(0));
}
