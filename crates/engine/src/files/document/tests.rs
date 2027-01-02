use std::io::Cursor;

use sheetwrite_document::{BlockParts, BlockSize, CellBlockBuilder, CellOffset, CellSource};
use sheetwrite_zip::ArchiveWriter;

use super::*;

const HEAD: &str = r#"{"version":1,"sheets":[{"sheetId":"s1","name":"Orders","cells":["A1","A3"]},{"sheetId":"s2","name":"Rates","cells":["B2"]}],"objectPieces":1,"optional":["sheetwrite/undo"]}"#;
const NOTES: &str =
    r#"[{"sheetId":"s2","object":{"type":"note","object":{"id":"n1","cell":"B2","text":"Paid"}}}]"#;

const OPTIONS: ReadOptions = ReadOptions {
    limits: Limits::NONE,
    cells_max: 100,
    on_demand_code: OnDemandCode::Loaded,
};

type Entries = Vec<(String, Vec<u8>)>;

/// Two rows with this number in their last cell.
fn cells(number: f64) -> Vec<u8> {
    let size = BlockSize::new(2, 1).unwrap();
    let mut builder = CellBlockBuilder::new(size, BlockParts::Content).unwrap();
    let last = CellOffset { row: 1, column: 0 };
    builder
        .set_content(last, CellSource::Number(number))
        .unwrap();
    builder.finish().to_bytes()
}

/// The head comes last, as a writer leaves it that learns its blocks on the way.
fn entries() -> Entries {
    let of_cells = |sheet, block| EntryName::Cells { sheet, block }.to_text();
    vec![
        (of_cells(0, 1), cells(2.0)),
        (of_cells(1, 0), cells(3.0)),
        (of_cells(0, 0), cells(1.0)),
        (EntryName::Objects(0).to_text(), NOTES.into()),
        ("sheetwrite/undo".to_owned(), b"of a later version".to_vec()),
        (EntryName::Head.to_text(), HEAD.into()),
    ]
}

fn zipped(from: &Entries) -> Vec<u8> {
    let mut writer = ArchiveWriter::new(Vec::new(), Limits::NONE);
    for (name, bytes) in from {
        let mut entry = writer.start(name.clone()).unwrap();
        entry.write(bytes).unwrap();
        writer = entry.finish().unwrap();
    }
    writer.finish().unwrap()
}

fn read_file(file: &[u8], options: ReadOptions) -> Result<ReadDocument, Box<Problem>> {
    let mut reader = DocumentReader::open(Cursor::new(file), options)?;
    while reader.read_next()? {}
    reader.finish()
}

fn read(from: &Entries) -> Result<ReadDocument, Box<Problem>> {
    read_file(&zipped(from), OPTIONS)
}

#[test]
fn a_file_gives_its_head_its_objects_and_the_cells_of_each_sheet() {
    let ReadDocument { head, cells } = read(&entries()).unwrap();

    let blocks: Vec<_> = cells
        .iter()
        .map(|sheet| (sheet.sheet_id.as_str(), sheet.blocks.len()))
        .collect();
    assert_eq!(blocks, [("s1", 2), ("s2", 1)]);
    let notes = head.sheets.0.iter().map(|sheet| sheet.objects.0.len());
    assert_eq!(notes.collect::<Vec<_>>(), [0, 1]);
}

