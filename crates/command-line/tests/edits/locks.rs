//! Runs the built program on protected sheets: which cells `edit` may write, and how a sheet is
//! unlocked.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use crate::files::{new_path, sheet_xml, write_edits};
use crate::support::{run, run_for_json, write_workbook, Written};

/// The usual format, an unlocked one, and one for text.
const FORMATS: &str = "<xf numFmtId=\"0\"/>\
    <xf numFmtId=\"0\" applyProtection=\"1\"><protection locked=\"0\"/></xf>\
    <xf numFmtId=\"49\" applyNumberFormat=\"1\"/>";

/// Of the password `test`, as Excel saves it.
const OLD_PASSWORD: &str = "password=\"CBEB\"";
const PASSWORD: &str = "algorithmName=\"SHA-512\" \
    hashValue=\"BzCkbn4x/mMZ3M8Z37Ils5RsfymVXgVBp/ZywwAI466z8sBZfFPxKykYNVAfpvRJpf3iEC73psEvxvvqJXMo0Q==\" \
    saltValue=\"yMB2Q9zAHNa9D7RMbusIxg==\" spinCount=\"100000\"";

/// `inside` is what the `<worksheet>` of the sheet Data has.
fn book(file_name: &str, formats: &str, inside: &str) -> String {
    let path = write_workbook(&Written {
        file_name,
        after_sheets: "",
        sheets: &[("Data", inside)],
        table: None,
        pivot: None,
        formats: Some(formats),
    });
    path.to_str().unwrap().to_owned()
}

/// One value in A1, and the attributes of the protection.
fn protected_book(file_name: &str, attributes: &str) -> String {
    let inside = format!(
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>\
         <sheetProtection sheet=\"1\" {attributes}/>"
    );
    book(file_name, FORMATS, &inside)
}

/// The exit code and the codes of the problems when 5 is written into the cell.
fn write_five(book: &str, name: &str, cell: &str, more: &[&str]) -> (i32, Vec<String>) {
    let edit = json!([{"action": "writeCells", "target": format!("Data!{cell}"), "values": 5}]);
    edit_book(book, name, &edit, more)
}

/// The exit code and the codes of the problems.
fn edit_book(book: &str, name: &str, edit: &Value, more: &[&str]) -> (i32, Vec<String>) {
    let edits = write_edits(&format!("{name}.json"), edit);
    let command = [&["edit", book, "--edits", &edits], more].concat();

    let (exit_code, report) = run_for_json(&command);

    let problems = report["problems"].as_array().unwrap().iter();
    let codes = problems.map(|problem| problem["code"].as_str().unwrap().to_owned());
    (exit_code, codes.collect())
}

/// An input form: most cells that people may fill in are blank.
#[test]
fn only_unlocked_cells_of_a_protected_sheet_are_written() {
    let inside = |protection: &str| {
        format!(
            "<cols><col min=\"3\" max=\"5\" style=\"1\"/><col min=\"5\" max=\"5\" style=\"0\"/></cols>\
             <sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>1</v></c>\
             <c r=\"C1\" s=\"0\"><v>1</v></c></row>\
             <row r=\"2\"><c r=\"A2\" s=\"1\"/><c r=\"C2\" s=\"0\"/></row>\
             <row r=\"30\"><c r=\"A30\" s=\"1\"/></row></sheetData>{protection}"
        )
    };
    let protection = "<sheetProtection sheet=\"1\"/>";
    let form = book("form.xlsx", FORMATS, &inside(protection));
    let open_form = book("open-form.xlsx", FORMATS, &inside(""));

    for (cell, is_open) in [
        ("A1", false),
        ("B1", true),
        // The format of the cell counts before that of its column.
        ("C1", false),
        ("A2", true),
        ("B2", false),
        ("C2", false),
        ("C3", true),
        ("D1", true),
        // Two runs of columns name it, and the later one counts.
        ("E1", false),
        ("A30", true),
        ("A40", false),
        ("C40", true),
        // Only in part.
        ("A1:B1", false),
    ] {
        let expected = if is_open {
            (0, vec![])
        } else {
            (4, vec!["protected-sheet".to_owned()])
        };
        assert_eq!(write_five(&form, "form", cell, &[]), expected, "{cell}");
        let unlocked = write_five(&form, "form", cell, &["--unlock", "data"]);
        assert_eq!(unlocked, (0, vec![]), "{cell}");
        assert_eq!(
            write_five(&open_form, "form", cell, &[]),
            (0, vec![]),
            "{cell}"
        );
    }

    let output = new_path("form-saved.xlsx");
    let more = ["--unlock", "Data", "--output", &output];
    assert_eq!(write_five(&form, "form", "A1", &more).0, 0);
    let xml = sheet_xml(&output);
    assert!(
        xml.contains("<v>5</v>") && xml.contains(protection),
        "{xml}"
    );
}

