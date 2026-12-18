//! Reads a ZIP archive entry by entry. Opening reads the central directory;
//! an entry is then inflated on demand through a 64 KiB staging buffer, so
//! memory does not grow with the file or with the entry.

use std::borrow::BorrowMut;

use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_HAS_MORE_INPUT, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

use super::{
    part_name, u16_at, u32_at, CENTRAL_HEADER_BYTES, CENTRAL_SIGNATURE, END_RECORD_BYTES,
    END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_ENCRYPTED, LOCAL_HEADER_BYTES, LOCAL_SIGNATURE,
    METHOD_DEFLATED, METHOD_STORED, ZIP64_U16, ZIP64_U32,
};
use crate::convert::{u64_from_usize, usize_from_u32, usize_from_u64};
use crate::crc32::Crc32;
use crate::error::{Limit, Result, ZipFault};
use crate::io::{Input, RandomAccess};
use crate::limits::Limits;

/// The end record sits in the last 22 bytes plus a comment of at most 65,535.
const END_SEARCH_BYTES_MAX: u64 = 65_557;
/// Compressed bytes read from the file per step.
const STAGING_BYTES: usize = 64 * 1024;
/// The farthest back a deflate back-reference reaches.
const HISTORY_BYTES: usize = 32 * 1024;
/// Inflated bytes produced per step after the history.
const OUTPUT_BYTES: usize = 64 * 1024;

/// One file of the archive, as its central directory entry describes it.
#[derive(Debug, Clone)]
pub struct Entry {
    name: Box<str>,
    /// Where the entry's raw name lies in the directory, to compare with the local header.
    raw_name_start: usize,
    raw_name_bytes: usize,
    deflated: bool,
    flags: u16,
    crc32: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    local_offset: u32,
}

impl Entry {
    /// The part name: no leading slash, percent escapes decoded.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The inflated size the archive declares; reading fails unless it is exact.
    #[must_use]
    pub fn inflated_bytes(&self) -> u64 {
        u64::from(self.inflated_bytes)
    }
}

/// What a ZIP directory says of one entry whose compressed bytes a caller
/// holds on their own, such as a host that read the directory itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredEntry {
    /// Whether the bytes are deflated (method 8); stored bytes (method 0) are the part itself.
    pub deflated: bool,
    /// The CRC-32 of the inflated bytes.
    pub crc32: u32,
    /// The size of the inflated bytes.
    pub inflated_bytes: u64,
}

/// The buffers one entry is inflated through. An archive keeps one set for
/// all of its entries; an entry read on its own owns its set.
///
/// Deflate inflates into `output` whole, with no ring around it: the output
/// then needs no masking and no second copy out of the inflater's own
/// window, which measured 54 ms against 44 ms on a 46 MB worksheet natively.
/// When `output` is full its last 32 KiB slide to the front.
pub struct Inflation {
    decompressor: Box<DecompressorOxide>,
    output: Vec<u8>,
    /// Inflated bytes not yet handed out lie in `output[given..produced]`.
    given: usize,
    produced: usize,
    finished: bool,
    staging: Vec<u8>,
    crc32: Crc32,
}

impl Inflation {
    fn new() -> Self {
        Self {
            decompressor: Box::default(),
            output: vec![0; HISTORY_BYTES + OUTPUT_BYTES],
            given: 0,
            produced: 0,
            finished: false,
            staging: vec![0; STAGING_BYTES],
            crc32: Crc32::new(),
        }
    }

    fn reset(&mut self) {
        self.decompressor.init();
        self.given = 0;
        self.produced = 0;
        self.finished = false;
        self.crc32.reset();
    }

