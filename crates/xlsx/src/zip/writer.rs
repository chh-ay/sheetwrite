use std::io::{self, Read, Write};
use std::ops::Range;

use miniz_oxide::deflate::core::{compress, CompressorOxide, TDEFLFlush, TDEFLStatus};
use miniz_oxide::deflate::CompressionLevel;
use miniz_oxide::DataFormat;

use super::checksum::{Checksum, ChecksumTables};
use super::{
    DESCRIPTOR_SIGNATURE, DIRECTORY_SIGNATURE, END_SIGNATURE, FLAG_DESCRIPTOR, FLAG_UTF8,
    LOCAL_SIGNATURE, METHOD_DEFLATED,
};
use crate::convert::u64_from_usize;
use crate::error::{Result, ZipFault};
use crate::limits::Limits;
use crate::part_name::compare_part_names;

const COMPRESSED_BYTES: usize = 64 * 1024;
/// Where a record of the directory says at which byte the entry's local header starts.
const RECORD_LOCAL_OFFSET: Range<usize> = 42..46;
/// ZIP 2.0, the first version with deflate.
const VERSION: u16 = 20;
/// 1980-01-01 00:00, the earliest a ZIP file can say, so equal workbooks give equal bytes.
const MODIFIED: u32 = 0x0021_0000;

/// An archive between two entries. It is written front to back and never rewound, so the output
/// can be a stream.
pub(crate) struct ArchiveWriter<W> {
    output: W,
    offset: u64,
    limits: Limits,
    /// Of the finished entries, without copied ones.
    inflated_bytes: u64,
    written: Vec<WrittenEntry>,
    compressor: Box<CompressorOxide>,
    compressed: Vec<u8>,
    tables: ChecksumTables,
}

struct WrittenEntry {
    /// `None` for a folder of a copied archive.
    name: Option<String>,
    /// What the archive's directory says about it.
    record: Vec<u8>,
}

/// An entry of another archive, to be copied byte for byte.
pub(crate) struct CopiedEntry<'a, R> {
    pub(crate) name: Option<String>,
    pub(crate) record: &'a [u8],
    /// Its local header, its data and what follows them.
    pub(crate) bytes: R,
    pub(crate) byte_count: u64,
    /// Where in `bytes` the local header starts.
    pub(crate) header_offset: u64,
}

/// An archive with an open entry; [`Self::finish`] gives the archive back.
pub(crate) struct EntryWriter<W> {
    archive: ArchiveWriter<W>,
    name: String,
    local_offset: u32,
    data_offset: u64,
    inflated_bytes: u64,
    checksum: Checksum,
    /// The checksum of data that came compressed.
    given_checksum: Option<u32>,
}

/// The data of an entry as another archive had it, compressed. The caller has checked it.
#[derive(Clone, Copy, Debug)]
pub struct DeflatedBytes<'a> {
    pub data: &'a [u8],
    /// The CRC-32 of the inflated bytes.
    pub checksum: u32,
    pub inflated_bytes: u32,
}

impl<W: Write> ArchiveWriter<W> {
    pub(crate) fn new(output: W, limits: Limits) -> Self {
        Self {
            output,
            offset: 0,
            limits,
            inflated_bytes: 0,
            written: Vec::new(),
            compressor: Box::new(CompressorOxide::with_format_and_level(
                DataFormat::Raw,
                CompressionLevel::DefaultLevel,
            )),
            compressed: vec![0; COMPRESSED_BYTES],
            tables: ChecksumTables::new(),
        }
    }

    /// Starts an entry under `name` as it stands in the archive: a part's name percent-encoded.
    pub(crate) fn start(mut self, name: String) -> Result<EntryWriter<W>> {
        let repeated = |entry: &WrittenEntry| {
            let written_name = entry.name.as_ref();
            written_name.is_some_and(|written| compare_part_names(written, &name).is_eq())
        };
        if self.written.iter().any(repeated) {
            return Err(ZipFault::Name.into());
        }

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

    /// Copies an entry. Only its place in the archive changes.
    pub(crate) fn copy(&mut self, entry: CopiedEntry<'_, impl Read>) -> Result<()> {
        let local_offset = zip_size(self.offset + entry.header_offset)?;
        let mut record = entry.record.to_vec();
        if let Some(field) = record.get_mut(RECORD_LOCAL_OFFSET) {
            field.copy_from_slice(&local_offset.to_le_bytes());
        }

        let mut bytes = entry.bytes.take(entry.byte_count);
        let copied = io::copy(&mut bytes, &mut self.output)?;
        if copied != entry.byte_count {
            return Err(ZipFault::Truncated.into());
        }

        self.offset += copied;
        self.written.push(WrittenEntry {
            name: entry.name,
            record,
        });
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<W> {
        let directory_offset = zip_size(self.offset)?;
        let mut directory = Vec::new();
        for entry in &self.written {
            directory.extend_from_slice(&entry.record);
        }

        let directory_bytes = zip_size(u64_from_usize(directory.len()))?;
        // `u16::MAX` would announce a ZIP64 record.
        let entry_count = u16::try_from(self.written.len())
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
    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.checksum = self.archive.tables.extend(self.checksum, bytes);
        self.inflated_bytes += u64_from_usize(bytes.len());
        self.check_size()?;
        self.archive.deflate(bytes, TDEFLFlush::None)
    }

    /// Writes all of the entry; [`Self::write`] has no place beside it.
    pub(crate) fn write_deflated(&mut self, bytes: DeflatedBytes<'_>) -> Result<()> {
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

    pub(crate) fn finish(mut self) -> Result<ArchiveWriter<W>> {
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

        let mut record = DIRECTORY_SIGNATURE.to_le_bytes().to_vec();
        record.extend_from_slice(&VERSION.to_le_bytes());
        push_shared_fields(&mut record, checksum, compressed_bytes, inflated_bytes);
        push_name_length(&mut record, &self.name)?;
        // No extra field, comment, second disk or file attributes.
        record.extend_from_slice(&[0; 12]);
        record.extend_from_slice(&self.local_offset.to_le_bytes());
        record.extend_from_slice(self.name.as_bytes());

        self.archive.inflated_bytes += self.inflated_bytes;
        self.archive.written.push(WrittenEntry {
            name: Some(self.name),
            record,
        });
        Ok(self.archive)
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