/// B1 and C1 are unlocked.
#[test]
fn every_edit_that_reaches_a_locked_cell_is_refused_whole() {
    let inside = "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>2</v></c>\
                  <c r=\"C1\" s=\"1\"/><c r=\"D1\"><v>3</v></c></row></sheetData>\
                  <sheetProtection sheet=\"1\"/>";
    let book = book("each-edit.xlsx", FORMATS, inside);
    let write =
        |cell: &str| json!({"action": "writeCells", "target": format!("Data!{cell}"), "values": 5});
    let copy = |action: &str, source: &str, target: &str| {
        json!({
            "action": action,
            "source": format!("Data!{source}"),
            "target": format!("Data!{target}"),
            "parts": ["content"],
        })
    };

    for (number, (edits, is_open)) in (0..).zip([
        (
            json!([{"action": "clearCells", "target": "Data!A1"}]),
            false,
        ),
        (json!([{"action": "clearCells", "target": "Data!B1"}]), true),
        (
            json!([{"action": "enterText", "target": "Data!D1", "text": "7"}]),
            false,
        ),
        (
            json!([{"action": "enterText", "target": "Data!C1", "text": "7"}]),
            true,
        ),
        // A locked cell can be read.
        (json!([copy("copyCells", "A1", "C1")]), true),
        (json!([copy("copyCells", "B1", "D1")]), false),
        (json!([copy("fillCells", "B1", "C1")]), true),
        (json!([copy("fillCells", "B1", "C1:D1")]), false),
        (json!([write("B1"), write("C1")]), true),
        (json!([write("B1"), write("A1")]), false),
        (json!([write("A1"), write("B1")]), false),
    ]) {
        let output = new_path(&format!("each-edit-{number}.xlsx"));
        let (exit_code, codes) = edit_book(&book, "each-edit", &edits, &["--output", &output]);

        assert_eq!(exit_code, if is_open { 0 } else { 4 }, "{edits} {codes:?}");
        assert_eq!(fs::exists(&output).unwrap(), is_open, "{edits}");
        let has_reason = codes.iter().any(|code| code == "protected-sheet");
        assert_eq!(has_reason, !is_open, "{edits} {codes:?}");
    }
}

/// As recorded in Excel (`session-spill-over-locked`): nobody writes into these cells, the formula
/// above them fills them.
#[test]
fn an_array_grows_into_locked_cells() {
    let inside = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>2</v></c><c r=\"C1\" cm=\"1\">\
                  <f t=\"array\" ref=\"C1:C2\">_xlfn.SEQUENCE(A1)</f><v>1</v></c></row>\
                  <row r=\"2\"><c r=\"C2\"><v>2</v></c></row></sheetData><sheetProtection sheet=\"1\"/>";
    let book = book("locked-array.xlsx", FORMATS, inside);
    let output = new_path("locked-array-saved.xlsx");
    let edit = json!([{"action": "writeCells", "target": "Data!A1", "values": 4}]);

    let written = edit_book(&book, "locked-array", &edit, &["--output", &output]);

    assert_eq!(written, (0, vec![]));
    let xml = sheet_xml(&output);
    assert!(
        xml.contains("ref=\"C1:C4\"") && xml.contains("r=\"C4\""),
        "{xml}"
    );
    let closed = (4, vec!["protected-sheet".to_owned()]);
    assert_eq!(write_five(&book, "locked-array", "C4", &[]), closed);
}