    /// Inflates the next bytes of `staging[staged]` into `output`; gives the
    /// staged bytes it consumed. `more_input` says whether the entry has
    /// bytes past them.
    fn inflate(&mut self, staged: std::ops::Range<usize>, more_input: bool) -> Result<usize> {
        if self.produced == self.output.len() {
            let kept = self.produced - HISTORY_BYTES;
            self.output.copy_within(kept..self.produced, 0);
            self.produced = HISTORY_BYTES;
            self.given = HISTORY_BYTES;
        }
        let flags = TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
            | if more_input {
                TINFL_FLAG_HAS_MORE_INPUT
            } else {
                0
            };
        let (status, consumed, written) = decompress(
            &mut self.decompressor,
            &self.staging[staged],
            &mut self.output,
            self.produced,
            flags,
        );
        self.produced += written;
        self.finished = status == TINFLStatus::Done;
        // A step that moves nothing waits for bytes that never come: the stream is cut short.
        let stalled = consumed == 0 && written == 0 && !self.finished;
        let failed = !matches!(
            status,
            TINFLStatus::Done | TINFLStatus::NeedsMoreInput | TINFLStatus::HasMoreOutput
        );
        if stalled || failed {
            return Err(ZipFault::Deflate.into());
        }
        Ok(consumed)
    }
}

impl std::fmt::Debug for Inflation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Inflation").finish_non_exhaustive()
    }
}

/// An open archive: its directory, and the buffers one entry needs at a time.
pub struct Archive<R> {
    file: R,
    directory: Vec<u8>,
    directory_offset: u64,
    entries: Vec<Entry>,
    inflation: Inflation,
}

impl<R> std::fmt::Debug for Archive<R> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Archive")
            .field("entries", &self.entries)
            .finish_non_exhaustive()
    }
}

impl<R: RandomAccess> Archive<R> {
    /// Reads the directory of `file` and checks every entry against `limits`
    /// before any byte is inflated.
    pub fn open(mut file: R, limits: &Limits) -> Result<Self> {
        let size = file.size();
        let mut tail = vec![0; usize_from_u64(size.min(END_SEARCH_BYTES_MAX))];
        let tail_offset = size - u64_from_usize(tail.len());
        file.read_at(tail_offset, &mut tail)?;
        let end_index = tail
            .windows(END_RECORD_BYTES)
            .rposition(|window| window.starts_with(&END_SIGNATURE.to_le_bytes()))
            .ok_or(ZipFault::Truncated)?;
        let end = EndRecord::parse(&tail[end_index..])?;
        if end.entry_count > limits.archive_entries_max {
            return Err(Limit::ArchiveEntries.into());
        }
        let end_offset = tail_offset + u64_from_usize(end_index);
        if end_offset + u64_from_usize(END_RECORD_BYTES) + u64::from(end.comment_bytes) != size
            || u64::from(end.directory_offset) + u64::from(end.directory_bytes) != end_offset
        {
            return Err(ZipFault::Header.into());
        }

        let mut directory = vec![0; usize_from_u32(end.directory_bytes)];
        file.read_at(u64::from(end.directory_offset), &mut directory)?;
        let entries = parse_directory(&directory, end.entry_count, limits)?;
        check_names_distinct(&entries)?;
        check_records_disjoint(&entries, end.directory_offset)?;
        Ok(Self {
            file,
            directory,
            directory_offset: u64::from(end.directory_offset),
            entries,
            inflation: Inflation::new(),
        })
    }

    /// The archive's files, in directory order; folders are left out.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The index of the entry named `name`. Part names compare without ASCII case.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    /// Starts reading the entry at `index`, after checking its local header
    /// against the directory.
    pub fn read(&mut self, index: usize) -> Result<EntryReader<&mut R, &mut Inflation>> {
        let entry = self.entries.get(index).ok_or(ZipFault::MissingPart)?;
        let raw_name =
            &self.directory[entry.raw_name_start..entry.raw_name_start + entry.raw_name_bytes];
        let mut header = vec![0; LOCAL_HEADER_BYTES + raw_name.len()];
        self.file
            .read_at(u64::from(entry.local_offset), &mut header)?;
        let data_offset = local_data_offset(&header, entry, raw_name)?;
        if data_offset + u64::from(entry.compressed_bytes) > self.directory_offset {
            return Err(ZipFault::Header.into());
        }
        let stored = StoredEntry {
            deflated: entry.deflated,
            crc32: entry.crc32,
            inflated_bytes: u64::from(entry.inflated_bytes),
        };
        let compressed_bytes = u64::from(entry.compressed_bytes);
        Ok(EntryReader::new(
            &mut self.file,
            &mut self.inflation,
            stored,
            data_offset,
            compressed_bytes,
        ))
    }
}

