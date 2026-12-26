//! Prints what an edit does to formulas that follow the clock.

use serde_json::json;

use crate::files::{new_path, sheet_xml, write_edits};
use crate::support::{one_sheet, run_for_json};

/// Saved on day 45_292. The edit is made on 2 January 2026, day 46_024.
#[test]
fn probe_the_clock() {
    let shrinking = "<row r=\"1\"><c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1:C3\">\
        _xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c><c r=\"D1\"><f>COUNT(C1:C3)</f><v>3</v></c></row>\
        <row r=\"2\"><c r=\"C2\"><v>2</v></c><c r=\"D2\"><f>C2+1</f><v>3</v></c></row>\
        <row r=\"3\"><c r=\"C3\"><v>3</v></c><c r=\"D3\"><f>C3+1</f><v>4</v></c></row>";
    let growing = "<row r=\"1\"><c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1\">\
        _xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c></row>\
        <row r=\"2\"><c r=\"D2\"><f>C2+1</f><v>1</v></c></row>";
    let onto_a_value = "<row r=\"1\"><c r=\"C1\" cm=\"1\"><f t=\"array\" ref=\"C1\">\
        _xlfn.SEQUENCE(DAY(TODAY()))</f><v>1</v></c><c r=\"D1\"><f>C1+1</f><v>2</v></c></row>\
        <row r=\"2\"><c r=\"C2\"><v>77</v></c></row>";
    let real_difference = "<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
        <c r=\"C1\"><f>IF(A1&gt;0,5,TODAY())</f><v>6</v></c></row>";
    let in_a_text = "<row r=\"1\"><c r=\"C1\" t=\"str\"><f>\"TODAY()\"&amp;1</f><v>old</v></c></row>";
    let in_a_let = "<row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"C1\">\
        <f>_xlfn.LET(_xlpm.d,TODAY(),_xlpm.d+A1)</f><v>45293</v></c></row>";
    let through_indirect = "<row r=\"1\"><c r=\"B1\"><f>TODAY()</f><v>45292</v></c>\
        <c r=\"C1\"><f>INDIRECT(\"B1\")+1</f><v>45293</v></c>\
        <c r=\"D1\"><f>C1+1</f><v>45294</v></c></row>";
    let three_deep = "<row r=\"1\"><c r=\"B1\"><f>TODAY()</f><v>45292</v></c>\
        <c r=\"C1\"><f>B1+1</f><v>45293</v></c><c r=\"D1\"><f>SUM(C:C)</f><v>45293</v></c>\
        <c r=\"E1\"><f>D1+1</f><v>45294</v></c></row>";

    for (name, rows) in [
        ("array gets smaller", shrinking),
        ("array gets larger", growing),
        ("array grows onto a value", onto_a_value),
        ("a real difference beside a clock that is not read", real_difference),
        ("TODAY() in a text", in_a_text),
        ("TODAY() in LET", in_a_let),
        ("through INDIRECT", through_indirect),
        ("three deep, over a whole column", three_deep),
    ] {
        let book = one_sheet("probe-clock.xlsx", rows);
        let sum = json!([{"action": "writeCells", "target": "Data!H1", "values": {"formula": "=COUNT(C1:E3)+SUM(D1:E3)"}}]);
        let edits = write_edits("probe-clock.json", &sum);
        let output = new_path("probe-clock-saved.xlsx");
        let (exit_code, report) = run_for_json(&[
            "edit", &book, "--edits", &edits, "--now", "2026-01-02", "--output", &output,
        ]);
        let changes = &report["results"]["changes"];
        println!("\n== {name}: exit {exit_code}\n  changes {changes}");
        println!("  problems {}", report["problems"]);
        println!("  saved {}", sheet_xml(&output));
        let (_, again) = run_for_json(&["recalc", &output, "--now", "2026-01-02"]);
        println!("  recalc would change {}", again["changes"]);
    }
}
