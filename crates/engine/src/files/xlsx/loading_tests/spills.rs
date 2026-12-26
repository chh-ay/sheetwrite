//! Arrays of a file: which cells they get, and the room that their sheet makes.

use sheetwrite_document::problem::ProblemCode;

use super::{array, load, load_sheets, problems, read, shown, size};
use crate::files::xlsx::test_workbook::write_workbook;
use crate::host::families::Module;

/// The second spill is as long as the first, which gets its room only after the load.
#[test]
fn a_sheet_grows_for_its_spills() {
    let first = array("A1", "A1:A2", "SEQUENCE(4)");
    let second = array("C1", "C1", "TRANSPOSE(_xlfn.ANCHORARRAY(A1))");
    let (store, sheets) = load_sheets(&[
        &format!("<row r=\"1\">{first}{second}</row>"),
        "<row r=\"1\"><c r=\"A1\"><v>1</v></c></row>",
    ]);

    assert_eq!(shown(&store, sheets[0], 3, 0), "4");
    assert_eq!(shown(&store, sheets[0], 0, 5), "4");
    assert_eq!(size(&store, sheets[0]), (4, 6));
    assert_eq!(size(&store, sheets[1]), (1, 1));
}

/// B1 comes first, so it gets B2 unless the file says that A2 had it.
#[test]
fn a_spill_keeps_the_cells_that_it_had_in_the_file() {
    let rows = |b1: &str, a2: &str| {
        format!(
            "<row r=\"1\"><c r=\"B1\" t=\"e\"><f t=\"array\" ref=\"{b1}\">SEQUENCE(3)</f><v>{}</v></c></row>\
             <row r=\"2\"><c r=\"A2\" t=\"e\"><f t=\"array\" ref=\"{a2}\">SEQUENCE(1,3)</f><v>{}</v></c></row>",
            if b1 == "B1" { "#SPILL!" } else { "#N/A" },
            if a2 == "A2" { "#SPILL!" } else { "#N/A" },
        )
    };

    for (b1, a2, holders, expected) in [
        ("B1", "A2:C2", vec![(1, 0)], ["#SPILL!", "1", "2"]),
        ("B1:B3", "A2", vec![], ["1", "#SPILL!", "2"]),
        ("B1", "A2", vec![], ["1", "#SPILL!", "2"]),
    ] {
        let file = write_workbook(&[&rows(b1, a2)]);
        let workbook = read(file.clone(), 1000).unwrap();
        assert_eq!(workbook.spill_holders(0).collect::<Vec<_>>(), holders);

        let (store, attached) = load(file);
        let shown_at = |row, column| shown(&store, attached.sheets[0], row, column);
        assert_eq!(
            [shown_at(0, 1), shown_at(1, 0), shown_at(1, 1)],
            expected,
            "{b1} {a2}"
        );
    }
}

/// Such a file comes from a program that doesn't calculate. Recorded in Excel.
#[test]
fn the_later_of_two_spills_without_results_gets_the_cells() {
    let rows = "<row r=\"1\"><c r=\"B1\"><f t=\"array\" ref=\"B1\">SEQUENCE(3)</f></c></row>\
                <row r=\"2\"><c r=\"A2\"><f t=\"array\" ref=\"A2\">SEQUENCE(1,3)</f></c></row>";
    let (store, sheets) = load_sheets(&[rows]);

    let shown_at = |row, column| shown(&store, sheets[0], row, column);
    assert_eq!(
        [shown_at(0, 1), shown_at(1, 0), shown_at(1, 1)],
        ["#SPILL!", "1", "2"]
    );
}

#[test]
fn a_sheet_grows_for_no_spill_with_a_cell_in_its_way() {
    let spill = array("A1", "A1", "SEQUENCE(9)");
    let below = "<row r=\"2\"><c r=\"A2\"><v>7</v></c></row>";
    let (store, sheets) = load_sheets(&[&format!("<row r=\"1\">{spill}</row>{below}")]);

    assert_eq!(shown(&store, sheets[0], 0, 0), "#SPILL!");
    assert_eq!(size(&store, sheets[0]), (2, 1));
}

#[test]
fn a_spill_that_needs_too_many_cells_spoils_no_other_one() {
    // The second makes the sheet so wide that it can't store a whole column.
    let large = array("A1", "A1", "SEQUENCE(1048576)");
    let small = array("XFD1", "XFD1", "SEQUENCE(2)");
    let row = format!("<row r=\"1\">{large}{small}</row>");
    let (store, attached) = load(write_workbook(&[&row]));

    let sheet = attached.sheets[0];
    assert_eq!(shown(&store, sheet, 0, 0), "#SPILL!");
    assert_eq!(shown(&store, sheet, 1, 16_383), "2");
    assert_eq!(size(&store, sheet), (2, 16_384));
    let [(ProblemCode::SpillNeedsRoom, _)] = problems(&attached)[..] else {
        panic!("{:?}", problems(&attached));
    };
}

#[test]
fn a_loop_keeps_its_saved_values_when_its_sheet_grows() {
    let spill = array("A1", "A1", "SEQUENCE(3)");
    let circular = "<c r=\"B1\"><f ca=\"1\">C1</f><v>5</v></c>\
                    <c r=\"C1\"><f ca=\"1\">B1</f><v>5</v></c>";
    let (store, sheets) = load_sheets(&[&format!("<row r=\"1\">{spill}{circular}</row>")]);

    assert_eq!(shown(&store, sheets[0], 2, 0), "3");
    assert_eq!(shown(&store, sheets[0], 0, 1), "5");
}

#[test]
fn names_the_modules_that_a_spill_may_need() {
    let modules = |cells: &str| {
        let file = write_workbook(&[&format!("<row r=\"1\">{cells}</row>")]);
        read(file, 1_000).expect("sound").modules_for_spills()
    };
    let bessel = "<c r=\"B1\"><f>BESSELI(1,1)</f></c>";
    let always = Module::Array.bit() | Module::Math.bit();

    assert_eq!(modules(bessel), 0);
    let spill = array("A1", "A1", "_xlfn.SEQUENCE(B1)");
    let with_bessel = modules(&format!("{spill}{bessel}"));
    assert_eq!(with_bessel, always | Module::Engineering.bit());
}