/// The end-of-central-directory record.
struct EndRecord {
    entry_count: u32,
    directory_bytes: u32,
    directory_offset: u32,
    comment_bytes: u16,
}

impl EndRecord {
    fn parse(record: &[u8]) -> Result<Self> {
        let disk = u16_at(record, 4)?;
        let directory_disk = u16_at(record, 6)?;
        let disk_entry_count = u16_at(record, 8)?;
        let entry_count = u16_at(record, 10)?;
        let directory_bytes = u32_at(record, 12)?;
        let directory_offset = u32_at(record, 16)?;
        if disk != 0
            || directory_disk != 0
            || disk_entry_count != entry_count
            || entry_count == ZIP64_U16
            || directory_bytes == ZIP64_U32
            || directory_offset == ZIP64_U32
        {
            return Err(ZipFault::Unsupported.into());
        }
        Ok(Self {
            entry_count: u32::from(entry_count),
            directory_bytes,
            directory_offset,
            comment_bytes: u16_at(record, 20)?,
        })
    }
}

fn parse_directory(directory: &[u8], entry_count: u32, limits: &Limits) -> Result<Vec<Entry>> {
    let mut entries = Vec::with_capacity(usize_from_u32(entry_count));
    let mut offset = 0;
    let mut total_bytes = 0_u64;
    for _ in 0..entry_count {
        let record = directory.get(offset..).ok_or(ZipFault::Truncated)?;
        let name_start = offset + CENTRAL_HEADER_BYTES;
        let (entry, record_bytes) = parse_entry(record, name_start)?;
        offset += record_bytes;
        check_expansion(&entry, limits)?;
        total_bytes += u64::from(entry.inflated_bytes);
        if total_bytes > limits.total_bytes_max {
            return Err(Limit::TotalBytes.into());
        }
        if !entry.name.ends_with('/') {
            entries.push(entry);
        }
    }
    if offset == directory.len() {
        Ok(entries)
    } else {
        Err(ZipFault::Header.into())
    }
}

/// One central directory entry and the bytes its record takes.
fn parse_entry(record: &[u8], raw_name_start: usize) -> Result<(Entry, usize)> {
    if u32_at(record, 0)? != CENTRAL_SIGNATURE {
        return Err(ZipFault::Header.into());
    }
    let flags = u16_at(record, 8)?;
    let method = u16_at(record, 10)?;
    let compressed_bytes = u32_at(record, 20)?;
    let inflated_bytes = u32_at(record, 24)?;
    let raw_name_bytes = usize::from(u16_at(record, 28)?);
    let trailing_bytes = usize::from(u16_at(record, 30)?) + usize::from(u16_at(record, 32)?);
    let local_offset = u32_at(record, 42)?;
    if flags & FLAG_ENCRYPTED != 0 || (method != METHOD_STORED && method != METHOD_DEFLATED) {
        return Err(ZipFault::Method.into());
    }
    if u16_at(record, 34)? != 0
        || compressed_bytes == ZIP64_U32
        || inflated_bytes == ZIP64_U32
        || local_offset == ZIP64_U32
    {
        return Err(ZipFault::Unsupported.into());
    }

    let raw_name = record
        .get(CENTRAL_HEADER_BYTES..CENTRAL_HEADER_BYTES + raw_name_bytes)
        .ok_or(ZipFault::Truncated)?;
    let (file_name, folder_mark) = match raw_name.split_last() {
        Some((b'/', folder)) => (folder, "/"),
        Some(_) | None => (raw_name, ""),
    };
    let name = part_name(file_name)? + folder_mark;
    let entry = Entry {
        name: name.into(),
        raw_name_start,
        raw_name_bytes,
        deflated: method == METHOD_DEFLATED,
        flags,
        crc32: u32_at(record, 16)?,
        compressed_bytes,
        inflated_bytes,
        local_offset,
    };
    Ok((
        entry,
        CENTRAL_HEADER_BYTES + raw_name_bytes + trailing_bytes,
    ))
}

