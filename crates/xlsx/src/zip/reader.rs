use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

use sheetwrite_base::number_conversion::usize_from_u32;

use super::checksum::{Checksum, ChecksumTables};
use super::inflater::Inflater;
use super::{
    read_exact, DIRECTORY_SIGNATURE, END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_ENCRYPTED,
    LOCAL_SIGNATURE, METHOD_DEFLATED, METHOD_STORED,
};
use crate::convert::{u64_from_usize, usize_from_u64};
use crate::error::{Error, Excess, Limit, Result, ZipFault};
use crate::input::Input;
use crate::limits::Limits;
use crate::part_name::{compare_part_names, decode_part_name};

const LOCAL_HEADER_BYTES: usize = 30;
const END_RECORD_BYTES: usize = 22;
const COMMENT_BYTES_MAX: usize = 65_535;

const COMPOUND_FILE_SIGNATURE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";

#[derive(Debug)]
struct Entry {
    name: String,
    flags: u16,
    method: u16,
    checksum: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    local_offset: u32,
}

/// An open archive: its directory, and the buffers for one entry at a time.
pub(crate) struct Archive<F> {
    file: F,
    /// Ordered by [`compare_part_names`].
    entries: Vec<Entry>,
    directory_offset: u64,
    tables: ChecksumTables,
    inflater: Inflater,
}

impl<F: Read + Seek> Archive<F> {
    pub(crate) fn open(mut file: F, limits: &Limits) -> Result<Self> {
        let end = EndRecord::find(&mut file)?;
        let mut directory = vec![0; usize_from_u32(end.directory_bytes)];
        read_at(&mut file, u64::from(end.directory_offset), &mut directory)?;

        Ok(Self {
            file,
            entries: parse_directory(&directory, &end, limits)?,
            directory_offset: u64::from(end.directory_offset),
            tables: ChecksumTables::new(),
            inflater: Inflater::new(),
        })
    }

    pub(crate) fn part_names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str())
    }

    /// All entries with their raw bytes, in the order in which they lie in the file.
    pub(crate) fn raw_entries(&mut self) -> Result<Vec<RawEntry>> {
        let end = EndRecord::find(&mut self.file)?;
        let mut directory = vec![0; usize_from_u32(end.directory_bytes)];
        read_at(&mut self.file, self.directory_offset, &mut directory)?;

        let mut raw_entries = Vec::with_capacity(usize::from(end.entry_count));
        let mut fields = Fields(&directory);
        for _ in 0..end.entry_count {
            let unread = fields.0;
            let Record { entry, raw_name } = parse_record(&mut fields)?;
            let is_folder = raw_name.ends_with(b"/");

            raw_entries.push(RawEntry {
                name: if is_folder {
                    None
                } else {
                    Some(decode_part_name(raw_name)?)
                },
                encoded_name: String::from_utf8_lossy(raw_name).into_owned(),
                record: unread[..unread.len() - fields.0.len()].to_vec(),
                header_offset: u64::from(entry.local_offset),
                bytes: 0..self.directory_offset,
            });
        }

        // What lies between two entries, such as a descriptor, belongs to the one before.
        raw_entries.sort_unstable_by_key(|entry| entry.header_offset);
        for index in 1..raw_entries.len() {
            let start = raw_entries[index].header_offset;
            raw_entries[index].bytes.start = start;
            raw_entries[index - 1].bytes.end = start;
        }

        Ok(raw_entries)
    }

    /// Gives the file at the start of the entry's bytes.
    pub(crate) fn file_at(&mut self, entry: &RawEntry) -> Result<&mut F> {
        self.file.seek(SeekFrom::Start(entry.bytes.start))?;
        Ok(&mut self.file)
    }

    pub(crate) fn part(&mut self, name: &str) -> Result<Option<PartReader<'_, F>>> {
        let found = self
            .entries
            .binary_search_by(|entry| compare_part_names(&entry.name, name));
        let Ok(index) = found else {
            return Ok(None);
        };

        let entry = &self.entries[index];
        let data_offset = locate_data(&mut self.file, entry, self.directory_offset)
            .map_err(|error| error.at(&entry.name, None))?;
        self.file.seek(SeekFrom::Start(data_offset))?;

        let compressed_bytes = u64::from(entry.compressed_bytes);
        let data = if entry.method == METHOD_DEFLATED {
            self.inflater.start(compressed_bytes);
            Data::Deflated(&mut self.inflater)
        } else {
            Data::Stored {
                left: compressed_bytes,
            }
        };

        Ok(Some(PartReader {
            entry,
            file: &mut self.file,
            data,
            tables: &self.tables,
            checksum: Checksum::EMPTY,
            read_bytes: 0,
        }))
    }
}

