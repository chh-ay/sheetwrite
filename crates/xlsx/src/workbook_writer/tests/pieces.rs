//! What another writer adds to a workbook: elements around the cells and whole parts.

use super::{cell, open, part, plain_sheet, write_sheet};
use sheetwrite_document::{from_json, Style};

use crate::package::relationships::{Relationship, Target};
use crate::{
    DeflatedBytes, ExtraPart, NewRelationship, NewSheet, NewWorkbook, SheetPieces, WorkbookPieces,
    WrittenValue,
};

const DRAWING: &str = "xl/drawings/drawing1.xml";

fn drawing() -> NewRelationship {
    NewRelationship {
        name: "drawing".to_owned(),
        kind: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing"
            .to_owned(),
        target: Target::Part(DRAWING.to_owned()),
    }
}

fn sheet_with_drawing() -> NewSheet {
    NewSheet {
        used_area: crate::address::parse_area(b"A1:B2"),
        pieces: SheetPieces {
            properties: "<sheetPr/>".to_owned(),
            before_cells: "<sheetViews/>".to_owned(),
            after_cells: "<drawing r:id=\"\u{1}drawing\u{1}\"/>".to_owned(),
            extensions: "<ext/>".to_owned(),
            relationships: vec![drawing()],
        },
        ..plain_sheet()
    }
}

#[test]
fn pieces_of_a_sheet_stand_in_the_order_of_the_format() {
    let workbook = NewWorkbook {
        sheets: vec![sheet_with_drawing()],
        pieces: WorkbookPieces {
            views: "<bookViews/>".to_owned(),
            names: "<definedName name=\"A\">1</definedName>".to_owned(),
            calculation: " iterate=\"1\"".to_owned(),
            after_calculation: "<pivotCaches/>".to_owned(),
            ..WorkbookPieces::default()
        },
        ..NewWorkbook::default()
    };
    let mut sheet = workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap();
    sheet
        .write_cell(&cell("A1", WrittenValue::Number(1.0)))
        .unwrap();
    let extra = ExtraPart {
        name: DRAWING.to_owned(),
        content_type: "application/vnd.openxmlformats-officedocument.drawing+xml".to_owned(),
        ..ExtraPart::default()
    };
    let workbook = sheet.finish().unwrap();
    let file = workbook
        .add_part(extra, b"<xdr/>")
        .unwrap()
        .finish()
        .unwrap();

    let in_order = |xml: &str, elements: &[&str]| {
        let places: Vec<_> = elements.iter().map(|element| xml.find(element)).collect();
        assert!(places.iter().all(Option::is_some), "{xml}");
        assert!(places.is_sorted(), "{xml}");
    };
    in_order(
        &part(&file, "xl/worksheets/sheet1.xml"),
        &[
            "<sheetPr/>",
            "<dimension ",
            "<sheetViews/>",
            "<sheetData>",
            "<drawing r:id=\"rId",
            "<extLst><ext/>",
        ],
    );
    in_order(
        &part(&file, "xl/workbook.xml"),
        &[
            "<bookViews/>",
            "<sheets>",
            "<definedName ",
            "<calcPr iterate=\"1\"/>",
            "<pivotCaches/>",
        ],
    );
    assert_eq!(part(&file, DRAWING), "<xdr/>");
}