/// Refuses an entry whose declared expansion passes a limit, before anything is inflated.
fn check_expansion(entry: &Entry, limits: &Limits) -> Result<()> {
    if u64::from(entry.inflated_bytes) > limits.entry_bytes_max {
        return Err(Limit::EntryBytes.into());
    }
    let ratio = f64::from(entry.inflated_bytes) / f64::from(entry.compressed_bytes);
    if entry.inflated_bytes > 0 && ratio > limits.compression_ratio_max {
        return Err(Limit::CompressionRatio.into());
    }
    if !entry.deflated && entry.compressed_bytes != entry.inflated_bytes {
        return Err(ZipFault::Header.into());
    }
    Ok(())
}

/// Two entries must not name one part: readers would disagree on which one it is.
fn check_names_distinct(entries: &[Entry]) -> Result<()> {
    let folded = |entry: &Entry| entry.name.to_ascii_lowercase();
    let mut names: Vec<String> = entries.iter().map(folded).collect();
    names.sort_unstable();
    if names.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(ZipFault::Name.into());
    }
    Ok(())
}

/// Local records must not overlap each other or the directory: overlapping
/// entries are how a small archive declares a huge expansion.
fn check_records_disjoint(entries: &[Entry], directory_offset: u32) -> Result<()> {
    let record_end = |entry: &Entry| {
        u64::from(entry.local_offset)
            + u64_from_usize(LOCAL_HEADER_BYTES + entry.raw_name_bytes)
            + u64::from(entry.compressed_bytes)
    };
    let mut spans: Vec<(u64, u64)> = entries
        .iter()
        .map(|entry| (u64::from(entry.local_offset), record_end(entry)))
        .collect();
    spans.sort_unstable();
    let overlapping = spans.windows(2).any(|pair| pair[0].1 > pair[1].0);
    let past_directory = spans
        .last()
        .is_some_and(|last| last.1 > u64::from(directory_offset));
    if overlapping || past_directory {
        return Err(ZipFault::Header.into());
    }
    Ok(())
}

/// Where an entry's data starts, once its local header agrees with the directory.
fn local_data_offset(header: &[u8], entry: &Entry, raw_name: &[u8]) -> Result<u64> {
    let agrees = u32_at(header, 0)? == LOCAL_SIGNATURE
        && u16_at(header, 6)? == entry.flags
        && (u16_at(header, 8)? == METHOD_DEFLATED) == entry.deflated
        && usize::from(u16_at(header, 26)?) == raw_name.len()
        && header.get(LOCAL_HEADER_BYTES..) == Some(raw_name);
    // With a data descriptor the local sizes may be zero; else they are the directory's.
    let descriptor = entry.flags & FLAG_DESCRIPTOR != 0;
    let field_agrees = |local: u32, central: u32| local == central || (descriptor && local == 0);
    let sizes_agree = field_agrees(u32_at(header, 14)?, entry.crc32)
        && field_agrees(u32_at(header, 18)?, entry.compressed_bytes)
        && field_agrees(u32_at(header, 22)?, entry.inflated_bytes);
    if !agrees || !sizes_agree {
        return Err(ZipFault::Header.into());
    }
    let extra_bytes = u64::from(u16_at(header, 28)?);
    Ok(u64::from(entry.local_offset) + u64_from_usize(header.len()) + extra_bytes)
}

/// The inflated bytes of one entry, as an [`Input`]. Its last read checks the
/// declared size and CRC-32, so a consumer that reads to the end has read
/// exactly what the archive promised. `F` is where the compressed bytes are
/// read from and `B` holds the [`Inflation`] buffers: borrowed from an
/// [`Archive`], or owned by an entry read on its own.
pub struct EntryReader<F, B> {
    file: F,
    buffers: B,
    deflated: bool,
    expected_crc32: u32,
    expected_bytes: u64,
    file_offset: u64,
    compressed_left: u64,
    staged_start: usize,
    staged_end: usize,
    produced_bytes: u64,
    ended: bool,
}

