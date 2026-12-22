use std::io::{self, Write};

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
use crate::part_name::{compare_part_names, encode_part_name};

const COMPRESSED_BYTES: usize = 64 * 1024;
/// ZIP 2.0, the first version with deflate.
const VERSION: u16 = 20;
/// 1980-01-01 00:00, the earliest a ZIP file can say, so equal workbooks give equal bytes.
const MODIFIED: u32 = 0x0021_0000;

/// An archive between two entries. It is written front to back and never rewound, so the output
/// can be a stream.
pub(crate) struct ArchiveWriter<W> {
    output: W,
    offset: u64,
    written: Vec<Written>,
    compressor: Box<CompressorOxide>,
    compressed: Vec<u8>,
    tables: ChecksumTables,
}

/// An entry the directory will list.
struct Written {
    name: String,
    encoded_name: String,
    checksum: u32,
    compressed_bytes: u32,
    inflated_bytes: u32,
    local_offset: u32,
}

/// An archive with an open entry; [`Self::finish`] gives the archive back.
pub(crate) struct EntryWriter<W> {
    archive: ArchiveWriter<W>,
    name: String,
    encoded_name: String,
    local_offset: u32,
    data_offset: u64,
    inflated_bytes: u64,
    checksum: Checksum,
}

impl<W: Write> ArchiveWriter<W> {
    pub(crate) fn new(output: W) -> Self {
        Self {
            output,
            offset: 0,
            written: Vec::new(),
            compressor: Box::new(CompressorOxide::with_format_and_level(
                DataFormat::Raw,
                CompressionLevel::DefaultLevel,
            )),
            compressed: vec![0; COMPRESSED_BYTES],
            tables: ChecksumTables::new(),
        }
    }

    pub(crate) fn start(mut self, name: &str) -> Result<EntryWriter<W>> {
        let repeated = |entry: &Written| compare_part_names(&entry.name, name).is_eq();
        if self.written.iter().any(repeated) {
            return Err(ZipFault::Name.into());
        }
        let encoded_name = encode_part_name(name);
        let mut header = LOCAL_SIGNATURE.to_le_bytes().to_vec();
        push_shared_fields(&mut header, 0, 0, 0);
        push_name_length(&mut header, &encoded_name)?;
        header.extend_from_slice(&0_u16.to_le_bytes());
        header.extend_from_slice(encoded_name.as_bytes());

        let local_offset = zip_size(self.offset)?;
        self.emit(&header)?;
        self.compressor.reset();
        let data_offset = self.offset;
        Ok(EntryWriter {
            archive: self,
            name: name.to_owned(),
            encoded_name,
            local_offset,
            data_offset,
            inflated_bytes: 0,
            checksum: Checksum::EMPTY,
        })
    }

    /// Writes the directory and gives the output back.
    pub(crate) fn finish(mut self) -> Result<W> {
        let directory_offset = zip_size(self.offset)?;
        let mut directory = Vec::new();
        for entry in &self.written {
            directory.extend_from_slice(&DIRECTORY_SIGNATURE.to_le_bytes());
            directory.extend_from_slice(&VERSION.to_le_bytes());
            push_shared_fields(
                &mut directory,
                entry.checksum,
                entry.compressed_bytes,
                entry.inflated_bytes,
            );
            push_name_length(&mut directory, &entry.encoded_name)?;
            // No extra field, comment, second disk or file attributes.
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&entry.local_offset.to_le_bytes());
            directory.extend_from_slice(entry.encoded_name.as_bytes());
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

    /// Compresses `bytes` into the output; `Finish` also ends the deflated data.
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
        self.archive.deflate(bytes, TDEFLFlush::None)
    }

    pub(crate) fn finish(mut self) -> Result<ArchiveWriter<W>> {
        self.archive.deflate(&[], TDEFLFlush::Finish)?;
        let entry = Written {
            name: self.name,
            encoded_name: self.encoded_name,
            checksum: self.checksum.value(),
            compressed_bytes: zip_size(self.archive.offset - self.data_offset)?,
            inflated_bytes: zip_size(self.inflated_bytes)?,
            local_offset: self.local_offset,
        };
        let descriptor = [
            DESCRIPTOR_SIGNATURE,
            entry.checksum,
            entry.compressed_bytes,
            entry.inflated_bytes,
        ];
        self.archive
            .emit(descriptor.map(u32::to_le_bytes).as_flattened())?;
        self.archive.written.push(entry);
        Ok(self.archive)
    }
}

/// The fields a local header and a directory record share.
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

fn push_name_length(record: &mut Vec<u8>, encoded_name: &str) -> Result<()> {
    let length = u16::try_from(encoded_name.len()).map_err(|_error| ZipFault::Name)?;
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
