use std::rc::Rc;

use sheetwrite_document::{
    from_json, ContentId, ImageFormat, KeptFrame, NewImage, Picture, ProblemCode,
};

use crate::drawn_objects::DrawnObjects;
use crate::package::relationships::Target;
use crate::workbook_writer::tests::{part, plain_sheet};
use crate::{Limits, NewSheet, NewWorkbook, PackageReader};

const DRAWING: &str = "xl/drawings/drawing1.xml";
/// The header of a PNG of 2 by 3 pixels.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x03";
const ANCHOR: &str = r#""anchor":{"cell":{"corner":{"cell":"B5","xOffsetInEmu":0,"yOffsetInEmu":0},"size":{"widthInEmu":9525,"heightInEmu":9525}}}"#;

fn shape(number: u32) -> String {
    format!(
        "<xdr:sp xmlns:xdr=\"x\" \
         xmlns:q=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
         <xdr:cNvPr id=\"{number}\"/><q:blip q:embed=\"rId1\"/></xdr:sp>"
    )
}

fn connector(end: u32) -> String {
    format!("<xdr:cxnSp xmlns:xdr=\"x\"><xdr:cNvPr id=\"9\"/><a:endCxn id=\"{end}\"/></xdr:cxnSp>")
}

fn picture(id: &str, layer: i32) -> Picture {
    let image_id = ContentId::of(PNG).to_text();
    from_json(&format!(
        r#"{{"id":"{id}","imageId":"{image_id}",{ANCHOR},"layer":{layer},"altText":"a \"b\"","unlocked":true}}"#
    ))
    .unwrap()
}

#[derive(Clone, Copy)]
struct LinkedPart<'a> {
    kind: &'a str,
    name: &'a str,
    content_type: &'a str,
    bytes: &'a [u8],
}

fn kept(id: &str, layer: i32, xml: &str, image: Option<&[u8]>) -> KeptFrame {
    let linked = image.map(|bytes| LinkedPart {
        kind: "image",
        name: "xl/media/image1.png",
        content_type: "image/png",
        bytes,
    });
    kept_with_part(id, layer, xml, linked)
}

