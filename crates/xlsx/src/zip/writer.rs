//! Writes a ZIP archive front to back. The output is never rewound: each
//! entry's size and CRC-32 follow its data in a data descriptor, so a part can
//! be deflated while it is produced and nothing but the directory is held.

use miniz_oxide::deflate::core::{create_comp_flags_from_zip_params, CompressorOxide};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::{MZFlush, MZStatus};

use super::{
    CENTRAL_SIGNATURE, DESCRIPTOR_SIGNATURE, END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_UTF8,
    LOCAL_SIGNATURE, METHOD_DEFLATED,
};
use crate::convert::{u32_from_usize, u64_from_usize};
use crate::crc32::Crc32;
use crate::error::{FormatFault, Limit, Result, ZipFault};
use crate::io::Output;

/// Deflate output is handed on in pieces of this size.
const DEFLATED_BYTES: usize = 64 * 1024;
/// ZIP version 2.0: deflate and data descriptors.
const VERSION: u16 = 20;
/// 1980-01-01 00:00, the DOS epoch: equal workbooks give equal bytes.
const DOS_DATE: u16 = 0x0021;
const DOS_TIME: u16 = 0;
/// Raw deflate, without the zlib header a negative window size would add.
const RAW_WINDOW_BITS: i32 = -15;
const DEFAULT_STRATEGY: i32 = 0;

/// The directory's record of one written entry.
struct Written {
    name: Box<str>,
    crc32: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    local_offset: u32,
}

/// A ZIP archive being written to `output`.
pub(crate) struct ZipWriter<O> {
    output: O,
    offset: u64,
    written: Vec<Written>,
    deflater: Box<CompressorOxide>,
    deflated: Vec<u8>,
    crc32: Crc32,
    /// The open entry's uncompressed and compressed bytes so far.
    entry_bytes: u64,
    entry_compressed_bytes: u64,
    entry_open: bool,
}

impl<O: Output> ZipWriter<O> {
    /// `level` is a deflate level from 0 (stored blocks) to 10.
    pub(crate) fn new(output: O, level: u8) -> Self {
        let flags =
            create_comp_flags_from_zip_params(i32::from(level), RAW_WINDOW_BITS, DEFAULT_STRATEGY);
        Self {
            output,
            offset: 0,
            written: Vec::new(),
            deflater: Box::new(CompressorOxide::new(flags)),
            deflated: vec![0; DEFLATED_BYTES],
            crc32: Crc32::new(),
            entry_bytes: 0,
            entry_compressed_bytes: 0,
            entry_open: false,
        }
    }

    /// Starts the entry `name`; the previous one must be ended.
    pub(crate) fn begin(&mut self, name: &str) -> Result<()> {
        debug_assert!(!self.entry_open, "begin before the previous entry ended");
        let duplicate = self
            .written
            .iter()
            .any(|entry| entry.name.eq_ignore_ascii_case(name));
        let name_bytes = u16::try_from(name.len()).map_err(|_error| ZipFault::Name)?;
        if duplicate {
            return Err(ZipFault::Name.into());
        }
        let local_offset = u32::try_from(self.offset).map_err(|_error| Limit::TotalBytes)?;

        let mut header = Vec::with_capacity(30 + name.len());
        header.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        push_entry_fields(&mut header, &Written::open(name, local_offset));
        header.extend_from_slice(&name_bytes.to_le_bytes());
        header.extend_from_slice(&0_u16.to_le_bytes());
        header.extend_from_slice(name.as_bytes());
        self.emit(&header)?;

        self.written.push(Written::open(name, local_offset));
        self.deflater.reset();
        self.crc32.reset();
        self.entry_bytes = 0;
        self.entry_compressed_bytes = 0;
        self.entry_open = true;
        Ok(())
    }

    /// Deflates `bytes` into the open entry.
    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<()> {
        debug_assert!(self.entry_open, "write without an open entry");
        self.crc32.update(bytes);
        self.entry_bytes += u64_from_usize(bytes.len());
        let mut rest = bytes;
        while !rest.is_empty() {
            let step = deflate(&mut self.deflater, rest, &mut self.deflated, MZFlush::None);
            if step.status.is_err() || (step.bytes_consumed == 0 && step.bytes_written == 0) {
                return Err(ZipFault::Deflate.into());
            }
            rest = &rest[step.bytes_consumed..];
            self.emit_deflated(step.bytes_written)?;
        }
        Ok(())
    }

