use std::io::Cursor;

use sheetwrite_document::PackedValue;

use super::lz77::decompress;
use super::segments::Segment;
use super::*;
use crate::zip::reader::Archive;
use crate::{ErrorKind, Input};

/// The files of one model table that Excel 16.0.20625 made: a query of 1,500 rows, for row n: Id n;
/// Region East, West, North or South by n mod 4; Note "Item n"; Greek "Αθήνα n"; Amount
/// round(n × 1.37, 2); Ratio (n × 7919 mod 100003) / 997; Big n × 1000000007; Day 2024-01-01 plus
/// n mod 365; Flag n mod 3 = 0; Sparse n mod 50 when n mod 10 = 0, else blank; Run n div 100.
/// It has scaled columns (Id, Amount, Day), whole and real dictionaries, a plain page of texts
/// (Region), coded pages of one character set (Note) and of several (Greek), and runs.
const STORED_TABLE: &[u8] = include_bytes!("stored_table.zip");
const TABLE: &str = "Query_522ef6f1-fb92-495c-bd22-daba475a7c76";
const ROW_COUNT: u32 = 1500;
/// 2024-01-01.
const FIRST_DAY: u32 = 45_292;

type Files = Vec<(String, Vec<u8>)>;

fn stored_table() -> Files {
    let mut archive = Archive::open(Cursor::new(STORED_TABLE), &Limits::default()).unwrap();
    let names: Vec<String> = archive.part_names().map(str::to_owned).collect();
    let read = |name: String| {
        let mut part = archive.part(&name).unwrap().unwrap();
        let mut content = vec![0; 1 << 20];
        let mut size = 0;
        loop {
            match part.read(&mut content[size..]).unwrap() {
                0 => break,
                count => size += count,
            }
        }
        content.truncate(size);
        (name, content)
    };
    names.into_iter().map(read).collect()
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// An archive of `files` as Excel lays it out, with no block compressed.
fn part_of(files: &Files) -> Vec<u8> {
    const PAGE_BYTES: usize = 4096;
    let mut part = vec![0; PAGE_BYTES];
    let (mut directory, mut log) = (String::new(), String::new());
    let mut store = |part: &mut Vec<u8>, name: &str, stored: &[u8]| {
        directory += &format!(
            "<BackupFile><Path>{name}</Path><Size>{}</Size><m_cbOffsetHeader>{}</m_cbOffsetHeader></BackupFile>",
            stored.len() + 4,
            part.len()
        );
        part.extend_from_slice(stored);
        part.extend_from_slice(&[0; 4]);
    };
    for (index, (name, content)) in files.iter().enumerate() {
        let mut stored = Vec::new();
        for block in content.chunks(PAGE_BYTES) {
            let size = u16::try_from(block.len()).unwrap().to_le_bytes();
            stored.extend_from_slice(&[size, size].concat());
            stored.extend_from_slice(block);
        }
        store(&mut part, &index.to_string(), &stored);
        log += &format!(
            "<BackupFile><Path>C:\\db.0.db\\Sales.0.dim\\{name}</Path><StoragePath>{index}</StoragePath></BackupFile>"
        );
    }
    store(
        &mut part,
        "LOG",
        &utf16(&format!("<BackupLog>{log}</BackupLog>")),
    );

    let offset = part.len();
    let directory_part = utf16(&format!("<VirtualDirectory>{directory}</VirtualDirectory>"));
    let header = utf16(&format!(
        "\u{feff}STREAM_STORAGE<BackupLog><m_cbOffsetHeader>{offset}</m_cbOffsetHeader><DataSize>{}</DataSize></BackupLog>",
        directory_part.len()
    ));
    part[..header.len()].copy_from_slice(&header);
    part.extend_from_slice(&directory_part);
    part
}

fn open(files: &Files) -> ModelReader<Vec<u8>> {
    ModelReader::open(part_of(files), &Limits::default()).unwrap()
}

fn file<'a>(files: &'a mut Files, ending: &str) -> &'a mut Vec<u8> {
    let found = files.iter_mut().find(|(name, _)| name.ends_with(ending));
    &mut found.unwrap().1
}

