use std::io::Cursor;
use std::path::{Path, PathBuf};

use sheetwrite_base::CellPos;

use crate::{
    Error, ErrorKind, Excess, FileFormula, FormulaText, Input, Limits, PackageFault, PackageReader,
    PackageWriter, Result, Target, Token, WorkbookReader, XmlFault, XmlReader, ZipFault,
};
use sheetwrite_document::Problem;

const HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

const FIXTURES: &str = "packages/xlsx/test/fixtures";
const HOSTILE: [(&str, ErrorKind); 4] = [
    ("corrupt-deflate.xlsx", ErrorKind::Zip(ZipFault::Checksum)),
    ("deep-xml.xlsx", ErrorKind::Xml(XmlFault::Depth)),
    ("doctype.xlsx", ErrorKind::Xml(XmlFault::Doctype)),
    ("traversal.xlsx", ErrorKind::Package(PackageFault::PartName)),
];

type MemoryPackage<'a> = PackageReader<Cursor<&'a [u8]>>;
type Part<'a> = (&'a str, &'a [u8]);

fn folder(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(folder(FIXTURES).join(name)).unwrap()
}

fn open(file: &[u8]) -> Result<MemoryPackage<'_>> {
    PackageReader::open(Cursor::new(file), &Limits::default())
}

fn read_part(file: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut package = open(file)?;
    let mut part = package.part(name)?;
    let mut bytes = Vec::new();
    let mut chunk = [0; 1000];

    loop {
        match part.read(&mut chunk)? {
            0 => return Ok(bytes),
            count => bytes.extend_from_slice(&chunk[..count]),
        }
    }
}

fn read_everything(file: &[u8]) -> Result<usize> {
    let mut package = open(file)?;
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    let mut token_count = 0;

    for name in &names {
        package.relationships(name)?;
        read_part(file, name)?;
        let is_xml = [".xml", ".rels", ".vml"]
            .iter()
            .any(|extension| name.ends_with(extension));
        // Other programs' own data, which is kept as bytes. Power Pivot writes it in UTF-16.
        if !is_xml || name.starts_with("customXml/") {
            continue;
        }

        let mut xml = package.xml(name)?;

        while !matches!(xml.next_token()?, Token::Finish) {
            token_count += 1;
        }
    }

    Ok(token_count)
}

struct ReadSheets {
    block_count: usize,
    problems: Vec<Problem>,
}

fn read_cells(file: &[u8]) -> Result<ReadSheets> {
    struct Dropped;

    impl FormulaText for Dropped {
        fn convert(&mut self, _at: CellPos, _formula: FileFormula<'_>, _text: &mut String) {}
    }

    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    let mut problems: Vec<Problem> = workbook.problems().cloned().collect();
    let mut block_count = 0;
    for index in 0..workbook.sheets().len() {
        let Some(mut sheet) = workbook.sheet(index)? else {
            continue;
        };

        while sheet.next_block(&mut Dropped)?.is_some() {
            block_count += 1;
        }
        problems.extend_from_slice(sheet.problems());
    }

    Ok(ReadSheets {
        block_count,
        problems,
    })
}

fn write_package(parts: &[Part<'_>]) -> Vec<u8> {
    let mut package = PackageWriter::new(Vec::new());
    for (name, bytes) in parts {
        let mut part = package.start_part(name, "application/xml").unwrap();
        part.write(bytes).unwrap();
        package = part.finish().unwrap();
    }

    package.finish().unwrap()
}

/// Spells the tokens of `input` out, one after another.
fn tokens(input: impl Input) -> Result<String> {
    let mut xml = XmlReader::new(input, "part.xml");
    let mut spelled = String::new();

    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                spelled.push_str(&format!("<{}", String::from_utf8_lossy(tag.name())));
                for attribute in tag.attributes() {
                    let name = String::from_utf8_lossy(attribute.name);
                    spelled.push_str(&format!(" {name}={:?}", attribute.value.decode()));
                }

                spelled.push('>');
            }
            Token::End => spelled.push_str("</>"),
            Token::Text(text) => spelled.push_str(&format!("{:?}", text.decode())),
            Token::Finish => return Ok(spelled),
        }
    }
}

/// Writes the workbook again without a change.
fn write_again(file: &[u8]) -> Result<Vec<u8>> {
    let mut workbook = WorkbookReader::open(Cursor::new(file), &Limits::default())?;
    workbook.write_changed(&[], |text, _from, _to| text.to_owned(), Vec::new())
}

