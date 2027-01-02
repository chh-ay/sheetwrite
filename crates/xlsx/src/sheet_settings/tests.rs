use std::io::Cursor;

use sheetwrite_document::{
    from_json, to_json, ColumnSettings, LineRuns, Problem, ProblemCode, RowSettings, SheetSettings,
    Style, WorkbookSettings,
};

use crate::workbook_tests::{write_styled_workbook, write_workbook, Spelled, ONE_SHEET};
use crate::workbook_writer::tests::{inside, part, plain_sheet, shown, write_sheet};
use crate::{Limits, NewSheet, NewWorkbook, WorkbookReader};

struct Read {
    settings: SheetSettings,
    of_workbook: WorkbookSettings,
    tab_color: String,
    messages: Vec<String>,
    codes_of_workbook: Vec<ProblemCode>,
}

fn read(workbook_elements: &str, before_rows: &str, after_rows: &str) -> Read {
    let listed = format!(
        "<sheets><sheet name=\"It's, all\" sheetId=\"1\" r:id=\"rId1\"/></sheets>{workbook_elements}"
    );
    let sheet = format!("{before_rows}<sheetData/>{after_rows}");
    read_file(write_workbook(&listed, "", &sheet))
}

fn read_file(file: Vec<u8>) -> Read {
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let of_workbook = workbook.settings();
    let codes_of_workbook = workbook.problems().map(|problem| problem.code).collect();

    let mut reader = workbook.sheet(0).unwrap().unwrap();
    while reader.next_block(&mut Spelled).unwrap().is_some() {}
    Read {
        settings: reader.take_settings(),
        of_workbook,
        tab_color: to_json(&reader.tab_color()),
        messages: reader.problems().iter().map(message).collect(),
        codes_of_workbook,
    }
}

fn message(problem: &Problem) -> String {
    problem.message.clone()
}

const NAMES: &str = "<definedNames>\
    <definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">'It''s, all'!$A$1:$C$9,'It''s, all'!$E:$F</definedName>\
    <definedName name=\"_xlnm.Print_Titles\" localSheetId=\"0\">'It''s, all'!$B:$C,'It''s, all'!$1:$2</definedName>\
    </definedNames>";

const PROTECTION: &str =
    "<workbookProtection lockStructure=\"1\" workbookAlgorithmName=\"SHA-512\" \
    workbookHashValue=\"aGFzaA==\" workbookSaltValue=\"c2FsdA==\" workbookSpinCount=\"100000\"/>";

fn full_sheet() -> Read {
    read(
        &format!("{NAMES}{PROTECTION}"),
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
    )
}

#[test]
fn reads_every_setting_of_a_sheet() {
    let read = full_sheet();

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
    let found = read(PROTECTION, "", "");

    let expected = r#"{"protection":{"locksSheets":true,"password":{"hash":{"algorithm":"SHA-512",
        "salt":"c2FsdA==","hash":"aGFzaA==","roundCount":100000}}}}"#;
    assert_eq!(found.of_workbook, from_json(expected).unwrap());

    for damaged in ["yes", "", " true "] {
        let flag = format!("<workbookProtection lockStructure=\"{damaged}\"/>");
        let own = read(&flag, "", "").of_workbook;
        let locked = own
            .protection
            .is_some_and(|protection| protection.locks_sheets);
        assert!(locked, "{damaged}");
    }

    for weaker in ["", " lockStructure=\"0\"", " lockStructure=\"1\""] {
        let second = format!("<workbookProtection{weaker}/>");
        for both in [
            format!("{PROTECTION}{second}"),
            format!("{second}{PROTECTION}"),
        ] {
            assert_eq!(read(&both, "", "").of_workbook, found.of_workbook, "{both}");
        }
    }

    let password = "<workbookProtection lockStructure=\"1\" workbookPassword=\"none\"/>";
    let codes = read(password, "", "").codes_of_workbook;
    assert!(codes.contains(&ProblemCode::DamagedPassword), "{codes:?}");
}