fn number(value: PackedValue<'_>) -> f64 {
    match value {
        PackedValue::Number(number) => number,
        PackedValue::Blank | PackedValue::Text(_) | PackedValue::Logical(_) => f64::NAN,
    }
}

#[test]
fn every_row_of_every_column_is_read_as_excel_stored_it() {
    let mut model = open(&stored_table());
    let table = model.table(TABLE).unwrap();
    let types = [
        ("Id", StoredColumnType::WholeNumber),
        ("Region", StoredColumnType::Text),
        ("Note", StoredColumnType::Text),
        ("Greek", StoredColumnType::Text),
        ("Amount", StoredColumnType::Decimal),
        ("Ratio", StoredColumnType::Decimal),
        ("Big", StoredColumnType::WholeNumber),
        ("Day", StoredColumnType::Date),
        ("Flag", StoredColumnType::Logical),
        ("Sparse", StoredColumnType::WholeNumber),
        ("Run", StoredColumnType::WholeNumber),
    ];
    assert_eq!(table.columns().collect::<Vec<_>>(), types);
    assert_eq!(table.row_count(), ROW_COUNT);

    let columns: Vec<_> = (0..types.len())
        .map(|index| model.column(&table, index).unwrap())
        .collect();
    let mut seen = vec![false; 1501];
    for row in 0..ROW_COUNT {
        let [id, region, note, greek, amount, ratio, big, day, flag, sparse, run] =
            std::array::from_fn(|index| columns[index].value(row));
        let item = (1..=ROW_COUNT)
            .find(|item| f64::from(*item) == number(id))
            .unwrap();
        seen[usize::try_from(item).unwrap()] = true;

        let regions = ["East", "West", "North", "South"];
        let expected = [
            (
                region,
                regions[usize::try_from(item % 4).unwrap()].to_owned(),
            ),
            (note, format!("Item {item}")),
            (greek, format!("Αθήνα {item}")),
        ];
        for (value, text) in expected {
            assert_eq!(value, PackedValue::Text(&text.into()));
        }

        let whole = f64::from(item);
        let numbers = [
            (amount, (whole * 137.0).round() / 100.0),
            (ratio, f64::from((item * 7919) % 100_003) / 997.0),
            (big, whole * 1_000_000_007.0),
            (day, f64::from(FIRST_DAY + item % 365)),
            (run, (whole / 100.0).floor()),
        ];
        for (value, expected) in numbers {
            assert!(
                (number(value) - expected).abs() < 1e-9,
                "{value:?}, not {expected}"
            );
        }
        assert_eq!(flag, PackedValue::Logical(item % 3 == 0));
        match item % 10 {
            0 => assert_eq!(number(sparse), f64::from(item % 50)),
            _ => assert_eq!(sparse, PackedValue::Blank),
        }
    }
    assert_eq!(seen.iter().filter(|is_seen| **is_seen).count(), 1500);
}

#[test]
fn the_newest_description_of_a_table_counts() {
    let mut files = stored_table();
    let name = format!("{TABLE}.0.tbl.xml");
    let newest = file(&mut files, &name).clone();
    file(&mut files, &name).clear();
    files.push((format!("{TABLE}.10.tbl.xml"), newest));
    files.push((format!("{TABLE}.9.tbl.xml"), Vec::new()));

    assert_eq!(open(&files).table(TABLE).unwrap().row_count(), ROW_COUNT);
}

/// Eight bytes hold a run of 2,000,000,000 equal rows, for which a reader could reserve 8 GB.
#[test]
fn rows_that_a_small_file_only_claims_take_no_memory() {
    let mut files = stored_table();
    let claimed = "2000000000";
    let description = file(&mut files, ".tbl.xml");
    let text = String::from_utf8(std::mem::take(description)).unwrap();
    *description = text
        .replace(">1500</Records>", &format!(">{claimed}</Records>"))
        .into_bytes();
    let mut rows = vec![0; 32];
    rows[0] = 1;
    rows[8] = 3;
    rows[12..16].copy_from_slice(&2_000_000_000_i32.to_le_bytes());
    *file(&mut files, ".Region.0.idf") = rows;

    let mut model = open(&files);
    let table = model.table(TABLE).unwrap();
    let refused = model.column(&table, 1).unwrap_err();
    assert!(
        matches!(refused.kind(), ErrorKind::TooLarge(_)),
        "{refused}"
    );
}