impl<F, B> std::fmt::Debug for EntryReader<F, B> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EntryReader")
            .field("produced_bytes", &self.produced_bytes)
            .field("expected_bytes", &self.expected_bytes)
            .finish_non_exhaustive()
    }
}

impl<F: RandomAccess> EntryReader<F, Inflation> {
    /// Inflates `data`, the compressed bytes of one entry and nothing else,
    /// and checks what comes out against `entry`.
    pub fn stored(data: F, entry: StoredEntry) -> Self {
        let compressed_bytes = data.size();
        Self::new(data, Inflation::new(), entry, 0, compressed_bytes)
    }
}

impl<F: RandomAccess, B: BorrowMut<Inflation>> EntryReader<F, B> {
    /// Reads `entry` from `compressed_bytes` of `file` at `data_offset`.
    fn new(
        file: F,
        mut buffers: B,
        entry: StoredEntry,
        data_offset: u64,
        compressed_bytes: u64,
    ) -> Self {
        buffers.borrow_mut().reset();
        Self {
            file,
            buffers,
            deflated: entry.deflated,
            expected_crc32: entry.crc32,
            expected_bytes: entry.inflated_bytes,
            file_offset: data_offset,
            compressed_left: compressed_bytes,
            staged_start: 0,
            staged_end: 0,
            produced_bytes: 0,
            ended: false,
        }
    }

    /// Reads the next compressed bytes of the entry into the staging buffer.
    fn stage(&mut self) -> Result<()> {
        let staging = &mut self.buffers.borrow_mut().staging;
        let count = usize_from_u64(self.compressed_left).min(staging.len());
        self.file.read_at(self.file_offset, &mut staging[..count])?;
        self.file_offset += u64_from_usize(count);
        self.compressed_left -= u64_from_usize(count);
        self.staged_start = 0;
        self.staged_end = count;
        Ok(())
    }

    /// Moves staged bytes into `target`; returns the bytes written and whether the entry ended.
    fn decode(&mut self, target: &mut [u8]) -> Result<(usize, bool)> {
        let more_input = self.compressed_left > 0;
        let inflation = self.buffers.borrow_mut();
        if !self.deflated {
            let staged = &inflation.staging[self.staged_start..self.staged_end];
            let count = staged.len().min(target.len());
            target[..count].copy_from_slice(&staged[..count]);
            self.staged_start += count;
            return Ok((count, count == 0 && !more_input));
        }
        if inflation.given == inflation.produced && !inflation.finished {
            let staged = self.staged_start..self.staged_end;
            self.staged_start += inflation.inflate(staged, more_input)?;
        }
        let pending = &inflation.output[inflation.given..inflation.produced];
        let count = pending.len().min(target.len());
        target[..count].copy_from_slice(&pending[..count]);
        inflation.given += count;
        Ok((
            count,
            inflation.finished && inflation.given == inflation.produced,
        ))
    }
}

impl<F: RandomAccess, B: BorrowMut<Inflation>> Input for EntryReader<F, B> {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        while !self.ended && !target.is_empty() {
            if self.staged_start == self.staged_end && self.compressed_left > 0 {
                self.stage()?;
            }
            let (count, ended) = self.decode(target)?;
            let crc32 = &mut self.buffers.borrow_mut().crc32;
            crc32.update(&target[..count]);
            self.produced_bytes += u64_from_usize(count);
            if self.produced_bytes > self.expected_bytes {
                return Err(ZipFault::SizeExceeded.into());
            }
            self.ended = ended;
            if ended && self.produced_bytes < self.expected_bytes {
                return Err(ZipFault::SizeShort.into());
            }
            if ended && crc32.value() != self.expected_crc32 {
                return Err(ZipFault::Checksum.into());
            }
            if count > 0 {
                return Ok(count);
            }
        }
        Ok(0)
    }
}