#[test]
fn a_damaged_or_unknown_protection_stays_and_goes_back_as_it_was() {
    let damaged = PASSWORD.replace("BzCkbn4x/mMZ", "?");
    let unknown = PASSWORD.replace("SHA-512", "MD5");
    for (name, attributes) in [
        ("damaged-password", format!("sheet=\"1\" {damaged}")),
        ("damaged-old", "sheet=\"1\" password=\"?\"".to_owned()),
        ("unknown-method", format!("sheet=\"1\" {unknown}")),
        ("damaged-flag", format!("sheet=\"yes\" {PASSWORD}")),
    ] {
        let element = format!("<sheetProtection {attributes} own=\"kept\"/>");
        let inside = format!(
            "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>1</v></c></row>\
             </sheetData>{element}"
        );
        let book = book(&format!("{name}.xlsx"), FORMATS, &inside);

        let locked = write_five(&book, name, "A1", &[]);
        assert_eq!(locked, (4, vec!["protected-sheet".to_owned()]), "{name}");

        let output = new_path(&format!("{name}-saved.xlsx"));
        let open = write_five(&book, name, "B1", &["--output", &output]);
        assert_eq!(open.0, 0, "{name} {open:?}");
        let xml = sheet_xml(&output);
        assert!(xml.contains("<v>5</v>") && xml.contains(&element), "{xml}");
    }
}

/// Excel repairs such files. Here none of them may open a cell.
#[test]
fn a_damaged_lock_opens_no_cell() {
    let unlocked = "<xf numFmtId=\"0\"><protection locked=\"0\"/></xf>";
    let value = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>1</v></c></row></sheetData>";
    let protection = "<sheetProtection sheet=\"1\"/>";
    let format = |inside: &str| format!("<xf numFmtId=\"0\"/><xf numFmtId=\"0\">{inside}</xf>");

    let sound = format("<protection locked=\"0\"/>");
    let cases = [
        ("flag-of-a-cell", format("<protection locked=\"no\"/>"), format!("{value}{protection}")),
        ("empty-flag", format("<protection locked=\"\"/>"), format!("{value}{protection}")),
        (
            "two-locks-of-a-cell",
            format("<protection locked=\"1\"/><protection locked=\"0\"/>"),
            format!("{value}{protection}"),
        ),
        (
            "two-protections",
            format("<protection locked=\"1\"/>"),
            format!("{value}{protection}<sheetProtection sheet=\"0\"/>"),
        ),
        (
            "protection-before-the-cells",
            format("<protection locked=\"1\"/>"),
            format!("{protection}{value}"),
        ),
        (
            "flag-of-a-row",
            format!("{}{unlocked}", format("<protection locked=\"1\"/>")),
            format!(
                "<cols><col min=\"1\" max=\"3\" style=\"2\"/></cols>\
                 <sheetData><row r=\"1\" s=\"1\" customFormat=\"yes\"/></sheetData>{protection}"
            ),
        ),
        (
            "two-runs-of-columns",
            format!("{}{unlocked}", format("<protection locked=\"1\"/>")),
            format!(
                "<cols><col min=\"1\" max=\"3\" style=\"1\"/><col min=\"1\" max=\"1\" style=\"2\"/></cols>\
                 <sheetData/>{protection}"
            ),
        ),
    ];

    let open = book("sound-lock.xlsx", &sound, &format!("{value}{protection}"));
    assert_eq!(write_five(&open, "sound-lock", "A1", &[]), (0, vec![]));
    for (name, formats, inside) in cases {
        let book = book(&format!("{name}.xlsx"), &formats, &inside);
        let refused = (4, vec!["protected-sheet".to_owned()]);
        assert_eq!(write_five(&book, name, "A1", &[]), refused, "{name}");
    }
}

#[test]
fn unlocking_one_sheet_leaves_the_others_locked() {
    let inside = |attributes: &str| {
        format!(
            "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>\
             <sheetProtection sheet=\"1\" {attributes}/>"
        )
    };
    let (data, other) = (inside(PASSWORD), inside(OLD_PASSWORD));
    let path = write_workbook(&Written {
        file_name: "two-sheets.xlsx",
        after_sheets: "",
        sheets: &[("Data", &data), ("Other", &other)],
        table: None,
        pivot: None,
        formats: Some(FORMATS),
    });
    let book = path.to_str().unwrap();
    let password = new_path("password-of-two.txt");
    fs::write(&password, "test").unwrap();
    let write =
        |sheet: &str| json!({"action": "writeCells", "target": format!("{sheet}!A1"), "values": 5});

    let both = json!([write("Data"), write("Other")]);
    for (edits, unlocked, exit_code) in [
        (json!([write("Data")]), &["Data"][..], 0),
        (json!([write("Other")]), &["Data"], 4),
        (both.clone(), &["Data"], 4),
        (both, &["Data", "Other"], 0),
    ] {
        let mut more = vec!["--password-file", password.as_str()];
        more.extend(unlocked.iter().flat_map(|sheet| ["--unlock", sheet]));
        let (exited, codes) = edit_book(book, "two-sheets", &edits, &more);
        assert_eq!(exited, exit_code, "{edits} {unlocked:?} {codes:?}");
    }
}

