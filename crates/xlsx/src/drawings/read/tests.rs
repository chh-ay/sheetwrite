//! `excel-drawings.xlsx` was made in Excel: three shapes, two of them with a formula, a list box, a
//! chart, a picture and a connector. So was `excel-diagram.xlsx`: a diagram, a group, two shapes
//! with a connector tied to both, a picture with a link, and one that is cropped and turned.

use std::collections::BTreeSet;
use std::io::Cursor;

use sheetwrite_base::Axis;
use sheetwrite_document::{
    Anchor, ContentId, Contents, FileProblems, Images, KeptFrame, NewIds, OnDemandObject, Picture,
    ProblemCode, SheetId,
};

use super::LinePlaces;
use crate::drawings::DrawingTarget;
use crate::drawn_objects::DrawnObjects;
use crate::package::relationships::Target;
use crate::tests::fixture;
use crate::workbook_writer::tests::{part, plain_sheet};
use crate::{Limits, NewSheet, NewWorkbook, PackageReader, WorkbookReader};

/// The sheet `Own` with the drawing comes after `It's data`.
const SHEET: usize = 1;

struct UsualLines;

impl LinePlaces for UsualLines {
    fn start_of(&self, axis: Axis, line: u32) -> u64 {
        let length = match axis {
            Axis::Row => 180_975,
            Axis::Column => 647_700,
        };
        length * u64::from(line)
    }
}

#[derive(Default)]
struct Opened {
    objects: Vec<OnDemandObject>,
    images: Images,
    contents: Contents,
    problems: FileProblems,
}

fn open(file: Vec<u8>) -> Opened {
    open_sheet(file, SHEET)
}

fn open_sheet(file: Vec<u8>, sheet: usize) -> Opened {
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut opened = Opened::default();
    let mut target = DrawingTarget {
        sheet_ids: &["data", "own"].map(|id| SheetId::new(id).unwrap()),
        lines: &UsualLines,
        new_ids: &NewIds::new(1),
        images: &mut opened.images,
        contents: &mut opened.contents,
    };
    opened.objects = workbook
        .drawn_objects(sheet, &mut target, &mut opened.problems)
        .unwrap();
    opened
}

/// Without the frames that are only kept.
fn pictures(objects: &[OnDemandObject]) -> Vec<Picture> {
    let mut found = Vec::new();
    for object in objects {
        if let OnDemandObject::Picture(picture) = object {
            found.push(Picture::clone(picture));
        }
    }
    found
}

fn kept_frames(objects: &[OnDemandObject]) -> Vec<KeptFrame> {
    let mut found = Vec::new();
    for object in objects {
        if let OnDemandObject::KeptFrame(kept) = object {
            found.push(KeptFrame::clone(kept));
        }
    }
    found
}

/// What a save of `excel-drawings.xlsx` reports: the list box, of which only a shape stays.
const LIST_BOX: &[Reported] = &[(ProblemCode::DrawingNotSaved, None)];

/// With how often, if it is more than once.
type Reported = (ProblemCode, Option<u32>);

fn save(opened: &Opened, pictures: Vec<Picture>, lost: &[Reported]) -> Vec<u8> {
    let drawn = DrawnObjects {
        pictures,
        kept_frames: kept_frames(&opened.objects),
    };
    let named = |name: &str, drawn| NewSheet {
        name: name.to_owned(),
        drawn,
        ..plain_sheet()
    };
    let workbook = NewWorkbook {
        sheets: vec![
            named("It's data", DrawnObjects::default()),
            named("Own", drawn),
        ],
        images: opened.images.clone(),
        contents: opened.contents.clone(),
        ..NewWorkbook::default()
    };

    let mut writer = workbook.write_to(Vec::new()).unwrap();
    for _ in 0..2 {
        writer = writer.start_sheet().unwrap().finish().unwrap();
    }
    let problems = writer.problems();
    let reported: Vec<_> = problems
        .map(|problem| (problem.code, problem.count))
        .collect();
    assert_eq!(reported, lost);
    writer.finish().unwrap()
}

