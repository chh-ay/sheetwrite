use std::io::Cursor;

use sheetwrite_document::{ContentId, Contents, SealedPiece};

use super::read::Below;
use super::{NotSealed, Sealer};
use crate::limits::Limits;
use crate::package::relationships::{Relationship, Target};
use crate::package::{PackageReader, PackageWriter};
use crate::workbook_writer::tests::part;

/// A part with its content type, its bytes and its links.
type Part<'a> = (&'a str, &'a str, &'a str, Vec<Relationship>);

fn link(id: &str, target: Target) -> Relationship {
    Relationship {
        id: id.to_owned(),
        kind: "related".to_owned(),
        target,
    }
}

fn to_part(id: &str, name: &str) -> Relationship {
    link(id, Target::Part(name.to_owned()))
}

fn package_of(parts: Vec<Part<'_>>) -> PackageReader<Cursor<Vec<u8>>> {
    let mut package = PackageWriter::new(Vec::new());
    for (name, content_type, bytes, links) in parts {
        let mut new_part = package.start_part(name, content_type).unwrap();
        for of_part in links {
            new_part.relate_with_id(of_part).unwrap();
        }
        new_part.write(bytes.as_bytes()).unwrap();
        package = new_part.finish().unwrap();
    }

    let file = package.finish().unwrap();
    PackageReader::open(Cursor::new(file), &Limits::default()).unwrap()
}

/// `chart` leads to a style and a drawing, which leads back to it, to an image, to a cell and
/// outside.
fn chart(content: &str) -> PackageReader<Cursor<Vec<u8>>> {
    let shapes = vec![
        to_part("rId1", "xl/charts/chart1.xml"),
        to_part("rId2", "xl/media/image1.png"),
        link("rId3", Target::Location("Sheet2!A1".to_owned())),
        link("rId4", Target::External("https://example.com/".to_owned())),
    ];
    package_of(vec![
        (
            "xl/charts/chart1.xml",
            "chart",
            content,
            vec![to_part("rId7", "xl/drawings/drawing2.xml")],
        ),
        ("xl/drawings/drawing2.xml", "shapes", "<shapes/>", shapes),
        ("xl/media/image1.png", "image/png", "png", Vec::new()),
    ])
}

fn seal(
    mut package: PackageReader<Cursor<Vec<u8>>>,
    contents: &mut Contents,
) -> Result<Below, NotSealed> {
    let of_frame = [to_part("rId5", "xl/charts/chart1.xml")];
    Sealer::default().seal(&mut package, &of_frame, contents)
}

#[test]
fn each_piece_gets_its_own_parts_and_only_images_are_shared() {
    let mut contents = Contents::default();
    let same = || chart("<chart/>");
    let pieces = [same(), same(), chart("<other/>")];
    let sealed = pieces.map(|package| seal(package, &mut contents).unwrap());
    assert_eq!(sealed[0], sealed[1]);

    let mut package = PackageWriter::new(Vec::new());
    let mut names = Vec::new();
    for Below { links, parts } in sealed {
        let piece = SealedPiece {
            content: ContentId::of(b"<frame/>"),
            links,
            parts,
        };
        let (rest, own) = package.write_sealed(&piece, &contents).unwrap();
        package = rest;
        names.extend(own.into_iter().map(|relationship| relationship.target));
    }
    let file = package.finish().unwrap();

    let chart_part = |name: &str| Target::Part(name.to_owned());
    assert_eq!(
        names,
        [
            chart_part("xl/charts/chart1.xml"),
            chart_part("xl/charts/chart1-2.xml"),
            chart_part("xl/charts/chart1-3.xml"),
        ]
    );
    assert_eq!(part(&file, "xl/charts/chart1-3.xml"), "<other/>");

    let mut saved = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
    let shapes = saved.relationships("xl/drawings/drawing2-3.xml").unwrap();
    assert_eq!(
        shapes,
        [
            to_part("rId1", "xl/charts/chart1-3.xml"),
            to_part("rId2", "xl/media/image1.png"),
            link("rId3", Target::Location("Sheet2!A1".to_owned())),
            link("rId4", Target::External("https://example.com/".to_owned())),
        ]
    );
    let shapes_type = saved.content_type("xl/drawings/drawing2-3.xml").unwrap();
    assert_eq!(shapes_type.as_deref(), Some("shapes"));
    assert_eq!(
        saved
            .part_names()
            .filter(|name| name.contains("media"))
            .count(),
        1
    );
}

#[test]
fn what_leads_to_cells_or_nowhere_is_not_kept() {
    let leading_to = |links: Vec<Relationship>| {
        package_of(vec![
            ("xl/charts/chart1.xml", "chart", "<chart/>", links),
            ("xl/worksheets/sheet1.xml", "sheet", "<sheet/>", Vec::new()),
        ])
    };

    let to_sheet = leading_to(vec![to_part("rId1", "xl/worksheets/sheet1.xml")]);
    let refused = seal(to_sheet, &mut Contents::default());
    assert!(
        matches!(refused, Err(NotSealed::LeadsToCells)),
        "{refused:?}"
    );

    let mut without_chart = package_of(Vec::new());
    let nowhere = [to_part("rId1", "xl/charts/chart1.xml")];
    let mut contents = Contents::default();
    let missing = Sealer::default().seal(&mut without_chart, &nowhere, &mut contents);
    assert!(matches!(missing, Err(NotSealed::Damaged)), "{missing:?}");
}
