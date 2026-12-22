use std::io::{Read, Seek, Write};

use rustc_hash::FxHashMap;

use super::reader::Archive;
use super::writer::{ArchiveWriter, CopiedEntry};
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
    let mut writer = ArchiveWriter::new(output);

    for entry in archive.raw_entries()? {
        let name = entry.name.as_ref().map(|name| name.to_ascii_lowercase());
        match name.and_then(|name| changes.get(&name)) {
            Some(PartChange::Remove) => {}
            Some(PartChange::Replace(bytes)) => {
                let mut part = writer.start(entry.encoded_name)?;
                part.write(bytes)?;
                writer = part.finish()?;
            }
            None => writer.copy(CopiedEntry {
                name: entry.name.clone(),
                record: &entry.record,
                byte_count: entry.bytes.end - entry.bytes.start,
                header_offset: entry.header_offset - entry.bytes.start,
                bytes: archive.file_at(&entry)?,
            })?,
        }
    }

    writer.finish()
}