/// A damaged file can name a column twice.
#[test]
fn of_two_formats_for_a_column_the_later_one_counts_but_unlocks_nothing() {
    let styles = "<cellXfs><xf/><xf><protection locked=\"0\"/></xf>\
        <xf><alignment horizontal=\"center\"/></xf></cellXfs>";
    let locks_of = |cols: &str| {
        let sheet = format!("<cols>{cols}</cols><sheetData/>");
        let read = read_file(write_styled_workbook(ONE_SHEET, "", styles, &sheet));
        let column = read.settings.columns.get(1).cloned().unwrap_or_default();
        let format = column.format.unwrap_or_default();
        (
            format.protection.locked,
            format.alignment.horizontal.is_some(),
        )
    };
    let [plain, open, centered] = [0, 1, 2].map(|style| {
        format!("<col min=\"2\" max=\"2\" width=\"9\" customWidth=\"1\" style=\"{style}\"/>")
    });

    assert_eq!(locks_of(&open).0, Some(false));
    for locked in [&plain, &centered] {
        assert_ne!(locks_of(&format!("{locked}{open}")).0, Some(false));
        assert_ne!(locks_of(&format!("{open}{locked}")).0, Some(false));
    }
    assert!(locks_of(&format!("{plain}{centered}")).1);
    // The format of the last one that locks, whatever comes behind it.
    assert!(locks_of(&format!("{plain}{centered}{open}{open}")).1);
    assert!(!locks_of(&format!("{centered}{plain}{open}")).1);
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
        ("", "", "<sheetProtection sheet=\"1\" password=\"none\"/>", "The password of the protection is damaged"),
    ] {
        let read = read(names, before, after);
        assert_eq!(read.messages.len(), 1, "{expected}");
        assert!(read.messages[0].starts_with(expected), "{:?}", read.messages);
    }
}

const EVERYTHING: &str = r##"{
    "rows":[{"firstIndex":1,"lastIndex":2,"settings":{"height":{"points":30.5,"source":"set"},"groupDepth":2}},
        {"firstIndex":3,"lastIndex":3,"settings":{"height":{"points":18,"source":"fitsText"},"isHidden":true,"hasCollapsedGroup":true}},
        {"firstIndex":6,"lastIndex":8,"settings":{"format":{"font":{"italic":true}}}}],
    "columns":[{"firstIndex":0,"lastIndex":4999,"settings":{"width":11.5}},
        {"firstIndex":5000,"lastIndex":5000,"settings":{"width":9.5,"widthFitsNumbers":true,"groupDepth":7,"format":{"font":{"bold":true}}}},
        {"firstIndex":5001,"lastIndex":16383,"settings":{"isHidden":true,"hasCollapsedGroup":true}}],
    "lineDefaults":{"height":20,"width":12.5,"hidesRows":true,"sumsUpAbove":true,"sumsUpAtTheLeft":true},
    "view":{"layout":"pageBreaks","zoomPercent":85,"isRightToLeft":true,"hidesGridLines":true,
        "gridLineColor":10,"hidesHeadings":true,"hidesZeros":true,"hidesOutlineButtons":true,"showsFormulas":true},
    "frozen":{"rowCount":2,"columnCount":1},
    "filter":{"area":"B2:E9","columns":[{"column":"C","condition":{"top":{"count":3}}},
        {"column":"D","condition":{"fillColor":{"color":"#ff0000"}},"hidesButton":true},
        {"column":"E","hidesButton":true}]},
    "sort":{"area":"B3:E9","keys":[{"column":"D","by":{"value":{"isCaseSensitive":true}},"isDescending":true},
        {"column":"B","by":{"fontColor":{"color":"#00ff00"}}},
        {"column":"B","by":{"value":{"customList":["low","high"],"isCaseSensitive":true}}}]},
    "pageSetup":{"areas":["A1:C9","E:F"],"titleRows":{"firstIndex":0,"lastIndex":1},
        "titleColumns":{"firstIndex":1,"lastIndex":2},"rowBreaks":[30,40],"columnBreaks":[3],"paper":9,
        "orientation":"landscape","size":{"fitPages":{"wide":2}},
        "margins":{"left":0.5,"right":0.25,"top":1,"bottom":1.5,"header":0.3,"footer":0.2},
        "isCenteredHorizontally":true,"isCenteredVertically":true,"printsGridLines":true,
        "printsHeadings":true,"isBlackAndWhite":true,"isDraft":true,"goesRightBeforeDown":true,
        "firstPageNumber":3,"notes":"asShown","errors":"dashes",
        "texts":{"allOrOddPages":{"header":"&P <&& \"a\""},"evenPages":{"footer":"even"},
            "firstPage":{"header":"one"},"keepsItsSize":true,"ignoresPageMargins":true}},
    "protection":{"password":{"hash":{"algorithm":"SHA-512","salt":"c2FsdA==","hash":"aGFzaA==",
        "roundCount":100000}},"allowsFormattingCells":true,"allowsSorting":true,"allowsPivots":true,
        "allowsEditingObjects":true,"refusesSelectingLockedCells":true,"refusesSelectingUnlockedCells":true}}"##;