#[test]
fn a_drawing_from_excel_is_read_whole() {
    let opened = open(fixture("excel-drawings.xlsx"));
    assert_eq!(opened.problems.as_slice(), []);

    let named: Vec<Vec<&str>> = kept_frames(&opened.objects)
        .iter()
        .map(|kept| {
            assert!(!kept.frame.may_name_any_sheet);
            let sheets = kept.frame.named_sheets.as_slice().iter();
            sheets
                .map(|id| if id.as_str() == "own" { "own" } else { "data" })
                .collect()
        })
        .collect();
    // Linked to a cell of its own sheet and of another one, plain, list box, chart, connector.
    let expected: [&[&str]; 6] = [&["own"], &["data"], &[], &[], &["data"], &[]];
    assert_eq!(named, expected);

    let [picture] = &*pictures(&opened.objects) else {
        panic!("there is one picture");
    };
    assert_eq!(picture.name.as_ref().unwrap().as_str(), "Picture");
    assert!(picture.unchanged_frame().is_some());
    // The file also states this size, inside the picture.
    let Anchor::Cell(at_cell) = &picture.anchor else {
        panic!("{:?}", picture.anchor);
    };
    let size = [&at_cell.size.width, &at_cell.size.height].map(|side| side.get());
    assert_eq!(size, [508_000, 508_000]);
}

#[test]
fn what_was_read_from_excel_is_saved_and_read_again() {
    let first = open(fixture("excel-drawings.xlsx"));
    let file = save(&first, pictures(&first.objects), LIST_BOX);
    let second = open(file.clone());

    let places = |opened: &Opened| -> Vec<_> {
        let frames = kept_frames(&opened.objects).into_iter();
        frames
            .map(|kept| (kept.anchor, kept.layer, kept.frame.named_sheets))
            .collect()
    };
    assert_eq!(places(&first), places(&second));
    assert_eq!(first.images, second.images);

    // Everything below the chart is there, byte for byte.
    let before = fixture("excel-drawings.xlsx");
    for name in [
        "xl/charts/chart1.xml",
        "xl/charts/style1.xml",
        "xl/charts/colors1.xml",
    ] {
        assert_eq!(part(&before, name), part(&file, name), "{name}");
    }

    let xml = part(&file, "xl/drawings/drawing1.xml");
    // The names of the shapes, their numbers, and the choice that Excel put around the list box.
    for text in [
        "'It''s data'!$A$2",
        "id=\"1025\"",
        "Requires=\"a14\"",
        "macro=\"\"",
    ] {
        assert!(xml.contains(text), "{text} in {xml}");
    }
    let mut package = PackageReader::open(Cursor::new(&file), &Limits::default()).unwrap();
    let related = package.relationships("xl/drawings/drawing1.xml").unwrap();
    assert_eq!(related.len(), 2, "a chart and an image: {related:?}");
}

/// Content type and bytes of everything that the drawing leads to, without the names, which a save
/// may change.
fn parts_below(file: &[u8]) -> Vec<String> {
    let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let mut unread = vec!["xl/drawings/drawing1.xml".to_owned()];
    let mut reached = BTreeSet::new();
    while let Some(owner) = unread.pop() {
        let links = package.relationships(&owner).unwrap().into_iter();
        let targets = links.filter_map(|link| match link.target {
            Target::Part(name) => Some(name),
            Target::Location(_) | Target::External(_) | Target::Unusable(_) => None,
        });
        unread.extend(targets.filter(|name| reached.insert(name.clone())));
    }

    let mut parts: Vec<_> = reached
        .iter()
        .map(|name| {
            let bytes = package.shared_bytes(name).unwrap();
            let content_type = package.content_type(name).unwrap().unwrap();
            format!("{content_type} {}", ContentId::of(&bytes).to_text())
        })
        .collect();
    parts.sort();
    parts
}

/// A frame that stands alone declares the prefixes that its drawing declared before.
fn without_declarations(xml: &[u8]) -> String {
    let text = std::str::from_utf8(xml).unwrap();
    let (first, declared) = text.split_once(" xmlns:").unwrap();
    let rest = declared
        .split(" xmlns:")
        .map(|piece| piece.splitn(3, '"').nth(2).unwrap());
    std::iter::once(first).chain(rest).collect()
}