#[test]
fn reads_every_workbook_in_the_repository() {
    let mut read_count = 0;
    for path in [FIXTURES, "test/fixtures/excel-checks"].map(folder) {
        for entry in std::fs::read_dir(path).unwrap() {
            let file_path = entry.unwrap().path();
            let name = file_path.file_name().unwrap().to_string_lossy();
            // One part of the second kind holds only spaces, which nobody reads.
            let is_hostile = HOSTILE.iter().any(|(hostile, _error)| *hostile == name)
                || name == "compression-ratio.xlsx";
            if is_hostile || !name.ends_with(".xlsx") {
                continue;
            }

            let file = std::fs::read(&file_path).unwrap();
            let token_count =
                read_everything(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(token_count > 50, "{name}: {token_count} tokens");

            let ReadSheets {
                block_count,
                problems,
            } = read_cells(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
            // Everything in this one is in its data model.
            let has_cells = block_count > 0 || name == "excel-model-currency.xlsx";
            assert!(has_cells, "{name} has cells");
            for content in problems {
                assert!(
                    !content.message.contains("the unknown"),
                    "{name}: {}",
                    content.message
                );
            }

            let written = write_again(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(written == file, "{name} stays byte for byte the same");
            read_count += 1;
        }
    }

    assert!(read_count > 25, "{read_count} workbooks");
}

#[test]
fn refuses_hostile_workbooks() {
    for (name, kind) in HOSTILE {
        let error = read_everything(&fixture(name)).unwrap_err();
        assert_eq!(error.kind(), kind, "{name}");
    }
}

#[test]
fn what_is_written_reads_back() {
    // Larger than every buffer, and it does not compress away.
    let mut state = 1_u32;
    let large: Vec<u8> = std::iter::repeat_with(|| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state.to_be_bytes()[0]
    })
    .take(300_000)
    .collect();

    let targets = [
        Target::Part("xl/a b & co/100%.xml".to_owned()),
        Target::Location("'Sheet \"2\"'!A1".to_owned()),
        Target::External("https://example.com/?a=1&b=2".to_owned()),
    ];

    let mut package = PackageWriter::new(Vec::new());
    package
        .relate("urn:workbook", Target::Part("xl/workbook.xml".to_owned()))
        .unwrap();

    let mut part = package.start_part("xl/workbook.xml", "text/plain").unwrap();
    part.write(&large).unwrap();
    let ids = targets
        .clone()
        .map(|target| part.relate(HYPERLINK, target).unwrap());

    let mut empty = part
        .finish()
        .unwrap()
        .start_part("xl/a b & co/100%.xml", "text/plain")
        .unwrap();
    empty.write(b"").unwrap();
    let file = empty.finish().unwrap().finish().unwrap();

    assert_eq!(read_part(&file, "XL/Workbook.xml").unwrap(), large);
    assert_eq!(read_part(&file, "xl/a b & co/100%.xml").unwrap(), b"");

    let read = open(&file)
        .unwrap()
        .relationships("xl/workbook.xml")
        .unwrap();
    assert_eq!(read.len(), targets.len());

    for ((relationship, target), id) in read.iter().zip(&targets).zip(&ids) {
        assert_eq!(&relationship.target, target);
        assert_eq!(&relationship.id, id);
    }

    // Excel looks for exactly these names.
    for entry in ["[Content_Types].xml", "xl/a%20b%20&%20co/100%25.xml"] {
        let written = file
            .windows(entry.len())
            .any(|bytes| bytes == entry.as_bytes());
        assert!(written, "{entry}");
    }

    let types_part = read_part(&file, "[Content_Types].xml").unwrap();
    let types = tokens(types_part.as_slice()).unwrap();
    assert!(
        types.contains("PartName=\"/xl/a%20b%20&%20co/100%25.xml\""),
        "{types}"
    );
}

/// A cut file is an error, and a changed byte an error or other content, but neither may panic or
/// hang.
#[test]
fn damaged_files_never_panic() {
    let written = write_package(&[("a.xml", b"<a b=\"&lt;\">text<c/></a>")]);
    for file in [fixture("shared-formula.xlsx"), written] {
        for length in 0..file.len() {
            assert!(read_everything(&file[..length]).is_err(), "cut at {length}");
        }

        let mut state = 1_u64;
        let mut damaged = file.clone();

        for _ in 0..4_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let index = usize::try_from(state >> 32).unwrap() % file.len();
            damaged[index] = state.to_be_bytes()[4];
            let _outcome = (read_everything(&damaged), read_cells(&damaged));
            damaged[index] = file[index];
        }
    }
}

#[test]
fn names_what_an_unreadable_file_is() {
    let compound = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1 and the rest of an .xls file";
    let zip_fault = |file: &[u8]| open(file).unwrap_err().kind();
    assert_eq!(
        zip_fault(compound),
        ErrorKind::Package(PackageFault::CompoundFile)
    );
    assert_eq!(
        zip_fault(b"a,b\n1,2\n"),
        ErrorKind::Zip(ZipFault::NotAnArchive)
    );

    assert_eq!(zip_fault(b""), ErrorKind::Zip(ZipFault::NotAnArchive));

    let file = write_package(&[("a.xml", b"<a/>")]);
    let missing = open(&file).unwrap().part("b.xml").unwrap_err();
    assert_eq!(
        missing.kind(),
        ErrorKind::Package(PackageFault::MissingPart)
    );

    assert_eq!(missing.part(), Some("b.xml"));
}

#[test]
fn refuses_a_file_that_expands_too_far() {
    let file = write_package(&[("a.xml", &[b' '; 600_000]), ("b.xml", &[b' '; 400_000])]);
    let open_with = |inflated_bytes_max| {
        PackageReader::open(
            Cursor::new(&file),
            &Limits {
                inflated_bytes_max,
                ..Limits::default()
            },
        )
        .map(|_package| ())
    };

    let ErrorKind::TooLarge(Excess { max, actual }) = open_with(999_999).unwrap_err().kind() else {
        panic!("another reason");
    };
    assert_eq!(max, 999_999);
    assert!(actual > 1_000_000, "{actual} bytes in all parts together");
    assert_eq!(open_with(actual), Ok(()));
}

#[test]
fn writes_no_part_and_no_file_over_a_limit() {
    let write_with = |part_bytes_max, inflated_bytes_max| -> Result<Vec<u8>, Error> {
        let limits = Limits {
            inflated_bytes_max,
            part_bytes_max,
        };
        let mut package = PackageWriter::with_limits(Vec::new(), limits);
        for name in ["a.xml", "b.xml"] {
            let mut part = package.start_part(name, "application/xml")?;
            part.write(&[b' '; 6_000])?;
            part.write(&[b' '; 4_000])?;
            package = part.finish()?;
        }
        package.finish()
    };
    let excess = |error: Error| {
        let ErrorKind::TooLarge(Excess { max, actual }) = error.kind() else {
            panic!("another reason: {error}");
        };
        (max, actual)
    };

    assert_eq!(
        excess(write_with(9_999, 100_000).unwrap_err()),
        (9_999, 10_000)
    );
    assert_eq!(
        excess(write_with(10_000, 15_999).unwrap_err()),
        (15_999, 16_000)
    );
    assert!(write_with(10_000, 100_000).is_ok());
}

#[test]
fn writes_only_part_names_that_open_again() {
    for name in [
        "xl/é.xml",
        "../a.xml",
        "",
        "C:/a.xml",
        "xl/a?b.xml",
        "/xl/a.xml",
        "xl/a.xml/",
    ] {
        let mut package = PackageWriter::new(Vec::new());
        let target = Target::Part(name.to_owned());
        assert!(
            name.contains('é') || package.relate("urn:a", target).is_err(),
            "{name}"
        );

        let refused = package.start_part(name, "text/plain").unwrap_err();
        let unsafe_name = ErrorKind::Package(PackageFault::PartName);
        assert_eq!(refused.kind(), unsafe_name, "{name}");
    }

    let part = PackageWriter::new(Vec::new())
        .start_part("xl/a.xml", "text/plain")
        .unwrap();
    let repeated = part.finish().unwrap().start_part("XL/A.xml", "text/plain");
    assert_eq!(
        repeated.unwrap_err().kind(),
        ErrorKind::Package(PackageFault::PartName)
    );
}

#[test]
fn a_target_cannot_leave_the_package() {
    let parse = |target: &str| {
        let xml = format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             <Relationship Id=\"rId1\" Type=\"urn:a\" Target=\"{target}\"/></Relationships>"
        );

        let file = write_package(&[("xl/_rels/a.xml.rels", xml.as_bytes())]);
        let mut read = open(&file).unwrap().relationships("xl/a.xml")?;
        Ok::<Target, Error>(read.remove(0).target)
    };

    for (target, part) in [
        ("sheets/1.xml", "xl/sheets/1.xml"),
        ("../docProps/./core.xml", "docProps/core.xml"),
        ("/xl/b%20c.xml", "xl/b c.xml"),
    ] {
        assert_eq!(parse(target).unwrap(), Target::Part(part.to_owned()));
    }

    for target in [
        "../../a.xml",
        "%2e%2e/../a.xml",
        "file:///a",
        "a\\b",
        "%zz",
        "",
    ] {
        assert_eq!(
            parse(target).unwrap(),
            Target::Unusable(target.to_owned()),
            "{target}"
        );
    }
}