#[test]
fn what_a_file_lacks_or_has_too_much_is_named() {
    let without = |name: EntryName| {
        let mut left = entries();
        left.retain(|(own, _)| *own != name.to_text());
        left
    };
    let with = |name: &str, bytes: &[u8]| {
        let mut more = entries();
        more.push((name.to_owned(), bytes.to_vec()));
        more
    };
    let replaced = |name: EntryName, bytes: &[u8]| {
        let mut changed = without(name);
        changed.push((name.to_text(), bytes.to_vec()));
        changed
    };
    let first_cells = EntryName::Cells { sheet: 0, block: 0 };
    let cases = [
        (
            without(EntryName::Head),
            ProblemCode::NotAWorkbook,
            "This file holds no Sheetwrite document.",
        ),
        (
            without(first_cells),
            ProblemCode::InvalidDocument,
            "The cells from Orders!A1 on are missing.",
        ),
        (
            without(EntryName::Objects(0)),
            ProblemCode::InvalidDocument,
            "The entry \"sheetwrite/objects/0\" of the file is missing.",
        ),
        (
            with("sheetwrite/cells/0/2", &cells(1.0)),
            ProblemCode::InvalidDocument,
            "The file has an entry \"sheetwrite/cells/0/2\" that its head doesn't list.",
        ),
        (
            with("sheetwrite/objects/1", b"[]"),
            ProblemCode::InvalidDocument,
            "The file has an entry \"sheetwrite/objects/1\" that its head doesn't list.",
        ),
        (
            with("sheetwrite/locks", b""),
            ProblemCode::NewerDocument,
            "The file has an entry \"sheetwrite/locks\" that isn't known here.",
        ),
        (
            with("sheetwrite/cells/0/00", &cells(1.0)),
            ProblemCode::NewerDocument,
            "The file has an entry \"sheetwrite/cells/0/00\" that isn't known here.",
        ),
        (
            replaced(EntryName::Head, b"\xff\xfe"),
            ProblemCode::InvalidDocument,
            "The entry \"sheetwrite/head.json\" of the file isn't text in UTF-8.",
        ),
        (
            replaced(first_cells, b"no block"),
            ProblemCode::InvalidDocument,
            "The block of cells at Orders!A1 isn't a packed block of cells.",
        ),
    ];

    for (file, code, message) in cases {
        let refused = read(&file).unwrap_err();
        assert_eq!((refused.code, refused.message.as_str()), (code, message));
    }
}

/// A page can stop between two entries, and half a file is no document.
#[test]
fn each_call_reads_one_entry() {
    let file = zipped(&entries());
    for read_count in 0..=entries().len() {
        let mut reader = DocumentReader::open(Cursor::new(&file), OPTIONS).unwrap();
        for number in 1..=read_count {
            let has_more = reader.read_next().unwrap();
            assert_eq!(has_more, number < entries().len());
        }
        // Behind the last list of objects, only the entries without content are left.
        assert_eq!(reader.finish().is_ok(), read_count >= 4, "{read_count}");
    }
}

/// Cut anywhere, it is refused and never opens with a part of its cells.
#[test]
fn a_damaged_file_never_opens_in_part() {
    let file = zipped(&entries());
    for length in 0..file.len() {
        let cut = &file[..length];
        assert!(read_file(cut, OPTIONS).is_err(), "cut at {length}");
        // The first bytes alone could be anything.
        let kind = file_kind(Cursor::new(cut), &Limits::NONE);
        assert_eq!(kind.is_err(), length >= 4, "cut at {length}");
    }

    let small = ReadOptions {
        limits: Limits {
            part_bytes_max: 50,
            ..Limits::NONE
        },
        ..OPTIONS
    };
    let refused = read_file(&file, small).unwrap_err();
    assert_eq!(refused.code, ProblemCode::FileTooLarge);
}

#[test]
fn the_names_in_an_archive_say_what_a_file_is() {
    let kind = |names: &[&str]| {
        let file: Entries = names
            .iter()
            .map(|&name| (name.to_owned(), vec![]))
            .collect();
        file_kind(Cursor::new(zipped(&file)), &Limits::NONE).unwrap()
    };
    let (head, excel) = ("sheetwrite/head.json", "[Content_Types].xml");

    assert_eq!(kind(&[head]), FileKind::Document);
    assert_eq!(kind(&[excel, "xl/workbook.xml"]), FileKind::Xlsx);
    assert_eq!(kind(&[excel, head]), FileKind::Document);
    assert_eq!(kind(&["a.txt"]), FileKind::Unknown);
    let csv = file_kind(Cursor::new(b"a,b\n1,2\n"), &Limits::NONE);
    assert_eq!(csv, Ok(FileKind::Unknown));
}