/// An entry as it lies in the file.
pub(crate) struct RawEntry {
    /// `None` for a folder.
    pub(crate) name: Option<String>,
    /// As the archive spells it, percent-encoded.
    pub(crate) encoded_name: String,
    pub(crate) record: Vec<u8>,
    pub(crate) header_offset: u64,
    pub(crate) bytes: Range<u64>,
}

/// The bytes of one part. Reading fails at the end unless size and checksum are what the archive
/// declares.
pub struct PartReader<'a, F> {
    entry: &'a Entry,
    file: &'a mut F,
    data: Data<'a>,
    tables: &'a ChecksumTables,
    checksum: Checksum,
    read_bytes: u64,
}

enum Data<'a> {
    Stored { left: u64 },
    Deflated(&'a mut Inflater),
}

impl<F> PartReader<'_, F> {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.entry.name
    }
}

impl<F: Read> PartReader<'_, F> {
    fn read_checked(&mut self, target: &mut [u8]) -> Result<usize> {
        let count = match &mut self.data {
            Data::Stored { left } => {
                let count = usize_from_u64(*left).min(target.len());
                read_exact(self.file, &mut target[..count])?;
                *left -= u64_from_usize(count);
                count
            }
            Data::Deflated(inflater) => inflater.read(self.file, target)?,
        };

        self.read_bytes += u64_from_usize(count);
        let declared = u64::from(self.entry.inflated_bytes);
        if self.read_bytes > declared || (count == 0 && self.read_bytes < declared) {
            return Err(ZipFault::Size.into());
        }

        self.checksum = self.tables.extend(self.checksum, &target[..count]);
        if count == 0 && self.checksum.value() != self.entry.checksum {
            return Err(ZipFault::Checksum.into());
        }

        Ok(count)
    }
}

impl<F: Read> Input for PartReader<'_, F> {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        if target.is_empty() {
            return Ok(0);
        }

        self.read_checked(target)
            .map_err(|error| error.at(&self.entry.name, Some(self.read_bytes)))
    }
}

impl<F> fmt::Debug for PartReader<'_, F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PartReader")
            .field("name", &self.entry.name)
            .field("read_bytes", &self.read_bytes)
            .finish_non_exhaustive()
    }
}

struct EndRecord {
    entry_count: u16,
    directory_bytes: u32,
    directory_offset: u32,
}

impl EndRecord {
    fn find(file: &mut (impl Read + Seek)) -> Result<Self> {
        let file_bytes = file.seek(SeekFrom::End(0))?;
        let tail_bytes_max = u64_from_usize(END_RECORD_BYTES + COMMENT_BYTES_MAX);
        let mut tail = vec![0; usize_from_u64(file_bytes.min(tail_bytes_max))];
        let tail_offset = file_bytes - u64_from_usize(tail.len());
        read_at(file, tail_offset, &mut tail)?;

        let found = (0..tail.len())
            .rev()
            .find(|index| is_end_record(&tail[*index..]));
        let Some(index) = found else {
            return Err(unrecognized(file)?);
        };

        let record_offset = tail_offset + u64_from_usize(index);
        Self::parse(&tail[index..], record_offset)
    }

    fn parse(record: &[u8], record_offset: u64) -> Result<Self> {
        let mut fields = Fields(record.get(4..).ok_or(ZipFault::Truncated)?);
        let disks = [fields.u16()?, fields.u16()?];
        let disk_entry_count = fields.u16()?;
        let end = Self {
            entry_count: fields.u16()?,
            directory_bytes: fields.u32()?,
            directory_offset: fields.u32()?,
        };

        if disks != [0, 0]
            || disk_entry_count != end.entry_count
            || end.entry_count == u16::MAX
            || end.directory_bytes == u32::MAX
            || end.directory_offset == u32::MAX
        {
            return Err(ZipFault::Unsupported.into());
        }

        if u64::from(end.directory_offset) + u64::from(end.directory_bytes) != record_offset {
            return Err(ZipFault::Header.into());
        }

        Ok(end)
    }
}