/// Excel gives the first format to every cell that names none.
#[test]
fn a_workbook_can_have_all_its_cells_unlocked() {
    let formats = "<xf numFmtId=\"0\" applyProtection=\"1\"><protection locked=\"0\"/></xf>\
                   <xf numFmtId=\"0\" applyProtection=\"1\"><protection locked=\"1\"/></xf>";
    let inside =
        "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>1</v></c></row>\
                  </sheetData><sheetProtection sheet=\"1\"/>";
    let book = book("all-unlocked.xlsx", formats, inside);

    for (cell, exit_code) in [("A1", 0), ("Z99", 0), ("B1", 4)] {
        let written = write_five(&book, "all-unlocked", cell, &[]);
        assert_eq!(written.0, exit_code, "{cell}");
    }
}

#[test]
fn a_sheet_with_a_password_is_unlocked_only_with_it() {
    let password_file = |name: &str, text: &str| {
        let path = new_path(name);
        fs::write(&path, text).unwrap();
        path
    };
    let right = password_file("right-password.txt", "test\n");
    let marked = password_file("marked-password.txt", "\u{feff}test\r\n");
    let wrong = password_file("wrong-password.txt", "Test");
    let unknown_method = PASSWORD.replace("SHA-512", "MD5");
    let damaged = PASSWORD.replace("BzCkbn4x/mMZ", "?");

    for (name, attributes, password, refused_as) in [
        ("new-right", PASSWORD, Some(&right), None),
        ("old-right", OLD_PASSWORD, Some(&right), None),
        ("byte-order-mark", PASSWORD, Some(&marked), None),
        ("none-needed", "", None, None),
        ("not-needed", "", Some(&wrong), None),
        ("new-wrong", PASSWORD, Some(&wrong), Some("wrong-password")),
        (
            "old-wrong",
            OLD_PASSWORD,
            Some(&wrong),
            Some("wrong-password"),
        ),
        ("missing", PASSWORD, None, Some("password-needed")),
        (
            "unknown-method",
            &unknown_method,
            Some(&right),
            Some("unsupported-password"),
        ),
        ("damaged", &damaged, Some(&right), Some("damaged-password")),
        ("damaged-missing", &damaged, None, Some("damaged-password")),
    ] {
        let book = protected_book(&format!("{name}.xlsx"), attributes);
        let output = new_path(&format!("{name}-saved.xlsx"));
        let edit = json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]);
        let edits = write_edits(&format!("{name}.json"), &edit);
        let mut command = vec![
            "edit", &book, "--edits", &edits, "--unlock", "Data", "--output", &output,
        ];
        if let Some(path) = password {
            command.extend(["--password-file", path]);
        }

        let as_text = run(&[&*command, &["--json"]].concat());
        let report: Value = serde_json::from_str(as_text.output.lines().next().unwrap()).unwrap();

        assert_eq!(
            as_text.exit_code,
            if refused_as.is_some() { 4 } else { 0 },
            "{name}"
        );
        if let Some(code) = refused_as {
            assert_eq!(report["problems"][0]["code"], code, "{name}");
            assert!(!fs::exists(&output).unwrap(), "{name}");
        } else {
            let protection = format!("<sheetProtection sheet=\"1\" {attributes}/>");
            assert!(sheet_xml(&output).contains(&protection), "{name}");
        }
        let said = format!("{}{}", as_text.output, as_text.messages).to_lowercase();
        let paths = said
            .replace("right-password.txt", "")
            .replace("wrong-password.txt", "");
        assert!(
            !paths.contains("\"test\"") && !paths.contains(" test "),
            "{said}"
        );
    }
}