fn written_and_read(settings: &SheetSettings, of_workbook: &WorkbookSettings) -> Read {
    let sheet = NewSheet {
        name: "It's, all".to_owned(),
        settings: settings.clone(),
        tab_color: from_json("\"#ff0000\"").unwrap(),
        ..NewSheet::default()
    };
    let workbook = NewWorkbook {
        sheets: vec![sheet],
        settings: of_workbook.clone(),
        ..NewWorkbook::default()
    };
    let writer = workbook.write_to(Vec::new()).unwrap();
    let file = writer.start_sheet().unwrap().finish().unwrap().finish();
    read_file(file.unwrap())
}

/// `None` is the usual format of a workbook, and a file always spells it out.
fn with_plain_formats(settings: &SheetSettings) -> SheetSettings {
    let spelled_out = |format: &Option<Box<Style>>| {
        let own = format.as_deref();
        own.map(|style| Box::new(shown(style, &Style::default())))
    };
    let rows = settings.rows.iter().map(|(lines, its)| {
        let shown_settings = RowSettings {
            format: spelled_out(&its.format),
            ..its.clone()
        };
        (lines, shown_settings)
    });

    let columns = settings.columns.iter().map(|(lines, its)| {
        let shown_settings = ColumnSettings {
            format: spelled_out(&its.format),
            ..its.clone()
        };
        (lines, shown_settings)
    });

    SheetSettings {
        rows: LineRuns::new(rows).unwrap(),
        columns: LineRuns::new(columns).unwrap(),
        ..settings.clone()
    }
}

#[test]
fn what_is_written_is_read_again() {
    let everything: SheetSettings = from_json(EVERYTHING).unwrap();
    // A new setting has to come into the text above, or this doesn't compile.
    let SheetSettings {
        rows,
        columns,
        // Only for programs: Excel has no place for them.
        column_names: _,
        line_defaults,
        view,
        frozen,
        filter,
        sort,
        page_setup,
        protection,
    } = &everything;
    assert!(!rows.is_empty() && !columns.is_empty() && protection.is_some());
    assert!(filter.is_some() && sort.is_some());
    let plain = SheetSettings::default();
    assert_ne!(*line_defaults, plain.line_defaults);
    assert_ne!(*view, plain.view);
    assert_ne!(*frozen, plain.frozen);
    assert_ne!(*page_setup, plain.page_setup);

    let other_choices = r#"{"view":{"layout":"pages"},"frozen":{"rowCount":1},
        "sort":{"area":"A2:B9","keys":[{"column":"B","by":{"value":{}}}]},
        "pageSetup":{"titleRows":{"firstIndex":4,"lastIndex":4},"orientation":"portrait",
            "size":{"percent":70},"notes":"atTheEnd","errors":"blank"},
        "protection":{"password":{"legacyHash":26},"allowsEditingScenarios":true}}"#;
    let locked = from_json(r#"{"protection":{"locksSheets":true,"locksWindows":true}}"#).unwrap();
    for (settings, of_workbook) in [
        (everything, locked),
        (
            from_json(other_choices).unwrap(),
            WorkbookSettings::default(),
        ),
        (plain, WorkbookSettings::default()),
    ] {
        let read = written_and_read(&settings, &of_workbook);
        let expected = with_plain_formats(&settings);
        assert_eq!(to_json(&read.settings.columns), to_json(&expected.columns));
        assert_eq!(to_json(&read.settings), to_json(&expected));
        assert_eq!(read.of_workbook, of_workbook);
        assert_eq!(read.tab_color, "\"#ff0000\"");
    }
}

