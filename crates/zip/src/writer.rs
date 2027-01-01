use std::fmt;
use std::io::{self, Read, Seek, Write};
use std::ops::Range;

use miniz_oxide::deflate::core::{compress, CompressorOxide, TDEFLFlush, TDEFLStatus};
use miniz_oxide::deflate::CompressionLevel;
use miniz_oxide::DataFormat;

use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::u64_from_usize;

use crate::checksum::{Checksum, ChecksumTables};
use crate::error::{Result, ZipFault};
use crate::limits::Limits;
use crate::reader::Archive;
use crate::{
    DESCRIPTOR_SIGNATURE, DIRECTORY_SIGNATURE, END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_UTF8,
    LOCAL_SIGNATURE, METHOD_DEFLATED,
};

const COMPRESSED_BYTES: usize = 64 * 1024;
/// Where a record of the directory says at which byte the entry's local header starts.
const RECORD_LOCAL_OFFSET: Range<usize> = 42..46;
/// ZIP 2.0, the first version with deflate.
const VERSION: u16 = 20;
/// 1980-01-01 00:00, the earliest a ZIP file can say, so equal workbooks give equal bytes.
const MODIFIED: u32 = 0x0021_0000;

/// An archive between two entries. It is written front to back and never rewound, so the output
/// can be a stream.
pub struct ArchiveWriter<W> {
    output: W,
    offset: u64,
    limits: Limits,
    inflated_bytes: u64,
    names: FxHashSet<Box<[u8]>>,
    /// The records of the entries so far, one behind the other.
    directory: Vec<u8>,
    compressor: Box<CompressorOxide>,
    compressed: Vec<u8>,
    tables: ChecksumTables,
}

pub struct EntryWriter<W> {
    archive: ArchiveWriter<W>,
    name: String,
    local_offset: u32,
    data_offset: u64,
    inflated_bytes: u64,
    checksum: Checksum,
    given_checksum: Option<u32>,
}

/// The data of an entry as another archive had it, compressed. The caller has checked it.
#[derive(Clone, Copy, Debug)]
pub struct DeflatedBytes<'a> {
    pub data: &'a [u8],
    pub checksum: u32,
    pub inflated_bytes: u32,
}

impl<W: Write> ArchiveWriter<W> {
    #[must_use]
    pub fn new(output: W, limits: Limits) -> Self {
        Self {
            output,
            offset: 0,
            limits,
            inflated_bytes: 0,
            names: FxHashSet::default(),
            directory: Vec::new(),
            compressor: Box::new(CompressorOxide::with_format_and_level(
                DataFormat::Raw,
                CompressionLevel::DefaultLevel,
            )),
            compressed: vec![0; COMPRESSED_BYTES],
            tables: ChecksumTables::new(),
        }
    }

    /// # Errors
    ///
    /// A name that is too long or there already, an archive that gets too large, and an output
    /// that fails.
    pub fn start(mut self, name: String) -> Result<EntryWriter<W>> {
        self.take_name(name.as_bytes())?;
        let mut header = LOCAL_SIGNATURE.to_le_bytes().to_vec();
        push_shared_fields(&mut header, 0, 0, 0);
        push_name_length(&mut header, &name)?;
        header.extend_from_slice(&0_u16.to_le_bytes());
        header.extend_from_slice(name.as_bytes());

        let local_offset = zip_size(self.offset)?;
        self.emit(&header)?;
        self.compressor.reset();
        let data_offset = self.offset;

        Ok(EntryWriter {
            archive: self,
            name,
            local_offset,
            data_offset,
            inflated_bytes: 0,
            checksum: Checksum::EMPTY,
            given_checksum: None,
        })
    }

    /// Copies an entry of another archive byte for byte. Only its place changes.
    ///
    /// # Errors
    ///
    /// As [`Self::start`], and a file that fails or has become shorter.
    pub fn copy(&mut self, from: &mut Archive<impl Read + Seek>, number: usize) -> Result<()> {
        let entry = from.raw_entry(number)?;
        self.take_name(entry.name)?;
        let local_offset = zip_size(self.offset + entry.header_offset)?;
        let record_start = self.directory.len();
        self.directory.extend_from_slice(entry.record);
        let record = &mut self.directory[record_start..];
        record[RECORD_LOCAL_OFFSET].copy_from_slice(&local_offset.to_le_bytes());

        let mut bytes = entry.file.take(entry.byte_count);
        let copied = io::copy(&mut bytes, &mut self.output)?;
        if copied != entry.byte_count {
            return Err(ZipFault::Truncated.into());
        }

        self.offset += copied;
        Ok(())
    }

    fn take_name(&mut self, name: &[u8]) -> Result<()> {
        if self.names.insert(name.into()) {
            Ok(())
        } else {
            Err(ZipFault::Name.into())
        }
    }

