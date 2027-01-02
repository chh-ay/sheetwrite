use std::io::Cursor;

use crate::checksum::{Checksum, ChecksumTables};
use crate::*;

/// A stored entry, with what its two headers say about it.
#[derive(Clone)]
struct Stored {
    name: &'static str,
    local_name: &'static str,
    data: &'static [u8],
    flags: u16,
    method: u16,
    checksum: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    /// `None` for where it lies.
    offset: Option<u32>,
}

fn stored(name: &'static str, data: &'static [u8]) -> Stored {
    let size = u32::try_from(data.len()).unwrap();
    Stored {
        name,
        local_name: name,
        data,
        flags: 0,
        method: METHOD_STORED,
        checksum: ChecksumTables::new().extend(Checksum::EMPTY, data).value(),
        compressed_bytes: size,
        inflated_bytes: size,
        offset: None,
    }
}

/// The entries lie in this order, and the directory lists them from the last to the first.
fn archive(entries: &[Stored]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut records = Vec::new();
    for entry in entries {
        let shared = |out: &mut Vec<u8>| {
            out.extend([20, 0]);
            out.extend(entry.flags.to_le_bytes());
            out.extend(entry.method.to_le_bytes());
            for field in [
                0,
                entry.checksum,
                entry.compressed_bytes,
                entry.inflated_bytes,
            ] {
                out.extend(field.to_le_bytes());
            }
        };
        let place = u32::try_from(file.len()).unwrap();

        file.extend(LOCAL_SIGNATURE.to_le_bytes());
        shared(&mut file);
        file.extend(u16::try_from(entry.local_name.len()).unwrap().to_le_bytes());
        file.extend([0, 0]);
        file.extend(entry.local_name.as_bytes());
        file.extend(entry.data);

        let mut record = DIRECTORY_SIGNATURE.to_le_bytes().to_vec();
        record.extend([20, 0]);
        shared(&mut record);
        record.extend(u16::try_from(entry.name.len()).unwrap().to_le_bytes());
        record.extend([0; 12]);
        record.extend(entry.offset.unwrap_or(place).to_le_bytes());
        record.extend(entry.name.as_bytes());
        records.push(record);
    }

    let directory: Vec<u8> = records.into_iter().rev().flatten().collect();
    let count = u16::try_from(entries.len()).unwrap();
    let directory_offset = u32::try_from(file.len()).unwrap();
    file.extend(&directory);
    file.extend(END_SIGNATURE.to_le_bytes());
    file.extend([0; 4]);
    file.extend(count.to_le_bytes());
    file.extend(count.to_le_bytes());
    file.extend(u32::try_from(directory.len()).unwrap().to_le_bytes());
    file.extend(directory_offset.to_le_bytes());
    file.extend([0, 0]);
    file
}

fn open(file: &[u8]) -> Result<Archive<Cursor<&[u8]>>> {
    Archive::open(Cursor::new(file), &Limits::default())
}

fn names(from: &Archive<Cursor<&[u8]>>) -> Vec<String> {
    let texts = from.names().map(String::from_utf8_lossy);
    texts.map(String::from).collect()
}

fn read(from: &mut Archive<Cursor<&[u8]>>, number: usize) -> Result<Vec<u8>> {
    let mut entry = from.entry(number)?;
    let mut bytes = Vec::new();
    // Smaller than most entries here, so that each takes several calls.
    let mut chunk = [0; 7];
    loop {
        match entry.read(&mut chunk)? {
            0 => return Ok(bytes),
            count => bytes.extend_from_slice(&chunk[..count]),
        }
    }
}

fn read_all(file: &[u8]) -> Result<Vec<Vec<u8>>> {
    let mut opened = open(file)?;
    let count = opened.names().len();
    (0..count).map(|number| read(&mut opened, number)).collect()
}

fn written(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ArchiveWriter::new(Vec::new(), Limits::default());
    for (name, data) in entries {
        let mut entry = writer.start((*name).to_owned()).unwrap();
        entry.write(data).unwrap();
        writer = entry.finish().unwrap();
    }
    writer.finish().unwrap()
}

#[test]
fn entries_go_by_where_they_lie_and_not_by_the_directory() {
    let file = archive(&[
        stored("b", b"the first of them"),
        stored("folder/", b""),
        stored("a", b"the last of them"),
    ]);

    let mut opened = open(&file).unwrap();

    assert_eq!(names(&opened), ["b", "folder/", "a"]);
    assert_eq!(read(&mut opened, 2).unwrap(), b"the last of them");
    assert_eq!(read(&mut opened, 0).unwrap(), b"the first of them");
    assert_eq!(read(&mut opened, 1).unwrap(), b"");
}

#[test]
fn what_is_written_reads_back() {
    let long = b"0123456789".repeat(30_000);
    let entries: [(&str, &[u8]); 3] = [("long", &long), ("empty", b""), ("short", b"abc")];

    let read = read_all(&written(&entries)).unwrap();

    assert!(read.iter().eq(entries.iter().map(|(_, data)| data)));
}

