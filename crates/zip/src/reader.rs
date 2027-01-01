use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::{u64_from_usize, usize_from_u32, usize_from_u64};

use crate::checksum::{Checksum, ChecksumTables};
use crate::error::{Result, ZipFault};
use crate::inflater::Inflater;
use crate::limits::Limits;
use crate::{
    read_exact, DIRECTORY_SIGNATURE, END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_ENCRYPTED,
    LOCAL_SIGNATURE, METHOD_DEFLATED, METHOD_STORED,
};

const LOCAL_HEADER_BYTES: usize = 30;
const END_RECORD_BYTES: usize = 22;
const COMMENT_BYTES_MAX: usize = 65_535;

/// What the directory says about an entry. Its name and its record stay there.
#[derive(Clone, Debug)]
struct Entry {
    record: Range<usize>,
    name: Range<usize>,
    flags: u16,
    method: u16,
    checksum: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    local_offset: u32,
}

/// An open archive: its directory, and the buffers for one entry at a time. An entry goes by its
/// number, in the order in which they lie in the file.
pub struct Archive<F> {
    file: F,
    directory: Vec<u8>,
    directory_offset: u32,
    entries: Vec<Entry>,
    tables: ChecksumTables,
    inflater: Inflater,
}

impl<F: Read + Seek> Archive<F> {
    /// # Errors
    ///
    /// A file that is no archive, one that is damaged or needs more of the format than this, and
    /// one that would expand too far.
    pub fn open(mut file: F, limits: &Limits) -> Result<Self> {
        let end = EndRecord::find(&mut file)?;
        let mut directory = vec![0; usize_from_u32(end.directory_bytes)];
        read_at(&mut file, u64::from(end.directory_offset), &mut directory)?;

        let entries = parse_directory(&directory, &end, limits)?;

        Ok(Self {
            file,
            directory,
            directory_offset: end.directory_offset,
            entries,
            tables: ChecksumTables::new(),
            inflater: Inflater::new(),
        })
    }

    /// The name of each entry as the archive spells it. That of a folder ends with `/`.
    pub fn names(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        let names = self.entries.iter().map(|entry| entry.name.clone());
        names.map(|name| &self.directory[name])
    }

    /// # Errors
    ///
    /// When the entry's own header contradicts the directory.
    pub fn entry(&mut self, number: usize) -> Result<EntryReader<'_, F>> {
        let entry = &self.entries[number];
        let name = &self.directory[entry.name.clone()];
        let data_offset = locate_data(&mut self.file, entry, name, self.directory_offset)?;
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

        Ok(EntryReader {
            entry,
            file: &mut self.file,
            data,
            tables: &self.tables,
            checksum: Checksum::EMPTY,
            read_bytes: 0,
        })
    }

    /// The entry as it is, for another archive. What lies between two entries, such as a
    /// descriptor, belongs to the one before.
    pub(crate) fn raw_entry(&mut self, number: usize) -> Result<RawEntry<'_, F>> {
        let offset_of = |entry: &Entry| u64::from(entry.local_offset);
        let entry = &self.entries[number];
        let header = offset_of(entry);
        let start = if number == 0 { 0 } else { header };
        let next = self.entries.get(number + 1).map(offset_of);
        let end = next.unwrap_or_else(|| u64::from(self.directory_offset));

        self.file.seek(SeekFrom::Start(start))?;
        Ok(RawEntry {
            name: &self.directory[entry.name.clone()],
            record: &self.directory[entry.record.clone()],
            header_offset: header - start,
            byte_count: end - start,
            file: &mut self.file,
        })
    }
}

impl<F> fmt::Debug for Archive<F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Archive")
            .field("entry_count", &self.entries.len())
            .finish_non_exhaustive()
    }
}

pub(crate) struct RawEntry<'a, F> {
    pub(crate) name: &'a [u8],
    pub(crate) record: &'a [u8],
    /// Where in its bytes the local header starts.
    pub(crate) header_offset: u64,
    pub(crate) byte_count: u64,
    /// Stands at the first of its bytes.
    pub(crate) file: &'a mut F,
}

/// The bytes of one entry. Reading fails at the end unless size and checksum are what the archive
/// declares.
pub struct EntryReader<'a, F> {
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

