use std::io::Cursor;

use sheetwrite_document::{from_json, to_json, Problem, SheetSettings, WorkbookSettings};

use crate::workbook_tests::{write_workbook, Spelled};
use crate::{Limits, WorkbookReader};

struct Read {
    settings: SheetSettings,
    of_workbook: WorkbookSettings,
    tab_color: String,
    messages: Vec<String>,
}

fn read(workbook_elements: &str, before_rows: &str, after_rows: &str) -> Read {
    let listed = format!(
        "<sheets><sheet name=\"It's, all\" sheetId=\"1\" r:id=\"rId1\"/></sheets>{workbook_elements}"
    );
    let sheet = format!("{before_rows}<sheetData/>{after_rows}");
    let file = write_workbook(&listed, "", &sheet);
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let of_workbook = workbook.settings();

    let mut reader = workbook.sheet(0).unwrap().unwrap();
    while reader.next_block(&mut Spelled).unwrap().is_some() {}
    Read {
        settings: reader.take_settings(),
        of_workbook,
        tab_color: to_json(&reader.tab_color()),
        messages: reader.problems().iter().map(message).collect(),
    }
}

fn message(problem: &Problem) -> String {
    problem.message.clone()
}

const NAMES: &str = "<definedNames>\
    <definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">'It''s, all'!$A$1:$C$9,'It''s, all'!$E:$F</definedName>\
    <definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">'It''s, all'!$B:$C,'It''s, all'!$1:$2</definedName>\
    </definedNames>";

#[test]
fn reads_every_setting_of_a_sheet() {
    let read = read(
        NAMES,
        "<sheetPr><tabColor rgb=\"FFFF0000\"/><outlinePr summaryBelow=\"0\"/><pageSetUpPr fitToPage=\"1\"/></sheetPr>\
         <sheetViews><sheetView showGridLines=\"0\" showZeros=\"0\" rightToLeft=\"1\" view=\"pageLayout\" zoomScale=\"85\" workbookViewId=\"0\">\
         <pane xSplit=\"1\" ySplit=\"2\" topLeftCell=\"B3\" state=\"frozen\"/><selection sqref=\"D4\"/></sheetView></sheetViews>\
         <sheetFormatPr defaultRowHeight=\"20\" customHeight=\"1\" defaultColWidth=\"12\"/>",
        "<sheetProtection sheet=\"1\" password=\"CC1A\" objects=\"1\" sort=\"0\" selectLockedCells=\"1\"/>\
         <printOptions horizontalCentered=\"1\" gridLines=\"1\"/>\
         <pageMargins left=\"0.5\" right=\"0.5\" top=\"1\" bottom=\"1\" header=\"0.3\" footer=\"0.3\"/>\
         <pageSetup paperSize=\"9\" scale=\"70\" fitToHeight=\"0\" orientation=\"landscape\" errors=\"NA\" firstPageNumber=\"3\" useFirstPageNumber=\"1\"/>\
         <headerFooter differentFirst=\"1\" scaleWithDoc=\"0\"><oddHeader>&amp;P</oddHeader><evenHeader>off</evenHeader><firstFooter>one</firstFooter></headerFooter>\
         <rowBreaks count=\"2\"><brk id=\"30\" man=\"1\"/><brk id=\"40\"/></rowBreaks>",
    );

    let expected = r#"{
        "lineDefaults":{"height":20,"width":12,"sumsUpAbove":true},
        "view":{"layout":"pages","zoomPercent":85,"isRightToLeft":true,"hidesGridLines":true,"hidesZeros":true},
        "frozen":{"rowCount":2,"columnCount":1},
        "pageSetup":{"areas":["A1:C9","E:F"],"titleRows":{"firstIndex":0,"lastIndex":1},
            "titleColumns":{"firstIndex":1,"lastIndex":2},"rowBreaks":[30],"paper":9,
            "orientation":"landscape","size":{"fitPages":{"wide":1}},
            "margins":{"left":0.5,"right":0.5,"top":1,"bottom":1,"header":0.3,"footer":0.3},
            "isCenteredHorizontally":true,"printsGridLines":true,"firstPageNumber":3,
            "errors":"notAvailable","texts":{"allOrOddPages":{"header":"&P"},
            "firstPage":{"footer":"one"},"keepsItsSize":true}},
        "protection":{"password":{"legacyHash":52250},"allowsSorting":true,
            "allowsEditingScenarios":true,"refusesSelectingLockedCells":true}}"#;
    assert_eq!(
        to_json(&read.settings),
        to_json(&from_json::<SheetSettings>(expected).unwrap())
    );
    assert_eq!(read.tab_color, "\"#ff0000\"");
    assert_eq!(read.messages, [""; 0]);
}

#[test]
fn a_sheet_that_says_nothing_has_the_default_settings() {
    let read = read(
        "<workbookProtection/>",
        "<sheetPr/><sheetViews><sheetView zoomScale=\"100\" view=\"normal\" workbookViewId=\"0\"/></sheetViews>\
         <sheetFormatPr defaultRowHeight=\"15\"/>",
        "<sheetProtection password=\"CC1A\"/><pageSetup orientation=\"default\" scale=\"100\"/>",
    );

    assert_eq!(read.settings, SheetSettings::default());
    assert_eq!(read.of_workbook, WorkbookSettings::default());
    assert_eq!(read.messages, [""; 0]);
}

#[test]
fn reads_the_protection_of_a_workbook() {
    let read = read(
        "<workbookProtection lockStructure=\"1\" workbookAlgorithmName=\"SHA-512\" \
          workbookHashValue=\"aGFzaA==\" workbookSaltValue=\"c2FsdA==\" workbookSpinCount=\"100000\"/>",
        "",
        "",
    );

    let expected = r#"{"protection":{"locksSheets":true,"password":{"hash":{"algorithm":"SHA-512",
        "salt":"c2FsdA==","hash":"aGFzaA==","roundCount":100000}}}}"#;
    assert_eq!(read.of_workbook, from_json(expected).unwrap());
}

#[test]
fn names_what_it_cannot_read() {
    let calculated = "<definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">\
        OFFSET(Data!$A$1,0,0,9,2)</definedName></definedNames>";
    for (names, before, after, expected) in [
        (calculated, "", "", "The print area or the print titles can't be read"),
        ("", "<sheetViews><sheetView workbookViewId=\"0\"><pane xSplit=\"2000\"/></sheetView></sheetViews>", "", "A split window can't be read"),
        ("", "<sheetFormatPr defaultRowHeight=\"15\" zeroHeight=\"1\"/>", "", "The sheet hides all rows that it doesn't name"),
        ("", "", "<pageSetup paperHeight=\"297mm\"/>", "A paper size of the user's own"),
        ("", "", "<pageSetup scale=\"5\"/>", "A setting of the sheet can't be read"),
        ("", "", "<sheetProtection sheet=\"1\" password=\"none\"/>", "A setting of the sheet can't be read"),
    ] {
        let read = read(names, before, after);
        assert_eq!(read.messages.len(), 1, "{expected}");
        assert!(read.messages[0].starts_with(expected), "{:?}", read.messages);
    }
}