    /// # Errors
    ///
    /// More entries or bytes than the format can count, and an output that fails.
    pub fn finish(mut self) -> Result<W> {
        let directory_offset = zip_size(self.offset)?;
        let mut directory = std::mem::take(&mut self.directory);
        let directory_bytes = zip_size(u64_from_usize(directory.len()))?;
        // `u16::MAX` would announce a ZIP64 record.
        let entry_count = u16::try_from(self.names.len())
            .ok()
            .filter(|count| *count < u16::MAX)
            .ok_or(io::ErrorKind::FileTooLarge)
            .map_err(io::Error::from)?;

        directory.extend_from_slice(&END_SIGNATURE.to_le_bytes());
        directory.extend_from_slice(&[0; 4]);
        directory.extend_from_slice(&entry_count.to_le_bytes());
        directory.extend_from_slice(&entry_count.to_le_bytes());
        directory.extend_from_slice(&directory_bytes.to_le_bytes());
        directory.extend_from_slice(&directory_offset.to_le_bytes());
        directory.extend_from_slice(&0_u16.to_le_bytes());
        self.emit(&directory)?;
        self.output.flush()?;
        Ok(self.output)
    }

    fn emit(&mut self, bytes: &[u8]) -> Result<()> {
        self.output.write_all(bytes)?;
        self.offset += u64_from_usize(bytes.len());
        Ok(())
    }

    fn deflate(&mut self, mut bytes: &[u8], flush: TDEFLFlush) -> Result<()> {
        loop {
            let (status, consumed, count) =
                compress(&mut self.compressor, bytes, &mut self.compressed, flush);
            self.output.write_all(&self.compressed[..count])?;
            self.offset += u64_from_usize(count);
            bytes = &bytes[consumed..];

            match status {
                TDEFLStatus::Done => return Ok(()),
                TDEFLStatus::Okay if bytes.is_empty() && flush == TDEFLFlush::None => {
                    return Ok(());
                }
                TDEFLStatus::Okay => {}
                TDEFLStatus::BadParam | TDEFLStatus::PutBufFailed => {
                    return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
                }
            }
        }
    }
}

impl<W: Write> EntryWriter<W> {
    /// # Errors
    ///
    /// More bytes than the limits allow, and an output that fails.
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.checksum = self.archive.tables.extend(self.checksum, bytes);
        self.inflated_bytes += u64_from_usize(bytes.len());
        self.check_size()?;
        self.archive.deflate(bytes, TDEFLFlush::None)
    }

    /// # Errors
    ///
    /// As [`Self::write`].
    pub fn write_deflated(&mut self, bytes: DeflatedBytes<'_>) -> Result<()> {
        self.inflated_bytes = bytes.inflated_bytes.into();
        self.check_size()?;
        self.archive.emit(bytes.data)?;
        self.given_checksum = Some(bytes.checksum);
        Ok(())
    }

    fn check_size(&self) -> Result<()> {
        let others = self.archive.inflated_bytes;
        self.archive.limits.check(self.inflated_bytes, others)
    }

    /// # Errors
    ///
    /// An entry that is too large for the format, and an output that fails.
    pub fn finish(mut self) -> Result<ArchiveWriter<W>> {
        let checksum = if let Some(given) = self.given_checksum {
            given
        } else {
            self.archive.deflate(&[], TDEFLFlush::Finish)?;
            self.checksum.value()
        };
        let compressed_bytes = zip_size(self.archive.offset - self.data_offset)?;
        let inflated_bytes = zip_size(self.inflated_bytes)?;

        let descriptor = [
            DESCRIPTOR_SIGNATURE,
            checksum,
            compressed_bytes,
            inflated_bytes,
        ];
        self.archive
            .emit(descriptor.map(u32::to_le_bytes).as_flattened())?;

        let record = &mut self.archive.directory;
        record.extend_from_slice(&DIRECTORY_SIGNATURE.to_le_bytes());
        record.extend_from_slice(&VERSION.to_le_bytes());
        push_shared_fields(record, checksum, compressed_bytes, inflated_bytes);
        push_name_length(record, &self.name)?;
        // No extra field, comment, second disk or file attributes.
        record.extend_from_slice(&[0; 12]);
        record.extend_from_slice(&self.local_offset.to_le_bytes());
        record.extend_from_slice(self.name.as_bytes());

        self.archive.inflated_bytes += self.inflated_bytes;
        Ok(self.archive)
    }
}

impl<W> fmt::Debug for ArchiveWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ArchiveWriter")
            .field("entry_count", &self.names.len())
            .finish_non_exhaustive()
    }
}

impl<W> fmt::Debug for EntryWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EntryWriter")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

fn push_shared_fields(
    record: &mut Vec<u8>,
    checksum: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
) {
    for field in [VERSION, FLAG_DESCRIPTOR | FLAG_UTF8, METHOD_DEFLATED] {
        record.extend_from_slice(&field.to_le_bytes());
    }

    for field in [MODIFIED, checksum, compressed_bytes, inflated_bytes] {
        record.extend_from_slice(&field.to_le_bytes());
    }
}

fn push_name_length(record: &mut Vec<u8>, name: &str) -> Result<()> {
    let length = u16::try_from(name.len()).map_err(|_error| ZipFault::Name)?;
    record.extend_from_slice(&length.to_le_bytes());
    Ok(())
}

/// A size or an offset as the format stores it. `u32::MAX` would announce a ZIP64 record.
fn zip_size(bytes: u64) -> Result<u32> {
    match u32::try_from(bytes) {
        Ok(size) if size < u32::MAX => Ok(size),
        Ok(_) | Err(_) => Err(io::Error::from(io::ErrorKind::FileTooLarge).into()),
    }
}