impl<F: Read> EntryReader<'_, F> {
    /// Reads up to `target.len()` bytes. Gives 0 only at the end.
    ///
    /// # Errors
    ///
    /// When the data is damaged or isn't what the archive declares.
    pub fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        if target.is_empty() {
            return Ok(0);
        }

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

    /// How many bytes were read so far.
    #[must_use]
    pub const fn position(&self) -> u64 {
        self.read_bytes
    }
}

impl<F> fmt::Debug for EntryReader<'_, F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EntryReader")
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
            return Err(unrecognized(file)?.into());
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

fn unrecognized(file: &mut (impl Read + Seek)) -> Result<ZipFault> {
    let mut start = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(4).read_to_end(&mut start)?;

    Ok(if start == LOCAL_SIGNATURE.to_le_bytes() {
        ZipFault::Truncated
    } else {
        ZipFault::NotAnArchive
    })
}

fn parse_directory(directory: &[u8], end: &EndRecord, limits: &Limits) -> Result<Vec<Entry>> {
    let mut listed = Vec::with_capacity(usize::from(end.entry_count));
    let mut names = FxHashSet::default();
    let mut inflated_bytes = 0;
    let mut entry_bytes_max = 0;
    let mut fields = Fields(directory);

    for _ in 0..end.entry_count {
        let entry = parse_record(&mut fields, directory.len())?;
        if !names.insert(&directory[entry.name.clone()]) {
            return Err(ZipFault::Name.into());
        }

        entry_bytes_max = entry_bytes_max.max(u64::from(entry.inflated_bytes));
        inflated_bytes += u64::from(entry.inflated_bytes);
        listed.push(entry);
    }

    if !fields.0.is_empty() {
        return Err(ZipFault::Header.into());
    }

    limits.check(entry_bytes_max, inflated_bytes - entry_bytes_max)?;
    let entries = by_place(&listed);
    check_disjoint(&entries, end.directory_offset)?;
    Ok(entries)
}

/// Sorts numbers, as the engine's own sorts do, so that a WebAssembly module has the code once.
fn by_place(listed: &[Entry]) -> Vec<Entry> {
    let numbered = (0_u64..).zip(listed);
    let mut keys: Vec<u64> = numbered
        .map(|(number, entry)| u64::from(entry.local_offset) << 32 | number)
        .collect();
    keys.sort_unstable();

    let number_of = |key: u64| usize_from_u64(key & u64::from(u32::MAX));
    keys.into_iter()
        .map(|key| listed[number_of(key)].clone())
        .collect()
}

/// Refuses entries that share bytes, which is how a small file declares a huge expansion.
fn check_disjoint(entries: &[Entry], directory_offset: u32) -> Result<()> {
    let mut free_from = 0;
    for entry in entries {
        let start = u64::from(entry.local_offset);
        if start < free_from {
            return Err(ZipFault::Header.into());
        }

        let header_bytes = u64_from_usize(LOCAL_HEADER_BYTES + entry.name.len());
        free_from = start + header_bytes + u64::from(entry.compressed_bytes);
    }

    if free_from > u64::from(directory_offset) {
        return Err(ZipFault::Header.into());
    }
    Ok(())
}

/// Where the data of `entry` starts, once its local header agrees with the directory.
fn locate_data(
    file: &mut (impl Read + Seek),
    entry: &Entry,
    name: &[u8],
    directory_offset: u32,
) -> Result<u64> {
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

    let mut local_name = vec![0; usize::from(name_bytes)];
    read_exact(file, &mut local_name)?;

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
        || local_name != name
        || data_offset + u64::from(entry.compressed_bytes) > u64::from(directory_offset)
    {
        return Err(ZipFault::Header.into());
    }

    Ok(data_offset)
}

fn read_at(file: &mut (impl Read + Seek), offset: u64, target: &mut [u8]) -> Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    read_exact(file, target)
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

/// `fields` are the last bytes of a directory of `directory_bytes`.
fn parse_record(fields: &mut Fields<'_>, directory_bytes: usize) -> Result<Entry> {
    let record_start = directory_bytes - fields.0.len();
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
    let name_start = directory_bytes - fields.0.len();
    fields.take(name_bytes)?;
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

    Ok(Entry {
        record: record_start..directory_bytes - fields.0.len(),
        name: name_start..name_start + name_bytes,
        flags,
        method,
        checksum,
        compressed_bytes,
        inflated_bytes,
        local_offset,
    })
}