#[test]
fn refuses_repeated_and_countless_relationships() {
    let read = |entries: String| {
        let xml = format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             {entries}</Relationships>"
        );

        let file = write_package(&[("_rels/.rels", xml.as_bytes())]);
        let mut package = PackageReader::open(Cursor::new(file), &Limits::default()).unwrap();
        package.relationships("").map(|found| found.len())
    };

    let entry = |id: usize| format!("<Relationship Id=\"r{id}\" Type=\"\" Target=\"a\"/>");

    let repeated = read(entry(1) + &entry(1)).unwrap_err();
    assert_eq!(
        repeated.kind(),
        ErrorKind::Package(PackageFault::Relationship)
    );

    // As many links as Excel allows on a sheet are fine.
    assert_eq!(read((0..65_530).map(entry).collect()).unwrap(), 65_530);
    let countless = read((0..131_073).map(entry).collect()).unwrap_err();
    assert_eq!(
        countless.kind(),
        ErrorKind::Package(PackageFault::TooManyRelationships)
    );
}

/// Gives one byte per read, so every token is cut at every place.
struct ByteByByte<'a>(&'a [u8]);

impl Input for ByteByByte<'_> {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        let count = self.0.len().min(target.len()).min(1);
        target[..count].copy_from_slice(&self.0[..count]);
        self.0 = &self.0[count..];
        Ok(count)
    }
}