/// Whether `tail` is an end record with its comment. A comment may hold the signature too, but
/// only the record's own comment ends where the file does.
fn is_end_record(tail: &[u8]) -> bool {
    tail.starts_with(&END_SIGNATURE.to_le_bytes())
        && tail.get(20..22).is_some_and(|field| {
            let comment_bytes = usize::from(u16::from_le_bytes([field[0], field[1]]));
            tail.len() == END_RECORD_BYTES + comment_bytes
        })
}

fn unrecognized(file: &mut (impl Read + Seek)) -> Result<Error> {
    let mut start = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(8).read_to_end(&mut start)?;

    let fault = if start == COMPOUND_FILE_SIGNATURE {
        ZipFault::CompoundFile
    } else if start.starts_with(&LOCAL_SIGNATURE.to_le_bytes()) {
        ZipFault::Truncated
    } else {
        ZipFault::NotAnArchive
    };

    Ok(fault.into())
}

fn parse_directory(directory: &[u8], end: &EndRecord, limits: &Limits) -> Result<Vec<Entry>> {
    let mut entries = Vec::with_capacity(usize::from(end.entry_count));
    let mut spans = Vec::with_capacity(usize::from(end.entry_count));
    let mut inflated_bytes = 0;
    let mut fields = Fields(directory);

    for _ in 0..end.entry_count {
        let Record { entry, raw_name } = parse_record(&mut fields)?;
        inflated_bytes += u64::from(entry.inflated_bytes);
        spans.push(entry.span(raw_name.len()));

        if let Some(folder) = raw_name.strip_suffix(b"/") {
            decode_part_name(folder)?;
            continue;
        }

        let name = decode_part_name(raw_name)?;
        check_ratio(&entry, limits).map_err(|error| error.at(&name, None))?;
        entries.push(Entry { name, ..entry });
    }

    if !fields.0.is_empty() {
        return Err(ZipFault::Header.into());
    }

    if inflated_bytes > limits.inflated_bytes_max {
        return Err(Excess {
            limit: Limit::InflatedBytes,
            max: limits.inflated_bytes_max,
            actual: inflated_bytes,
        }
        .into());
    }

    check_disjoint(spans, end.directory_offset)?;

    entries.sort_unstable_by(|one, other| compare_part_names(&one.name, &other.name));
    let repeated = |pair: &[Entry]| compare_part_names(&pair[0].name, &pair[1].name).is_eq();
    if entries.windows(2).any(repeated) {
        return Err(ZipFault::Name.into());
    }

    Ok(entries)
}

/// A part up to this size does no harm, and one long text of equal characters compresses as well as
/// a bomb. `Limits::inflated_bytes_max` holds for all parts together.
const HARMLESS_BYTES: u64 = 1024 * 1024;

/// Refuses an entry that expands too far for its size, as a ZIP bomb does.
fn check_ratio(entry: &Entry, limits: &Limits) -> Result<()> {
    let compressed_bytes = u64::from(entry.compressed_bytes);
    let inflated_bytes = u64::from(entry.inflated_bytes);
    if inflated_bytes > HARMLESS_BYTES
        && inflated_bytes > compressed_bytes.saturating_mul(limits.compression_ratio_max)
    {
        return Err(Excess {
            limit: Limit::CompressionRatio,
            max: limits.compression_ratio_max,
            actual: inflated_bytes.div_ceil(compressed_bytes.max(1)),
        }
        .into());
    }

    Ok(())
}

/// Refuses entries that share bytes, which is how a small file declares a huge expansion.
fn check_disjoint(mut spans: Vec<Range<u64>>, directory_offset: u32) -> Result<()> {
    spans.sort_unstable_by_key(|span| span.start);
    let overlapping = spans.windows(2).any(|pair| pair[0].end > pair[1].start);
    let past_data = spans
        .last()
        .is_some_and(|last| last.end > u64::from(directory_offset));
    if overlapping || past_data {
        return Err(ZipFault::Header.into());
    }

    Ok(())
}