/// Excel finds the area of a sheet's filter under this name.
#[test]
fn a_filter_has_its_sort_inside_and_its_hidden_name() {
    let sheet = NewSheet {
        name: "It's, all".to_owned(),
        settings: from_json(EVERYTHING).unwrap(),
        ..NewSheet::default()
    };
    let workbook = NewWorkbook {
        sheets: vec![sheet],
        ..NewWorkbook::default()
    };
    let writer = workbook.write_to(Vec::new()).unwrap();
    let file = writer.start_sheet().unwrap().finish().unwrap().finish();
    let bytes = file.unwrap();

    let written = part(&bytes, "xl/worksheets/sheet1.xml");
    let filter = inside(&written, "autoFilter");
    assert!(
        filter.contains("<sortState caseSensitive=\"1\" ref=\"B3:E9\">"),
        "{filter}"
    );
    let names = part(&bytes, "xl/workbook.xml");
    let name = "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"0\" hidden=\"1\">\
        'It''s, all'!$B$2:$E$9</definedName>";
    assert!(names.contains(name), "{names}");
}

#[test]
fn a_sheet_has_one_sort_and_says_when_it_cannot_be_read() {
    let sort = |attributes: &str, key: &str| {
        format!("<sortState {attributes}><sortCondition ref=\"{key}\"/></sortState>")
    };
    let filter = |content: &str| format!("<autoFilter ref=\"A1:C9\">{content}</autoFilter>");
    let by_b = sort("ref=\"A2:C9\"", "B2:B9");
    let by_c = sort("ref=\"A2:C9\"", "C2:C9");

    for (written, expected, lost) in [
        (by_b.clone(), Some("B"), 0),
        (filter(&by_b), Some("B"), 0),
        (format!("{}{by_b}", filter("")), Some("B"), 0),
        // The one in the filter counts.
        (format!("{}{by_c}", filter(&by_b)), Some("B"), 1),
        // Excel's own keys may begin above the sorted rows.
        (sort("ref=\"A2:C9\"", "B1:B9"), Some("B"), 0),
        (sort("ref=\"A2:C9\"", "D2:D9"), None, 1),
        (sort("", "B2:B9"), None, 1),
        (sort("ref=\"A2:C9\" columnSort=\"1\"", "A3:C3"), None, 1),
        ("<sortState ref=\"A2:C9\"/>".to_owned(), None, 0),
    ] {
        let found = read("", "", &written);
        let keys = found
            .settings
            .sort
            .iter()
            .flat_map(|own| own.keys().as_slice());
        let columns: Vec<_> = keys.map(|key| to_json(&key.column)).collect();
        let wanted: Vec<_> = expected
            .iter()
            .map(|column| format!("\"{column}\""))
            .collect();
        assert_eq!(columns, wanted, "{written}");
        assert_eq!(
            found.messages.len(),
            lost,
            "{written}: {:?}",
            found.messages
        );
        let has_filter = written.contains("autoFilter");
        assert_eq!(found.settings.filter.is_some(), has_filter, "{written}");
    }
}

/// Without an attribute for it, everybody could take the protection off.
#[test]
fn a_damaged_password_is_written_as_it_was_and_still_locks() {
    for damaged in [
        r#"{"algorithm":"SHA-512","salt":"c2FsdA==","hash":"not base64!","roundCount":"1"}"#,
        r#"{"legacyHash":"+CBE"}"#,
        "{}",
    ] {
        let protection = format!(r#"{{"protection":{{"password":{{"damaged":{damaged}}}"#);
        let sheet: SheetSettings = from_json(&format!("{protection}}}}}")).unwrap();
        let workbook: WorkbookSettings =
            from_json(&format!(r#"{protection},"locksSheets":true}}}}"#)).unwrap();

        let read = written_and_read(&sheet, &workbook);

        assert_eq!(
            to_json(&read.settings.protection),
            to_json(&sheet.protection)
        );
        assert_eq!(read.of_workbook, workbook);
    }
}

#[test]
fn default_settings_leave_no_trace_in_a_file() {
    let file = write_sheet(&plain_sheet(), &[]).unwrap();
    let sheet = part(&file, "xl/worksheets/sheet1.xml");

    assert_eq!(inside(&sheet, "sheetData"), "<sheetData></sheetData>");
    assert_eq!(sheet.matches('<').count(), 5, "{sheet}");
}