    /// Ends the open entry: flushes the deflater and writes the data descriptor.
    pub(crate) fn end(&mut self) -> Result<()> {
        debug_assert!(self.entry_open, "end without an open entry");
        loop {
            let step = deflate(&mut self.deflater, &[], &mut self.deflated, MZFlush::Finish);
            self.emit_deflated(step.bytes_written)?;
            if step.status == Ok(MZStatus::StreamEnd) {
                break;
            }
            if step.status.is_err() || step.bytes_written == 0 {
                return Err(ZipFault::Deflate.into());
            }
        }
        let crc32 = self.crc32.value();
        let compressed_bytes =
            u32::try_from(self.entry_compressed_bytes).map_err(|_error| Limit::EntryBytes)?;
        let inflated_bytes = u32::try_from(self.entry_bytes).map_err(|_error| Limit::EntryBytes)?;
        let mut descriptor = Vec::with_capacity(16);
        for field in [
            DESCRIPTOR_SIGNATURE,
            crc32,
            compressed_bytes,
            inflated_bytes,
        ] {
            descriptor.extend_from_slice(&field.to_le_bytes());
        }
        self.emit(&descriptor)?;

        let entry = self.written.last_mut().ok_or(FormatFault::Order)?;
        entry.crc32 = crc32;
        entry.compressed_bytes = compressed_bytes;
        entry.inflated_bytes = inflated_bytes;
        self.entry_open = false;
        Ok(())
    }

    /// Writes the central directory and returns the output.
    pub(crate) fn finish(mut self) -> Result<O> {
        debug_assert!(!self.entry_open, "finish with an open entry");
        let directory_offset = u32::try_from(self.offset).map_err(|_error| Limit::TotalBytes)?;
        let entry_count =
            u16::try_from(self.written.len()).map_err(|_error| Limit::ArchiveEntries)?;
        let mut directory = Vec::new();
        for entry in &self.written {
            directory.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
            directory.extend_from_slice(&VERSION.to_le_bytes());
            push_entry_fields(&mut directory, entry);
            directory
                .extend_from_slice(&u16::try_from(entry.name.len()).unwrap_or(0).to_le_bytes());
            // No extra field, no comment, disk 0, no internal or external attributes.
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&entry.local_offset.to_le_bytes());
            directory.extend_from_slice(entry.name.as_bytes());
        }
        let directory_bytes = u32_from_usize(directory.len());
        directory.extend_from_slice(&END_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&[0; 4]);
        directory.extend_from_slice(&entry_count.to_le_bytes());
        directory.extend_from_slice(&entry_count.to_le_bytes());
        directory.extend_from_slice(&directory_bytes.to_le_bytes());
        directory.extend_from_slice(&directory_offset.to_le_bytes());
        directory.extend_from_slice(&0_u16.to_le_bytes());
        self.emit(&directory)?;
        Ok(self.output)
    }

    fn emit(&mut self, bytes: &[u8]) -> Result<()> {
        self.offset += u64_from_usize(bytes.len());
        self.output.write(bytes)
    }

    fn emit_deflated(&mut self, count: usize) -> Result<()> {
        self.entry_compressed_bytes += u64_from_usize(count);
        self.offset += u64_from_usize(count);
        self.output.write(&self.deflated[..count])
    }
}

impl Written {
    /// An entry whose data is still to come: its sizes follow in the data descriptor.
    fn open(name: &str, local_offset: u32) -> Self {
        Self {
            name: name.into(),
            crc32: 0,
            compressed_bytes: 0,
            inflated_bytes: 0,
            local_offset,
        }
    }
}

/// The fields a local header and a central entry share, from "version needed" to the sizes.
fn push_entry_fields(record: &mut Vec<u8>, entry: &Written) {
    for field in [
        VERSION,
        FLAG_DESCRIPTOR | FLAG_UTF8,
        METHOD_DEFLATED,
        DOS_TIME,
        DOS_DATE,
    ] {
        record.extend_from_slice(&field.to_le_bytes());
    }
    for field in [entry.crc32, entry.compressed_bytes, entry.inflated_bytes] {
        record.extend_from_slice(&field.to_le_bytes());
    }
}