#[test]
fn every_drawing_in_the_repository_is_saved_with_all_its_parts() {
    for name in [
        "excel-diagram.xlsx",
        "excel-drawings.xlsx",
        "excel-pivot-chart-colors-1-start.xlsx",
        "excel-pivot-chart-colors-2-b-hidden.xlsx",
        "excel-pivot-chart-combo-1-start.xlsx",
        "excel-pivot-chart-values-1-start.xlsx",
        "preserve-WithChart.xlsx",
        "preserve-picture.xlsx",
    ] {
        let before = fixture(name);
        let reader = WorkbookReader::open(Cursor::new(&before), &Limits::default()).unwrap();
        let sheet_count = reader.sheets().len();
        let first = (0..sheet_count)
            .map(|sheet| open_sheet(before.clone(), sheet))
            .find(|opened| !opened.objects.is_empty())
            .unwrap_or_else(|| panic!("{name} has a drawing"));
        assert_eq!(first.problems.as_slice(), [], "{name}");

        let has_list_box = name == "excel-drawings.xlsx";
        let lost = if has_list_box { LIST_BOX } else { &[] };
        let file = save(&first, pictures(&first.objects), lost);

        assert_eq!(parts_below(&before), parts_below(&file), "{name}");
        let second = open(file);
        let places = |opened: &Opened| -> Vec<_> {
            let kept = kept_frames(&opened.objects).into_iter();
            let shown = pictures(&opened.objects).into_iter();
            let xml_of = |frame: &KeptFrame| {
                let xml = opened.contents.get(frame.frame.piece.content).unwrap();
                without_declarations(xml)
            };
            kept.map(|frame| (xml_of(&frame), frame.anchor, frame.layer))
                .chain(shown.map(|picture| (String::new(), picture.anchor, picture.layer)))
                .collect()
        };
        assert_eq!(places(&first), places(&second), "{name}");
    }
}

#[test]
fn a_diagram_from_excel_keeps_its_parts_and_its_links() {
    let before = fixture("excel-diagram.xlsx");
    let first = open_sheet(before.clone(), 0);
    assert_eq!(first.problems.as_slice(), []);
    assert_eq!(first.objects.len(), 7);

    let file = save(&first, pictures(&first.objects), &[]);
    let second = open(file.clone());
    assert_eq!(second.problems.as_slice(), []);
    assert_eq!(second.objects.len(), 7);

    let diagram_links = |of_file: &[u8]| -> Vec<_> {
        let mut package = PackageReader::open(Cursor::new(of_file), &Limits::default()).unwrap();
        let links = package.relationships("xl/drawings/drawing1.xml").unwrap();
        let mut found: Vec<_> = links
            .into_iter()
            .filter(|link| link.kind.contains("/diagram"))
            .map(|link| (link.id, link.target))
            .collect();
        found.sort_by(|(one, _), (other, _)| one.cmp(other));
        found
    };
    // `data1.xml` names the link of the drawn copy by its id.
    let links = diagram_links(&before);
    assert_eq!(links.len(), 5, "{links:?}");
    assert_eq!(links, diagram_links(&file));
    for name in ["data", "layout", "quickStyle", "colors", "drawing"] {
        let diagram_part = format!("xl/diagrams/{name}1.xml");
        assert_eq!(part(&before, &diagram_part), part(&file, &diagram_part));
    }

    let xml = part(&file, "xl/drawings/drawing1.xml");
    for text in [
        "name=\"Group rectangle\"",
        "<a:stCxn id=\"7\" idx=\"3\"/>",
        "<a:endCxn id=\"8\" idx=\"1\"/>",
        "l=\"22219\"",
        "rot=\"1800000\"",
    ] {
        assert!(xml.contains(text), "{text} in {xml}");
    }
}

/// Excel shows nothing where they were.
#[test]
fn each_form_control_is_reported_at_saving() {
    let first = open_sheet(fixture("excel-form-controls.xlsx"), 0);
    // A list box, a check box and a button.
    assert_eq!(kept_frames(&first.objects).len(), 3);

    save(
        &first,
        Vec::new(),
        &[(ProblemCode::DrawingNotSaved, Some(3))],
    );
}

#[test]
fn a_changed_picture_that_loses_its_link_is_reported() {
    let first = open_sheet(fixture("excel-diagram.xlsx"), 0);
    let shown = pictures(&first.objects);
    assert_eq!(shown.len(), 1, "the one with a link: {shown:?}");

    let renamed = shown.into_iter().map(|picture| Picture {
        name: None,
        ..picture
    });
    save(
        &first,
        renamed.collect(),
        &[(ProblemCode::OriginalNotKept, None)],
    );
}

#[test]
fn a_changed_picture_is_written_anew_and_the_rest_stays() {
    let first = open(fixture("excel-drawings.xlsx"));
    let renamed = pictures(&first.objects).into_iter().map(|picture| Picture {
        name: None,
        ..picture
    });
    let file = save(&first, renamed.collect(), LIST_BOX);

    let second = open(file);
    let names: Vec<_> = pictures(&second.objects)
        .into_iter()
        .map(|picture| picture.name.unwrap())
        .collect();
    // 1025 is the list box's number, and the others are taken as well.
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].as_str(), "Picture 6");
    assert_eq!(kept_frames(&second.objects).len(), 6);
}