/// `part` is what its link `rId1` leads to.
fn kept_with_part(id: &str, layer: i32, xml: &str, part: Option<LinkedPart<'_>>) -> KeptFrame {
    let content = ContentId::of(xml.as_bytes()).to_text();
    let (link, linked) = part.map_or_else(Default::default, |own| {
        let LinkedPart { kind, name, content_type, bytes } = own;
        let part_id = ContentId::of(bytes).to_text();
        (
            format!(r#"{{"id":"rId1","kind":"{kind}","target":{{"part":"{name}"}}}}"#),
            format!(r#"{{"name":"{name}","contentType":"{content_type}","content":"{part_id}","links":[]}}"#),
        )
    });
    from_json(&format!(
        r#"{{"id":"{id}",{ANCHOR},"layer":{layer},"frame":{{"piece":{{"content":"{content}","links":[{link}],"parts":[{linked}]}},"namedSheets":[]}}}}"#
    ))
    .unwrap()
}

struct Saved {
    file: Vec<u8>,
    problems: Vec<ProblemCode>,
}

fn save(drawn: DrawnObjects, held: &[&[u8]]) -> Saved {
    let mut workbook = NewWorkbook {
        sheets: vec![NewSheet {
            drawn,
            ..plain_sheet()
        }],
        ..NewWorkbook::default()
    };
    let image = NewImage {
        format: ImageFormat::Png,
        width_in_pixels: 2,
        height_in_pixels: 3,
        bytes: Rc::from(PNG),
        png_for_excel: None,
    };
    let NewWorkbook {
        images, contents, ..
    } = &mut workbook;
    images.add(contents, ContentId::of(PNG), image).unwrap();
    for bytes in held {
        contents.add(Rc::from(*bytes)).unwrap();
    }

    let sheet = workbook
        .write_to(Vec::new())
        .unwrap()
        .start_sheet()
        .unwrap();
    let writer = sheet.finish().unwrap();
    let problems = writer.problems().map(|problem| problem.code).collect();
    Saved {
        file: writer.finish().unwrap(),
        problems,
    }
}

fn places<const N: usize>(xml: &str, wanted: [&str; N]) -> [usize; N] {
    wanted.map(|text| xml.find(text).unwrap_or_else(|| panic!("{text} in {xml}")))
}

#[test]
fn frames_lie_in_the_order_of_their_layers_and_new_ones_get_free_numbers() {
    let below = shape(2);
    let drawn = DrawnObjects {
        pictures: vec![picture("p2", 1), picture("p1", 1)],
        kept_frames: vec![kept("k1", 5, &below, Some(PNG))],
    };
    let Saved { file, problems } = save(drawn, &[below.as_bytes()]);

    let xml = part(&file, DRAWING);
    // 2 is the shape's own number, so the pictures get 3 and 4.
    let order = places(&xml, ["Picture 3", "Picture 4", "<xdr:sp "]);
    assert!(order.is_sorted(), "{xml}");
    assert!(xml.contains("descr=\"a &quot;b&quot;\""), "{xml}");
    assert_eq!(xml.matches("fLocksWithSheet=\"0\"").count(), 2, "{xml}");
    assert_eq!(problems, []);

    // Three frames show the image, and the file has it once.
    let package = PackageReader::open(std::io::Cursor::new(&file), &Limits::default()).unwrap();
    let images = package.part_names().filter(|name| name.contains("media"));
    assert_eq!(images.count(), 1);
}

#[test]
fn kept_frames_with_the_same_ids_stay_apart() {
    const OTHER_IMAGE: &[u8] = b"other image";

    let same = shape(2);
    let drawn = DrawnObjects {
        pictures: Vec::new(),
        kept_frames: vec![
            kept("k1", 0, &same, Some(PNG)),
            // A copy on the same sheet, and a shape that was cut from another one.
            kept("k2", 1, &same, Some(PNG)),
            kept("k3", 2, &same, Some(OTHER_IMAGE)),
        ],
    };
    let Saved { file, .. } = save(drawn, &[same.as_bytes(), OTHER_IMAGE]);

    let xml = part(&file, DRAWING);
    for number in ["id=\"2\"", "id=\"3\"", "id=\"4\""] {
        assert_eq!(xml.matches(number).count(), 1, "{number} in {xml}");
    }
    assert_eq!(xml.matches("q:embed=\"rId1\"").count(), 2, "{xml}");

    let mut package = PackageReader::open(std::io::Cursor::new(&file), &Limits::default()).unwrap();
    let links = package.relationships(DRAWING).unwrap();
    assert_eq!(links.len(), 2, "{links:?}");
    let new_link = links.iter().find(|link| link.id != "rId1").unwrap();
    assert!(
        xml.contains(&format!("q:embed=\"{}\"", new_link.id)),
        "{xml}"
    );
}

/// Excel throws the whole drawing away when two frames lead to the same chart part.
#[test]
fn copies_of_a_chart_have_their_own_parts_and_a_diagram_keeps_its_links() {
    let same = shape(2);
    let chart = LinkedPart {
        kind: "related/chart",
        name: "xl/charts/chart1.xml",
        content_type: "chart",
        bytes: b"<chart/>",
    };
    let diagram = LinkedPart {
        kind: "related/diagramData",
        name: "xl/diagrams/data1.xml",
        content_type: "diagram",
        bytes: b"<diagram/>",
    };
    let drawn = DrawnObjects {
        pictures: Vec::new(),
        kept_frames: vec![
            kept_with_part("k1", 0, &same, Some(chart)),
            kept_with_part("k2", 1, &same, Some(chart)),
            kept_with_part("k3", 2, &same, Some(diagram)),
            kept_with_part("k4", 3, &same, Some(diagram)),
        ],
    };

    let Saved { file, problems } = save(drawn, &[same.as_bytes(), chart.bytes, diagram.bytes]);

    // The copy of the diagram.
    assert_eq!(problems, [ProblemCode::DrawingNotSaved]);
    let mut package = PackageReader::open(std::io::Cursor::new(&file), &Limits::default()).unwrap();
    let links = package.relationships(DRAWING).unwrap();
    let id_of = |name: &str| {
        let target = Target::Part(name.to_owned());
        let link = links.iter().find(|link| link.target == target);
        link.unwrap_or_else(|| panic!("{name} in {links:?}"))
            .id
            .as_str()
    };
    let charts = ["xl/charts/chart1.xml", "xl/charts/chart1-1.xml"].map(id_of);
    assert_eq!(id_of("xl/diagrams/data1.xml"), "rId1");
    assert_ne!(charts[0], charts[1]);
    assert!(!charts.contains(&"rId1"), "{charts:?}");
    assert_eq!(links.len(), 3, "{links:?}");
}

/// Recorded in Excel 16.0 build 20625.
#[test]
fn a_copied_line_joins_only_a_shape_that_was_copied_with_it() {
    let numbers = |xml: &str, before: &str| -> Vec<String> {
        let after = xml.split(before).skip(1);
        after
            .map(|rest| rest.split('"').next().unwrap().to_owned())
            .collect()
    };
    let same = shape(2);
    let line = connector(2);

    // The lines lie below, the shapes above them.
    for (has_copied_shape, joined_frames) in [(true, vec![2, 3]), (false, vec![2])] {
        let mut kept_frames = vec![
            kept("k1", 0, &line, None),
            kept("k2", 1, &line, None),
            kept("k3", 2, &same, Some(PNG)),
        ];
        if has_copied_shape {
            kept_frames.push(kept("k4", 3, &same, Some(PNG)));
        }
        let drawn = DrawnObjects {
            pictures: Vec::new(),
            kept_frames,
        };

        let Saved { file, problems } = save(drawn, &[same.as_bytes(), line.as_bytes()]);

        assert_eq!(problems, []);
        let xml = part(&file, DRAWING);
        // In the order of the layers.
        let own = numbers(&xml, "<xdr:cNvPr id=\"");
        let expected = joined_frames
            .into_iter()
            .map(|place: usize| own[place].clone());
        assert!(
            numbers(&xml, "<a:endCxn id=\"").into_iter().eq(expected),
            "{xml}"
        );
    }
}

#[test]
fn a_connector_that_loses_an_end_is_reported() {
    let same = shape(2);
    for (end, expected) in [(2, vec![]), (7, vec![ProblemCode::ConnectorEnd])] {
        let line = connector(end);
        let drawn = DrawnObjects {
            pictures: vec![picture("p1", 3)],
            kept_frames: vec![kept("k1", 0, &same, Some(PNG)), kept("k2", 1, &line, None)],
        };

        let Saved { file, problems } = save(drawn, &[same.as_bytes(), line.as_bytes()]);

        assert_eq!(problems, expected, "{end}");
        // The picture doesn't take the number, or the line would join it.
        assert!(!part(&file, DRAWING).contains("\"Picture 7\""));
    }
}