/// Where the data of `entry` starts, once its local header agrees with the directory.
fn locate_data(file: &mut (impl Read + Seek), entry: &Entry, directory_offset: u64) -> Result<u64> {
    let header_offset = u64::from(entry.local_offset);
    let mut header = [0; LOCAL_HEADER_BYTES];
    read_at(file, header_offset, &mut header)?;

    let mut fields = Fields(&header);
    let signature = fields.u32()?;
    let _version = fields.u16()?;
    let kind = [fields.u16()?, fields.u16()?];
    let _modified = fields.u32()?;
    let sizes = [fields.u32()?, fields.u32()?, fields.u32()?];
    let name_bytes = fields.u16()?;
    let extra_bytes = fields.u16()?;

    let mut name = vec![0; usize::from(name_bytes)];
    read_exact(file, &mut name)?;

    // With a descriptor, any of them may still be zero here.
    let has_descriptor = entry.flags & FLAG_DESCRIPTOR != 0;
    let declared = [entry.checksum, entry.compressed_bytes, entry.inflated_bytes];
    let sizes_agree = sizes
        .iter()
        .zip(&declared)
        .all(|(local, central)| local == central || (has_descriptor && *local == 0));

    let data_offset = header_offset
        + u64_from_usize(LOCAL_HEADER_BYTES)
        + u64::from(name_bytes)
        + u64::from(extra_bytes);

    if signature != LOCAL_SIGNATURE
        || kind != [entry.flags, entry.method]
        || !sizes_agree
        || decode_part_name(&name)? != entry.name
        || data_offset + u64::from(entry.compressed_bytes) > directory_offset
    {
        return Err(ZipFault::Header.into());
    }

    Ok(data_offset)
}

fn read_at(file: &mut (impl Read + Seek), offset: u64, target: &mut [u8]) -> Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    read_exact(file, target)
}

impl Entry {
    /// The bytes of the archive its header, name and data take at least.
    fn span(&self, name_bytes: usize) -> Range<u64> {
        let start = u64::from(self.local_offset);
        let header_bytes = u64_from_usize(LOCAL_HEADER_BYTES + name_bytes);
        start..start + header_bytes + u64::from(self.compressed_bytes)
    }
}

struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(ZipFault::Truncated)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const COUNT: usize>(&mut self) -> Result<[u8; COUNT]> {
        let (taken, rest) = self.0.split_first_chunk().ok_or(ZipFault::Truncated)?;
        self.0 = rest;
        Ok(*taken)
    }

    fn u16(&mut self) -> Result<u16> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32> {
        self.array().map(u32::from_le_bytes)
    }
}

struct Record<'a> {
    /// Still without its name.
    entry: Entry,
    raw_name: &'a [u8],
}

fn parse_record<'a>(fields: &mut Fields<'a>) -> Result<Record<'a>> {
    if fields.u32()? != DIRECTORY_SIGNATURE {
        return Err(ZipFault::Header.into());
    }

    let _versions = fields.u32()?;
    let flags = fields.u16()?;
    let method = fields.u16()?;
    let _modified = fields.u32()?;
    let checksum = fields.u32()?;
    let compressed_bytes = fields.u32()?;
    let inflated_bytes = fields.u32()?;
    let name_bytes = usize::from(fields.u16()?);
    let trailing_bytes = usize::from(fields.u16()?) + usize::from(fields.u16()?);
    let disk = fields.u16()?;
    let _attributes = fields.take(6)?;
    let local_offset = fields.u32()?;
    let raw_name = fields.take(name_bytes)?;
    fields.take(trailing_bytes)?;

    if flags & FLAG_ENCRYPTED != 0 || !matches!(method, METHOD_STORED | METHOD_DEFLATED) {
        return Err(ZipFault::Method.into());
    }

    if disk != 0 || [compressed_bytes, inflated_bytes, local_offset].contains(&u32::MAX) {
        return Err(ZipFault::Unsupported.into());
    }

    if method == METHOD_STORED && compressed_bytes != inflated_bytes {
        return Err(ZipFault::Header.into());
    }

    Ok(Record {
        entry: Entry {
            name: String::new(),
            flags,
            method,
            checksum,
            compressed_bytes,
            inflated_bytes,
            local_offset,
        },
        raw_name,
    })
}