/// Excel numbers the packed runs by the packed rows before them: the second one here begins with
/// packed row 2, so its value is -3.
#[test]
fn rows_are_packed_in_several_runs() {
    let runs = [[-1, 2], [9, 3], [-3, 2]];
    let packed = 0b11_10_01_00_u64;
    let file = |runs: [[i32; 2]; 3]| -> Vec<u8> {
        let mut bytes = 3_i64.to_le_bytes().to_vec();
        bytes.extend(
            runs.as_flattened()
                .iter()
                .flat_map(|half| half.to_le_bytes()),
        );
        bytes.extend(1_i64.to_le_bytes());
        bytes.extend(packed.to_le_bytes());
        bytes
    };
    let segment = Segment {
        row_count: 7,
        bits_per_row: 2,
        first_id: 3,
        run_count: 3,
    };
    let read = |runs| {
        let mut budget = Budget {
            limits: Limits::default(),
            bytes_used: 0,
        };
        read_ids(&file(runs), &[segment], &mut budget)
    };

    assert_eq!(read(runs).unwrap(), [3, 4, 9, 9, 9, 5, 6]);
    assert!(read([[-1, 2], [9, 3], [-2, 2]]).is_err());
}

/// A damaged byte gives an error or other values, and a file that ends early always an error.
#[test]
fn damage_never_stops_the_reader() {
    let mut files = stored_table();
    let table = open(&files).table(TABLE).unwrap();
    let budget = || Budget {
        limits: Limits::default(),
        bytes_used: 0,
    };
    for (column, name) in [(1, "Region"), (2, "Note"), (9, "Sparse")] {
        let segments = &table.columns[column].segments;
        let read_rows = |rows: &[u8]| read_ids(rows, segments, &mut budget());
        let read_values = |values: &[u8]| read_dictionary(values, &mut budget());
        let rows = file(&mut files, &format!(".{name}.0.idf")).clone();
        check_damage(&rows, read_rows);
        let values = file(&mut files, &format!(".{name}.dictionary")).clone();
        check_damage(&values, read_values);
    }

    let part = part_of(&files);
    for end in (0..part.len()).step_by(997) {
        assert!(ModelReader::open(&part[..end], &Limits::default()).is_err());
    }
}

fn check_damage<T>(whole: &[u8], read: impl Fn(&[u8]) -> Result<T>) {
    read(whole).unwrap();
    for at in (0..whole.len()).filter(|at| *at < 100 || at % 499 == 0) {
        assert!(read(&whole[..at]).is_err(), "cut at {at}");
        for change in [0x01, 0x80, 0xFF] {
            let mut damaged = whole.to_vec();
            damaged[at] ^= change;
            _ = read(&damaged);
        }
    }
}

/// The examples of [MS-XCA] 3.1.
#[test]
fn a_compressed_block_is_unpacked() {
    let alphabet = b"abcdefghijklmnopqrstuvwxyz";
    let literals = [&[0x3F, 0, 0, 0], alphabet.as_slice()].concat();
    let mut output = Vec::new();
    decompress(&literals, alphabet.len(), &mut output).unwrap();
    assert_eq!(output, alphabet);

    // "abc", then a match of 297 bytes whose length fills a half byte, a byte and two bytes.
    let repeated = [
        0xFF, 0xFF, 0xFF, 0x1F, 0x61, 0x62, 0x63, 0x17, 0, 0x0F, 0xFF, 0x26, 0x01,
    ];
    output.clear();
    decompress(&repeated, 300, &mut output).unwrap();
    assert_eq!(output, b"abc".repeat(100));

    let before_the_start = [0xFF, 0xFF, 0xFF, 0xFF, 0x17, 0];
    assert!(decompress(&before_the_start, 10, &mut Vec::new()).is_err());
}