#[test]
fn a_password_can_come_from_standard_input_but_not_beside_the_edits() {
    let book = protected_book("typed-password.xlsx", PASSWORD);
    let edit = json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]);
    let edits = write_edits("typed-password.json", &edit);

    let refused = "can't both come from standard input";
    for (edits_from, exit_code, message) in [(edits.as_str(), 0, ""), ("-", 2, refused)] {
        let mut program = Command::new(env!("CARGO_BIN_EXE_sheetwrite"))
            .args(["edit", &book, "--edits", edits_from, "--unlock", "Data"])
            .args(["--password-file", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // The second one ends without reading it.
        _ = program.stdin.take().unwrap().write_all(b"test\r\n");
        let ended = program.wait_with_output().unwrap();
        let said = String::from_utf8(ended.stderr).unwrap();
        assert_eq!(ended.status.code(), Some(exit_code), "{said}");
        assert!(said.contains(message), "{said}");
    }

    let without_sheet = run(&["edit", &book, "--edits", &edits, "--password-file", "-"]);
    assert_eq!(without_sheet.exit_code, 2);
    let no_sheet = write_five(&book, "typed-password", "A1", &["--unlock", "Other"]);
    assert_eq!(no_sheet, (2, vec!["sheet-not-found".to_owned()]));
}

/// They open cells for some people, so they never close one.
#[test]
fn ranges_for_certain_people_open_nothing_and_close_nothing() {
    let inside = "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\" s=\"1\"><v>1</v></c></row></sheetData>\
                  <sheetProtection sheet=\"1\"/>\
                  <protectedRanges><protectedRange sqref=\"A1:B1\" name=\"Team\"/></protectedRanges>";
    let book = book("ranges.xlsx", FORMATS, inside);

    let closed = (4, vec!["protected-sheet".to_owned()]);
    assert_eq!(write_five(&book, "ranges", "A1", &[]), closed);
    let open = (0, vec!["not-checked".to_owned()]);
    assert_eq!(write_five(&book, "ranges", "B1", &[]), open);
}

/// Nobody could say then whether the cells are locked.
#[test]
fn a_file_that_lacks_a_format_is_not_opened() {
    for (name, columns, format) in [
        ("cell-format", "", "9"),
        (
            "column-format",
            "<cols><col min=\"1\" max=\"1\" style=\"9\"/></cols>",
            "1",
        ),
    ] {
        let inside = format!(
            "{columns}<sheetData><row r=\"1\"><c r=\"A1\" s=\"{format}\"><v>1</v></c></row></sheetData>\
             <sheetProtection sheet=\"1\"/>"
        );
        let book = book(&format!("{name}.xlsx"), FORMATS, &inside);
        let written = write_five(&book, name, "A1", &[]);
        assert_eq!(written, (3, vec!["invalid-workbook".to_owned()]), "{name}");
    }
}

/// The format of a row can lock its blank cells, and the workbook doesn't know it yet.
#[test]
fn a_protected_sheet_with_formatted_rows_stays_closed() {
    let rows = "<sheetData><row r=\"1\"><c r=\"A1\" s=\"1\"><v>1</v></c></row>\
                <row r=\"2\" s=\"0\" customFormat=\"1\"/></sheetData>";
    let protected = format!("{rows}<sheetProtection sheet=\"1\"/>");
    let closed = book("formatted-rows.xlsx", FORMATS, &protected);
    let open = book("formatted-rows-open.xlsx", FORMATS, rows);

    let refused = (4, vec!["protected-sheet".to_owned()]);
    assert_eq!(write_five(&closed, "formatted-rows", "A1", &[]), refused);
    let unlocked = write_five(&closed, "formatted-rows", "A1", &["--unlock", "Data"]);
    assert_eq!(unlocked, (0, vec![]));
    assert_eq!(write_five(&open, "formatted-rows", "A1", &[]), (0, vec![]));
}

/// Two blank cells with the format for text, in the last row and the last column. A sheet can't be
/// so long and so wide at once, but hardly an edit needs both.
#[test]
fn formats_of_far_blank_cells_stop_only_an_edit_that_needs_them() {
    let inside = "<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"XFD1\" s=\"2\"/></row>\
                  <row r=\"1048576\"><c r=\"A1048576\" s=\"2\"/></row></sheetData>";
    let open = book("far-formats.xlsx", FORMATS, inside);
    let protected = format!("{inside}<sheetProtection sheet=\"1\"/>");
    let locked = book("far-formats-locked.xlsx", FORMATS, &protected);
    let typed = |cell: &str| json!({"action": "enterText", "target": format!("Data!{cell}"), "text": "0012"});

    for cell in ["A1", "B1", "XFD1", "A1048576"] {
        assert_eq!(write_five(&open, "far-formats", cell, &[]).0, 0, "{cell}");
    }
    for (cell, after) in [
        ("A1", json!(12)),
        ("A1048576", json!("0012")),
        ("XFD1", json!("0012")),
    ] {
        let edits = write_edits("far-formats-typed.json", &json!([typed(cell)]));
        let (exit_code, report) = run_for_json(&["edit", &open, "--edits", &edits]);
        assert_eq!(exit_code, 0, "{report}");
        assert_eq!(report["written"][0]["after"], after, "{cell}");
    }

    let too_large = (4, vec!["not-calculated".to_owned()]);
    let both = json!([typed("A1048576"), typed("XFD1")]);
    assert_eq!(edit_book(&open, "far-formats", &both, &[]), too_large);
    // Any of its formats can lock a cell.
    assert_eq!(write_five(&locked, "far-formats", "A1", &[]), too_large);

    // They don't count for an edit of another sheet.
    let path = write_workbook(&Written {
        file_name: "far-formats-elsewhere.xlsx",
        after_sheets: "",
        sheets: &[("Data", "<sheetData/>"), ("Far", &protected)],
        table: None,
        pivot: None,
        formats: Some(FORMATS),
    });
    let elsewhere = path.to_str().unwrap();
    assert_eq!(write_five(elsewhere, "far-formats", "A1", &[]), (0, vec![]));
}

#[test]
fn typed_text_stays_as_it_is_in_a_cell_for_text() {
    let inside = "<cols><col min=\"2\" max=\"2\" style=\"2\"/></cols>\
                  <sheetData><row r=\"1\"><c r=\"A1\" s=\"2\"/><c r=\"C1\"><v>1</v></c></row>\
                  <row r=\"3\" s=\"2\" customFormat=\"1\"><c r=\"D3\"><v>1</v></c><c r=\"E3\"/><c r=\"F3\" s=\"0\"/></row>\
                  <row r=\"4\" s=\"2\" customFormat=\"1\"/>\
                  <row r=\"5\" s=\"0\" customFormat=\"1\"><c r=\"C5\" s=\"2\"/></row></sheetData>";
    let book = book("typed-text.xlsx", FORMATS, inside);
    let typed = |cell: &str, text: &str| {
        let edit = json!([{"action": "enterText", "target": format!("Data!{cell}"), "text": text}]);
        let edits = write_edits("typed-text.json", &edit);
        run_for_json(&["edit", &book, "--edits", &edits])
    };

    for text in ["0012", "2026-01-02", "1/2", "TRUE", "=A1", "5%"] {
        // By its own format, by that of its column, and by that of its row.
        for cell in ["A1", "B1", "B9", "C5", "A3", "H4"] {
            let (exit_code, report) = typed(cell, text);
            assert_eq!(exit_code, 0, "{cell} {text} {report}");
            assert_eq!(report["written"][0]["after"], text, "{cell} {report}");
        }
    }

    // Its own format counts before that of its row, and that before the one of its column.
    for cell in ["C1", "D3", "E3", "F3", "B5", "C6"] {
        let (_, of_number) = typed(cell, "0012");
        assert_eq!(of_number["written"][0]["after"], 12, "{cell}");
    }
    let (_, of_rows) = typed("H2:H5", "0012");
    let written = of_rows["written"].as_array().unwrap().iter();
    let after: Vec<_> = written.map(|cell| cell["after"].clone()).collect();
    assert_eq!(after, [json!(12), json!("0012"), json!("0012"), json!(12)]);
    let (exit_code, refusal) = typed("C1", "5%");
    assert_eq!(
        (exit_code, &refusal["problems"][0]["code"]),
        (4, &json!("edit-not-supported"))
    );
}

/// The format for text, a plain one and none.
const KINDS: [Option<u32>; 3] = [Some(2), Some(0), None];

const fn format_of_column(column: char) -> Option<u32> {
    match column {
        'B' | 'H' => Some(2),
        'D' | 'J' => Some(0),
        _ => None,
    }
}

/// Each tenth row has no formats.
fn format_of_row(row: usize) -> Option<u32> {
    KINDS.get((row - 1) % 10 / 3).copied().flatten()
}

fn own_format(row: usize, column: char) -> Option<u32> {
    let has_own = row % 10 != 0 && "BCDHIJ".contains(column);
    has_own.then(|| KINDS[(row - 1) % 10 % 3]).flatten()
}

/// Each way in which a cell, its row and its column can have one of the [`KINDS`], inside of the
/// used area, below it and beside it.
fn table_of_formats() -> String {
    let cell = |row: usize, column: char| match own_format(row, column) {
        Some(format) => format!("<c r=\"{column}{row}\" s=\"{format}\"/>"),
        None if (row, column) == (10, 'F') => "<c r=\"F10\"><v>1</v></c>".to_owned(),
        None => String::new(),
    };
    let rows = (1..=20).map(|row| {
        let cells: String = ('B'..='J').map(|column| cell(row, column)).collect();
        let own = format_of_row(row).map(|format| format!(" s=\"{format}\" customFormat=\"1\""));
        format!("<row r=\"{row}\"{}>{cells}</row>", own.unwrap_or_default())
    });
    let columns = [(2, 2), (4, 0), (8, 2), (10, 0)].map(|(number, format)| {
        format!("<col min=\"{number}\" max=\"{number}\" style=\"{format}\"/>")
    });
    format!(
        "<cols>{}</cols><sheetData>{}</sheetData>",
        columns.concat(),
        rows.collect::<String>()
    )
}

#[test]
fn typed_text_follows_the_format_of_each_cell_however_it_is_reached() {
    let book = book("table-of-formats.xlsx", FORMATS, &table_of_formats());

    let single =
        (1..=20).flat_map(|row| "BCDHIJ".chars().map(move |column| format!("{column}{row}")));
    let whole_rows = (1..=20).map(|row| format!("{row}:{row}"));
    let whole_columns = ('A'..='K').map(|column| format!("{column}:{column}"));
    let areas = ["A1:K20", "C2:I15", "1:20", "A:K"].map(str::to_owned);
    let targets = single.chain(whole_rows).chain(whole_columns).chain(areas);
    let typed = targets.map(|target| {
        json!([{"action": "enterText", "target": format!("Data!{target}"), "text": "0012"}])
    });
    let blocks = [
        ("A1", 20, 11),
        ("C2", 14, 7),
        ("A15", 1, 11),
        ("H1", 20, 1),
        ("H12", 1, 1),
    ];
    let pasted = blocks.map(|(first, row_count, column_count)| {
        let values = vec![vec!["0012"; column_count]; row_count];
        json!([{"action": "writeCells", "target": format!("Data!{first}"), "values": values, "parseTexts": true}])
    });
    for edit in typed.chain(pasted) {
        let target = edit[0]["target"].as_str().unwrap();
        let edits = write_edits("table-of-formats.json", &edit);
        let (exit_code, report) =
            run_for_json(&["edit", &book, "--edits", &edits, "--limit", "1000"]);
        assert_eq!(exit_code, 0, "{target} {report}");

        let written = report["written"].as_array().unwrap();
        assert!(!written.is_empty(), "{target}");
        for cell in written {
            let place = cell["cell"]
                .as_str()
                .unwrap()
                .strip_prefix("Data!")
                .unwrap();
            let (letter, number) = place.split_at(1);
            let (column, row) = (letter.parse().unwrap(), number.parse().unwrap());
            let format = own_format(row, column)
                .or_else(|| format_of_row(row))
                .or_else(|| format_of_column(column));
            let expected = if format == Some(2) {
                json!("0012")
            } else {
                json!(12)
            };
            assert_eq!(cell["after"], expected, "{target}: {place}");
        }
    }
}

/// Whole rows and columns end with the sheet, also where rows have a format.
#[test]
fn text_typed_into_whole_lines_fills_no_more_cells_because_of_formats() {
    let formatted: String = (3..=300)
        .map(|row| format!("<row r=\"{row}\" s=\"2\" customFormat=\"1\"/>"))
        .collect();
    let inside = |rows: &str| {
        format!("<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"C1\"><v>1</v></c></row>{rows}</sheetData>")
    };
    let plain = book("whole-lines.xlsx", FORMATS, &inside(""));
    let with_formats = book("whole-lines-formats.xlsx", FORMATS, &inside(&formatted));
    let typed = |target: &str| json!({"action": "enterText", "target": format!("Data!{target}"), "text": "0012"});
    let edit = |book: &str, edits: Value| {
        let list = write_edits("whole-lines.json", &edits);
        run_for_json(&["edit", book, "--edits", &list, "--limit", "1000"])
    };

    for (target, count, last) in [("1:300", 900, "0012"), ("A:C", 3, "")] {
        let (_, before) = edit(&plain, json!([typed(target)]));
        let (exit_code, after) = edit(&with_formats, json!([typed(target)]));
        assert_eq!(exit_code, 0, "{after}");
        assert_eq!(
            before["written"].as_array().unwrap().len(),
            count,
            "{target}"
        );
        let written = after["written"].as_array().unwrap();
        assert_eq!(written.len(), count, "{target}");
        assert_eq!(written[0]["after"], 12, "{target}");
        if !last.is_empty() {
            assert_eq!(written[count - 1]["after"], last, "{target}");
        }
    }

    // A cell with a format of its row makes the sheet longer, and then a whole column goes there.
    let (exit_code, longer) = edit(&with_formats, json!([typed("B5"), typed("A:A")]));
    assert_eq!(exit_code, 0, "{longer}");
    let written = longer["written"].as_array().unwrap().iter();
    let after: Vec<_> = written.map(|cell| cell["after"].clone()).collect();
    assert_eq!(
        json!(after),
        json!([12, 12, "0012", "0012", "0012", "0012"])
    );

    // The same for the formats of single cells below and beside the others.
    let far = "<row r=\"9\"><c r=\"A9\" s=\"2\"/><c r=\"M9\" s=\"2\"/></row>";
    let with_cells = book("whole-lines-cells.xlsx", FORMATS, &inside(far));
    for (edits, texts) in [
        (json!([typed("9:9")]), vec!["Data!A9"]),
        (json!([typed("9:9"), typed("Z1")]), vec!["Data!A9"]),
        (json!([typed("A9"), typed("A:A")]), vec!["Data!A9"]),
        (json!([typed("A:A")]), vec![]),
    ] {
        let (exit_code, report) = edit(&with_cells, edits.clone());
        assert_eq!(exit_code, 0, "{report}");
        let written = report["written"].as_array().unwrap().iter();
        let as_text = written.filter(|cell| cell["after"] == "0012");
        let found: Vec<_> = as_text.map(|cell| cell["cell"].as_str().unwrap()).collect();
        assert_eq!(found, texts, "{edits}");
    }

    // Nobody knows before the first edit that the column will go to row 9.
    let value = json!({"action": "writeCells", "target": "Data!B9", "values": 5});
    let edits = json!([value, typed("A:A")]);
    assert_eq!(edit_book(&plain, "whole-lines-longer", &edits, &[]).0, 0);
    let refused = (4, vec!["edit-not-supported".to_owned()]);
    for book in [&with_formats, &with_cells] {
        assert_eq!(edit_book(book, "whole-lines-longer", &edits, &[]), refused);
    }
    // Nor that the row will go to column Z.
    let wider = json!([typed("Z1"), typed("9:9")]);
    assert_eq!(
        edit_book(&with_cells, "whole-lines-longer", &wider, &[]),
        refused
    );
    let elsewhere =
        json!([typed("B:B"), {"action": "writeCells", "target": "Data!A9", "values": 5}]);
    assert_eq!(
        edit_book(&with_cells, "whole-lines-longer", &elsewhere, &[]).0,
        0
    );
}

#[test]
fn a_locked_cell_says_how_to_go_on() {
    let book = protected_book("locked-cell.xlsx", "");
    let edit = json!([{"action": "writeCells", "target": "Data!A1", "values": 5}]);
    let edits = write_edits("locked-cell.json", &edit);

    let ran = run(&["edit", &book, "--edits", &edits]);

    assert_eq!(ran.exit_code, 4);
    assert!(ran.messages.contains("--unlock"), "{}", ran.messages);
}
