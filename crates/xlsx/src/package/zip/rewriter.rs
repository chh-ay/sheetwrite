use std::io::{Read, Seek, Write};

use rustc_hash::FxHashMap;

use super::reader::Archive;
use super::writer::{ArchiveWriter, CopiedEntry};
use crate::error::limits::Limits;
use crate::error::Result;

pub(crate) enum PartChange {
    /// The new bytes, not compressed.
    Replace(Vec<u8>),
    Remove,
}

/// Writes `archive` again. An entry that isn't in `changes` is copied byte for byte, and all keep
/// their order. `changes` goes by part name in lower case.
pub(crate) fn rewrite<F: Read + Seek, W: Write>(
    archive: &mut Archive<F>,
    changes: &FxHashMap<String, PartChange>,
    output: W,
) -> Result<W> {
    // The archive was opened, so its size was accepted.
    let mut writer = ArchiveWriter::new(output, Limits::NONE);

    for entry in archive.raw_entries()? {
        let part = entry.name.as_ref();
        match part.and_then(|name| changes.get(&name.to_ascii_lowercase())) {
            Some(PartChange::Remove) => {}
            Some(PartChange::Replace(bytes)) => {
                let mut part = writer.start(entry.encoded_name)?;
                part.write(bytes)?;
                writer = part.finish()?;
            }
            None => writer.copy(CopiedEntry {
                name: entry.name.clone(),
                record: &entry.record,
                bytes: archive.file_at(&entry)?,
                byte_count: entry.bytes.end - entry.bytes.start,
                header_offset: entry.header_offset - entry.bytes.start,
            })?,
        }
    }

    writer.finish()
}
