//! What a sheet has besides its cells: settings, and rows that a person or a filter hides.

use sheetwrite_document::{from_json, to_json};

use super::{load, load_sheets, shown, write_workbook_with, Extras, MAIN};

#[test]
fn subtotals_leave_out_hidden_rows() {
    let (store, sheets) = load_sheets(&["<row r=\"1\"><c r=\"A1\"><v>1</v></c>\
         <c r=\"B1\"><f>SUBTOTAL(109,A1:A5)</f></c><c r=\"C1\"><f>SUBTOTAL(9,A1:A5)</f></c></row>\
         <row r=\"2\" hidden=\"1\"><c r=\"A2\"><v>2</v></c></row>\
         <row r=\"3\" ht=\"0\" customHeight=\"1\"><c r=\"A3\"><v>4</v></c></row>\
         <row r=\"5\"><c r=\"A5\"><v>8</v></c></row>\
         <row r=\"900\" hidden=\"1\"/>"]);

    assert_eq!(shown(&store, sheets[0], 0, 1), "9");
    assert_eq!(shown(&store, sheets[0], 0, 2), "15");
}

#[test]
fn the_document_gets_the_settings_of_a_file() {
    let filter =
        "<sheetProtection sheet=\"1\"/><autoFilter ref=\"A1:A4\"><filterColumn colId=\"0\">\
        <filters><filter val=\"1\"/></filters></filterColumn>\
        <sortState ref=\"A2:A4\"><sortCondition ref=\"A2:A4\"/></sortState></autoFilter>";
    let extras = Extras {
        before_cells: "<sheetPr><tabColor rgb=\"FF00FF00\"/></sheetPr><cols>\
            <col min=\"1\" max=\"5000\" width=\"5\" customWidth=\"1\"/>\
            <col min=\"5001\" max=\"16384\" width=\"7\" customWidth=\"1\"/></cols>",
        after_cells: filter,
        ..Extras::default()
    };
    let rows =
        "<row r=\"3\" hidden=\"1\"/><row r=\"7\" hidden=\"1\" ht=\"30\" customHeight=\"1\"/>";
    let (store, _) = load(write_workbook_with(&[rows], &extras));

    let document = store.document();
    let tab = &document.tabs().as_slice()[0];
    assert_eq!(to_json(&tab.color), "\"#00ff00\"");
    let settings = document.settings(&tab.sheet_id).unwrap();
    // The filter hides row 3, and nobody hid it by hand.
    let expected = r#"{"rows":[{"firstIndex":6,"lastIndex":6,"settings":{"isHidden":true,
        "height":{"points":30,"source":"set"}}}],"columns":[
        {"firstIndex":0,"lastIndex":4999,"settings":{"width":5}},
        {"firstIndex":5000,"lastIndex":16383,"settings":{"width":7}}],
        "filter":{"area":"A1:A4","columns":[{"column":"A","condition":{"values":{"texts":["1"],"periods":[]}}}]},
        "sort":{"area":"A2:A4","keys":[{"column":"A","by":{"value":{}}}]},
        "protection":{"allowsEditingObjects":true,"allowsEditingScenarios":true}}"#;
    assert_eq!(*settings, from_json(expected).unwrap());
}

#[test]
fn every_subtotal_leaves_out_filtered_rows() {
    let rows = "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Price</v></c>\
         <c r=\"C1\"><f>SUBTOTAL(9,A2:A5)</f></c><c r=\"D1\"><f>SUBTOTAL(109,A2:A5)</f></c></row>\
         <row r=\"2\"><c r=\"A2\"><v>1</v></c></row>\
         <row r=\"3\" hidden=\"1\"><c r=\"A3\"><v>2</v></c></row>\
         <row r=\"4\"><c r=\"A4\"><v>4</v></c></row>\
         <row r=\"5\" hidden=\"1\"><c r=\"A5\"><v>8</v></c></row>";
    let condition =
        "<filterColumn colId=\"0\"><filters><filter val=\"1\"/></filters></filterColumn>";
    let only_a_button = "<filterColumn colId=\"0\" hiddenButton=\"1\"/>";

    for (columns, expected) in [(condition, ["13", "5"]), (only_a_button, ["15", "5"])] {
        let table = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"Sales\" displayName=\"Sales\" ref=\"A1:A4\">\
             <autoFilter ref=\"A1:A4\">{columns}</autoFilter><tableColumns count=\"1\">\
             <tableColumn id=\"1\" name=\"Price\"/></tableColumns></table>"
        );
        let filter = format!("<autoFilter ref=\"A1:A4\">{columns}</autoFilter>");
        let on_table = Extras {
            table: Some(&table),
            ..Extras::default()
        };
        let on_sheet = Extras {
            after_cells: &filter,
            ..Extras::default()
        };

        for extras in [on_table, on_sheet] {
            let (store, attached) = load(write_workbook_with(&[rows], &extras));
            let sheet = attached.sheets[0];
            let totals = [2, 3].map(|column| shown(&store, sheet, 0, column));
            assert_eq!(totals, expected);
        }
    }
}
