use std::io::Cursor;

use crate::workbook_tests::{write_styled_workbook, Spelled, ONE_SHEET};
use crate::{Limits, Unread, WorkbookReader};

/// Each as `parent/element` or `parent@attribute`, with a count above 1.
fn spelled(unread: &Unread) -> Vec<String> {
    let kinds = unread.kinds().iter();
    kinds
        .map(|kind| {
            let mark = if kind.is_attribute { '@' } else { '/' };
            let count = match kind.count {
                1 => String::new(),
                several => format!(" {several}"),
            };
            format!("{}{mark}{}{count}", kind.parent, kind.name)
        })
        .collect()
}

/// What nobody asked for in the workbook's own parts, and in its sheet.
fn unread_in(workbook: &str, strings: &str, styles: &str, sheet: &str) -> [Vec<String>; 2] {
    let file = write_styled_workbook(workbook, strings, styles, sheet);
    let mut opened = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let of_workbook = spelled(opened.unread());
    let mut reader = opened.sheet(0).unwrap().unwrap();
    while reader.next_block(&mut Spelled).unwrap().is_some() {}
    [of_workbook, spelled(&reader.take_unread())]
}

#[test]
fn details_that_nothing_reads_are_collected_where_they_are() {
    let workbook = format!("{ONE_SHEET}<calcPr calcId=\"191029\" calcMode=\"manual\" news=\"1\"/>");
    let strings = "<si><t>a</t><news/></si>";
    let styles = "<fonts><font><b/><glow size=\"2\"><inner/></glow></font></fonts>\
         <cellXfs><xf shine=\"1\"><alignment tilt=\"3\"/></xf></cellXfs>\
         <cellStyles><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/>\
         <cellStyle name=\"Mine\" xfId=\"1\"/></cellStyles>\
         <tableStyles defaultTableStyle=\"TableStyleMedium2\"><tableStyle name=\"Own\"/></tableStyles>";
    let sheet = "<sheetData><row r=\"1\" glow=\"1\"><c r=\"A1\" shine=\"1\"><v>1</v></c>\
         <c r=\"B1\" shine=\"1\"><v>2</v></c></row></sheetData>";

    let [of_workbook, of_sheet] = unread_in(&workbook, strings, styles, sheet);
    let expected = [
        "calcPr@calcMode",
        "calcPr@news",
        "si/news",
        "font/glow",
        "xf@shine",
        "alignment@tilt",
        "cellStyles/cellStyle",
        "tableStyles/tableStyle",
    ];
    assert_eq!(of_workbook, expected);
    assert_eq!(of_sheet, ["row@glow", "c@shine 2"]);
}

/// Without attributes, only the element itself can tell.
#[test]
fn an_unknown_element_without_attributes_is_collected() {
    let sheet = "<sheetPr><news/></sheetPr><sheetViews><sheetView><news/></sheetView></sheetViews>\
         <sheetData/><rowBreaks><news/></rowBreaks>";

    let [_, of_sheet] = unread_in(ONE_SHEET, "", "", sheet);
    assert_eq!(
        of_sheet,
        ["sheetPr/news", "sheetView/news", "rowBreaks/news"]
    );
}

/// Excel marks its own style when somebody changes it.
#[test]
fn a_changed_style_of_excels_own_is_collected() {
    let styles = "<cellStyles><cellStyle name=\"Good\" xfId=\"1\" builtinId=\"26\" \
         customBuiltin=\"1\"/></cellStyles>";

    let [of_workbook, _] = unread_in(ONE_SHEET, "", styles, "<sheetData/>");
    assert_eq!(of_workbook, ["cellStyle@customBuiltin"]);
}

/// Otherwise people would stop reading what is reported.
#[test]
fn what_excel_writes_into_every_file_is_not_collected() {
    let workbook = format!(
        "<workbookPr defaultThemeVersion=\"166925\"/>{ONE_SHEET}\
         <calcPr calcId=\"191029\" calcMode=\"auto\"/>"
    );
    let strings = "<si><t xml:space=\"preserve\"> a</t><phoneticPr fontId=\"1\"/></si>";
    let styles = "<fonts count=\"1\" x14ac:knownFonts=\"1\"><font><sz val=\"11\"/>\
         <color theme=\"1\" rgb=\"FF000000\"/></font></fonts>\
         <cellXfs count=\"1\"><xf numFmtId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
         <dxfs count=\"0\"/><tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" \
         defaultPivotStyle=\"PivotStyleLight16\"/>";
    let sheet = "<sheetData><row r=\"1\" spans=\"1:2\" ht=\"15\" x14ac:dyDescent=\"0.25\">\
         <c r=\"A1\"><f ca=\"1\">NOW()</f><v>1</v></c></row></sheetData>";

    let nothing: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    assert_eq!(unread_in(&workbook, strings, styles, sheet), nothing);
}

/// A file can bring any number of names.
#[test]
fn the_list_of_unread_details_stays_short() {
    let row: String = (0..300).map(|index| format!(" a{index}=\"\"")).collect();
    let cells: String = (0..3)
        .map(|part| {
            let own: Vec<&str> = row.split(' ').skip(1 + part * 100).take(100).collect();
            format!("<c {}/>", own.join(" "))
        })
        .collect();
    let sheet = format!("<sheetData><row>{cells}</row></sheetData>");

    let file = write_styled_workbook(ONE_SHEET, "", "", &sheet);
    let mut opened = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut reader = opened.sheet(0).unwrap().unwrap();
    while reader.next_block(&mut Spelled).unwrap().is_some() {}
    let unread = reader.take_unread();
    assert_eq!((unread.kinds().len(), unread.more()), (100, 200));
}