#[test]
fn xml_reads_as_the_standard_says() {
    let xml =
        "\u{feff}<?xml version=\"1.0\"?>\r\n<!-- <a> --><x:a é='1\t2&#10;' b = \"&#x41;&gt;\" >\
               one\r\ntwo\r&amp;&#13;<![CDATA[<&amp;>]]><b/><c></c ></x:a>\n<!---->";
    let expected = "<x:a é=\"1 2\\n\" b=\"A>\">\"one\\ntwo\\n&\\r\"\"<&amp;>\"<b></><c></></>";
    assert_eq!(tokens(xml.as_bytes()).unwrap(), expected);
    assert_eq!(tokens(ByteByByte(xml.as_bytes())).unwrap(), expected);
}

#[test]
fn a_token_may_cross_the_window() {
    // "é" takes two bytes, and the window has 65,536.
    for length in 32_755..32_775 {
        let text = "é".repeat(length);
        let xml = format!("<a b=\"{text}\">{text}</a>");
        let expected = format!("<a b=\"{text}\">\"{text}\"</>");
        assert!(
            tokens(xml.as_bytes()).unwrap() == expected,
            "{length} letters"
        );
    }
}

type Malformed<'a> = (&'a str, XmlFault, u64);

#[test]
fn malformed_xml_says_what_is_wrong_and_where() {
    let deep = "<a>".repeat(65);
    let cases: [Malformed<'_>; 14] = [
        ("<a><b></a>", XmlFault::Mismatch, 6),
        ("</a>", XmlFault::Mismatch, 0),
        ("<a>", XmlFault::Truncated, 3),
        ("<a b=\"1", XmlFault::Truncated, 0),
        ("<a/><b/>", XmlFault::Syntax, 4),
        ("text<a/>", XmlFault::Syntax, 0),
        ("<a b=1/>", XmlFault::Syntax, 0),
        ("<a b='1'c='2'/>", XmlFault::Syntax, 0),
        ("<a b='1' b='2'/>", XmlFault::Syntax, 0),
        ("<a>&nbsp;</a>", XmlFault::Reference, 3),
        ("<a>&#0;</a>", XmlFault::Reference, 3),
        ("<a b='&'/>", XmlFault::Reference, 0),
        ("<!DOCTYPE a><a/>", XmlFault::Doctype, 0),
        (&deep, XmlFault::Depth, 192),
    ];

    for (xml, fault, offset) in cases {
        let error = tokens(xml.as_bytes()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Xml(fault), "{xml}");
        assert_eq!(error.offset(), Some(offset), "{xml}");
    }

    let latin = tokens(b"<a>\xE9</a>".as_slice()).unwrap_err();
    assert_eq!(latin.kind(), ErrorKind::Xml(XmlFault::Encoding));
}