/// One that lists the same bytes many times is how a small file expands to a huge one.
#[test]
fn a_directory_that_contradicts_the_file_is_refused() {
    let first = stored("a", b"some bytes");
    let second = stored("b", b"other bytes");
    let with = |change: fn(&mut Stored)| {
        let mut changed = second.clone();
        change(&mut changed);
        archive(&[first.clone(), changed])
    };
    let cases = [
        ("the same name", with(|own| own.name = "a"), ZipFault::Name),
        (
            "the same bytes",
            with(|own| own.offset = Some(0)),
            ZipFault::Header,
        ),
        (
            "bytes inside the first",
            with(|own| own.offset = Some(40)),
            ZipFault::Header,
        ),
        (
            "data that reaches into the directory",
            with(|own| {
                own.compressed_bytes += 1;
                own.inflated_bytes += 1;
            }),
            ZipFault::Header,
        ),
        (
            "two sizes of stored data",
            with(|own| own.inflated_bytes += 1),
            ZipFault::Header,
        ),
        (
            "an unknown method",
            with(|own| own.method = 12),
            ZipFault::Method,
        ),
        (
            "encrypted data",
            with(|own| own.flags = FLAG_ENCRYPTED),
            ZipFault::Method,
        ),
        (
            "sizes as in ZIP64",
            with(|own| own.inflated_bytes = u32::MAX),
            ZipFault::Unsupported,
        ),
    ];
    for (name, file, fault) in cases {
        assert_eq!(open(&file).unwrap_err(), Error::Fault(fault), "{name}");
    }

    let found_while_reading = [
        (
            "another name in front of the data",
            with(|own| own.local_name = "c"),
            ZipFault::Header,
        ),
        (
            "a wrong checksum",
            with(|own| own.checksum ^= 1),
            ZipFault::Checksum,
        ),
    ];
    for (name, file, fault) in found_while_reading {
        let mut opened = open(&file).unwrap();
        assert_eq!(read(&mut opened, 0).unwrap(), b"some bytes", "{name}");
        let refused = read(&mut opened, 1).unwrap_err();
        assert_eq!(refused, Error::Fault(fault), "{name}");
    }
}

#[test]
fn a_file_that_expands_too_far_is_refused_before_it_does() {
    let file = written(&[("a", &[b' '; 600]), ("b", &[b' '; 400])]);
    let open_with = |inflated_bytes_max, part_bytes_max| {
        let limits = Limits {
            inflated_bytes_max,
            part_bytes_max,
        };
        Archive::open(Cursor::new(&file), &limits).map(|_| ())
    };
    let too_large = |max, actual| Err(Error::TooLarge(Excess { max, actual }));

    assert_eq!(open_with(1_000, 600), Ok(()));
    assert_eq!(open_with(999, 600), too_large(999, 1_000));
    assert_eq!(open_with(1_000, 599), too_large(599, 600));
}

#[test]
fn a_name_is_written_once() {
    let writer = ArchiveWriter::new(Vec::new(), Limits::default());
    let first = writer.start("a".to_owned()).unwrap().finish().unwrap();

    let refused = first.start("a".to_owned()).unwrap_err();

    assert_eq!(refused, Error::Fault(ZipFault::Name));
}

/// Also what stands before the first entry and between two of them.
#[test]
fn copied_entries_stay_byte_for_byte() {
    let file = written(&[("a", b"first"), ("folder/", b""), ("b", b"second")]);
    let copy = |numbers: &[usize]| {
        let mut from = open(&file).unwrap();
        let mut writer = ArchiveWriter::new(Vec::new(), Limits::NONE);
        for &number in numbers {
            writer.copy(&mut from, number).unwrap();
        }
        writer.finish().unwrap()
    };

    assert!(copy(&[0, 1, 2]) == file);

    let other_order = copy(&[2, 0]);
    assert_eq!(names(&open(&other_order).unwrap()), ["b", "a"]);
    assert_eq!(
        read_all(&other_order).unwrap(),
        [b"second".to_vec(), b"first".to_vec()]
    );
}

/// A cut file is an error, and a changed byte an error or other content, but neither may panic.
#[test]
fn damaged_files_never_panic() {
    let by_hand = archive(&[stored("a", b"some bytes"), stored("folder/b", b"others")]);
    for file in [by_hand, written(&[("a", b"abcabcabcabc"), ("b", b"")])] {
        for length in 0..file.len() {
            assert!(read_all(&file[..length]).is_err(), "cut at {length}");
        }

        let mut damaged = file.clone();
        for index in 0..file.len() {
            for changed in [0, 1, 0x7f, 0xff, !file[index]] {
                damaged[index] = changed;
                let _outcome = read_all(&damaged);
            }
            damaged[index] = file[index];
        }
    }
}

#[test]
fn a_file_that_is_no_archive_says_so() {
    let fault = |file: &[u8]| open(file).unwrap_err();

    assert_eq!(fault(b"a,b\n1,2\n"), Error::Fault(ZipFault::NotAnArchive));
    assert_eq!(fault(b""), Error::Fault(ZipFault::NotAnArchive));
    let start = LOCAL_SIGNATURE.to_le_bytes();
    assert_eq!(fault(&start), Error::Fault(ZipFault::Truncated));
}