#[test]
fn the_settings_of_the_calculation_are_written_unless_they_are_the_usual_ones() {
    let written = |calculation: &str| {
        let settings = format!(r#"{{"calculation":{calculation}}}"#);
        let workbook = NewWorkbook {
            sheets: vec![plain_sheet()],
            settings: from_json(&settings).unwrap(),
            ..NewWorkbook::default()
        };
        let writer = workbook.write_to(Vec::new()).unwrap();
        let file = writer.start_sheet().unwrap().finish().unwrap().finish();
        part(&file.unwrap(), "xl/workbook.xml")
    };

    let own = written(r#"{"iterates":true,"maxIterations":50,"maxChange":0.5}"#);
    let element = r#"<calcPr iterate="1" iterateCount="50" iterateDelta="0.5"/>"#;
    assert!(own.contains(element), "{own}");
    let usual = written(r#"{"iterates":false,"maxIterations":100,"maxChange":0.001}"#);
    assert!(!usual.contains("calcPr"), "{usual}");
}

/// Cells can name a linked workbook that nothing else does, so its number is known only after them.
#[test]
fn what_stands_beside_the_sheets_can_come_after_them() {
    let workbook = NewWorkbook {
        sheets: vec![plain_sheet()],
        has_macros: true,
        ..NewWorkbook::default()
    };
    let sheet = workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap();
    let mut writer = sheet.finish().unwrap();
    let mut late_format = Style::default();
    late_format.font.bold = Some(true);
    writer.formats().place_of(late_format);
    writer.set_pieces(WorkbookPieces {
        names: "<definedName name=\"Late\">1</definedName>".to_owned(),
        ..WorkbookPieces::default()
    });
    let file = writer.finish().unwrap();

    assert!(part(&file, "xl/styles.xml").contains("<b/>"));
    assert!(part(&file, "xl/workbook.xml").contains("name=\"Late\""));
    let types = part(&file, "[Content_Types].xml");
    assert!(
        types.contains("PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.ms-excel.sheet.macroEnabled.main+xml\""),
        "{types}"
    );
}

/// A part kept from another file has its ids already.
#[test]
fn new_ids_leave_room_for_kept_ones() {
    let kept = |id: &str| Relationship {
        id: id.to_owned(),
        kind: "image".to_owned(),
        target: Target::External("https://example.com/a.png".to_owned()),
    };
    let extra = |kept_relationships| ExtraPart {
        name: DRAWING.to_owned(),
        relationships: vec![NewRelationship {
            target: Target::External("https://example.com/b.png".to_owned()),
            ..drawing()
        }],
        kept_relationships,
        ..ExtraPart::default()
    };
    let write_part = |part| {
        let workbook = NewWorkbook {
            sheets: vec![plain_sheet()],
            ..NewWorkbook::default()
        };
        let sheet = workbook.write_to(Vec::new())?.start_sheet()?;
        let writer = sheet.finish()?;
        writer.add_part(part, b"\x01drawing\x01")?.finish()
    };

    let file = write_part(extra(vec![kept("rId2")])).unwrap();
    assert_eq!(part(&file, DRAWING), "rId3");
    assert!(write_part(extra(vec![kept("rId2"), kept("rId2")])).is_err());
}

/// Such a file is damaged, whatever a program makes of it.
#[test]
fn a_relationship_to_a_missing_part_is_refused() {
    assert!(write_sheet(&sheet_with_drawing(), &[]).is_err());
    let without = NewSheet {
        pieces: SheetPieces::default(),
        ..sheet_with_drawing()
    };
    open(write_sheet(&without, &[]).unwrap());
}

/// Compressing a kept part again would cost time and gain nothing.
#[test]
fn a_kept_part_goes_in_as_it_was_compressed() {
    let text = "kept ".repeat(200);
    let data = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9);
    let bytes = DeflatedBytes {
        data: &data,
        checksum: 0x5EB6_3BBE,
        inflated_bytes: 1000,
    };
    let workbook = NewWorkbook {
        sheets: vec![plain_sheet()],
        ..NewWorkbook::default()
    };
    let sheet = workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap();
    let file = sheet
        .finish()
        .unwrap()
        .copy_part("customXml/item1.xml", "application/xml", vec![], bytes)
        .unwrap()
        .add_part(
            ExtraPart {
                name: DRAWING.to_owned(),
                content_type: "application/xml".to_owned(),
                ..ExtraPart::default()
            },
            b"<xdr/>",
        )
        .unwrap()
        .finish()
        .unwrap();

    assert!(file.windows(data.len()).any(|window| window == data));
    assert_eq!(part(&file, "customXml/item1.xml"), text);
    assert_eq!(part(&file, DRAWING), "<xdr/>");
}
