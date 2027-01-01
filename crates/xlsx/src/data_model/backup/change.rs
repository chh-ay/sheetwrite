//! Writes an old archive again with other content for one of its files. All others keep their
//! stored bytes, and the lists keep what they say about them.

use std::ops::Range;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::usize_from_u64;

use super::read::{place, records, slice, split_list, Backup, DIRECTORY_FIELDS, LOG};
use super::write::{fill_page, utf16, write_blocks, write_with_checksum, Checksum};
use super::{CHECKSUM_BYTES, PAGE_BYTES};
use crate::error::{ModelFault, Result};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::writer::{Place, XmlValue};

#[derive(Debug)]
pub(in crate::data_model) struct ChangedBackup {
    old: Vec<u8>,
    change: Change,
}

/// What is new in an archive, and where the rest stands in the old one.
#[derive(Debug)]
pub(in crate::data_model) struct Change {
    header: Vec<u8>,
    files: Vec<Stored>,
    directory: Vec<u8>,
}

/// A file with the checksum behind it.
#[derive(Debug)]
enum Stored {
    Old(Range<usize>),
    New(Vec<u8>),
}

impl Stored {
    fn byte_count(&self) -> usize {
        match self {
            Self::Old(place) => place.len(),
            Self::New(bytes) => bytes.len(),
        }
    }
}

impl Backup<Vec<u8>> {
    pub(in crate::data_model) fn with(self, change: Change) -> ChangedBackup {
        ChangedBackup {
            old: self.part,
            change,
        }
    }
}

impl<B: AsRef<[u8]>> Backup<B> {
    /// Fails if any file of the model isn't whole, so that a damaged one is never copied. Excel
    /// also stores a list `PARTITIONS`, whose checksum can be another one.
    pub(in crate::data_model) fn change_of_file(
        &self,
        index: usize,
        content: &[u8],
    ) -> Result<Change> {
        let part = self.part.as_ref();
        let path = &self.files.get(index).ok_or(ModelFault::MissingFile)?.path;
        let header_page = slice(part, &(0..PAGE_BYTES))?;
        let (header_start, header) = split_list(header_page)?;
        let sizes = records(&header, b"BackupLog", [b"m_cbOffsetHeader", b"DataSize"])?;
        let [directory_offset, directory_size] = sizes.first().ok_or(ModelFault::Archive)?;
        let directory_place = place(directory_offset, directory_size)?;
        let (directory_start, directory) = split_list(slice(part, &directory_place)?)?;

        let mut files = Vec::new();
        for [name, offset, size] in records(&directory, b"BackupFile", DIRECTORY_FIELDS)? {
            files.push((name, place(&offset, &size)?));
        }
        files.sort_by_key(|(_, old)| old.start);

        let of_log = files.iter().find(|(name, _)| name == LOG);
        let (_, log_place) = of_log.ok_or(ModelFault::Archive)?;
        let log_end = log_place.end - CHECKSUM_BYTES;
        let (log_start, log) = split_list(slice(part, &(log_place.start..log_end))?)?;
        let of_model = records(&log, b"BackupFile", [b"Path", b"StoragePath"])?;
        let changed = of_model.iter().find(|[listed_path, _]| listed_path == path);
        let [_, changed_name] = changed.ok_or(ModelFault::Archive)?;
        let names_of_model: FxHashSet<&String> = of_model.iter().map(|[_, name]| name).collect();
        let new_log = list_with(&log, b"StoragePath", |name, field| {
            (name == changed_name && field == b"Size").then_some(content.len())
        })?;

        let mut end = PAGE_BYTES;
        let mut places = FxHashMap::default();
        let mut stored_files = Vec::new();
        for (name, old) in files {
            let mut new = Vec::new();
            let mut out = |bytes: &[u8]| {
                new.extend_from_slice(bytes);
                Ok(())
            };
            let stored = if name == *changed_name {
                write_blocks(&mut out, content)?;
                Stored::New(new)
            } else if name == LOG {
                write_with_checksum(&mut out, &utf16(&format!("{log_start}{new_log}")))?;
                Stored::New(new)
            } else {
                if names_of_model.contains(&name) {
                    check_whole(slice(part, &old)?)?;
                }
                Stored::Old(old)
            };
            places.insert(name, (end, stored.byte_count()));
            end += stored.byte_count();
            stored_files.push(stored);
        }

        let new_directory = list_with(&directory, b"Path", |name, field| {
            let (offset, size) = places.get(name)?;
            match field {
                b"m_cbOffsetHeader" => Some(*offset),
                b"Size" => Some(*size),
                _ => None,
            }
        })?;
        let directory_bytes = utf16(&format!("{directory_start}{new_directory}"));
        let new_header = list_with(&header, b"", |_, field| match field {
            b"m_cbOffsetHeader" => Some(end.next_multiple_of(PAGE_BYTES)),
            b"DataSize" => Some(directory_bytes.len()),
            _ => None,
        })?;
        let header_bytes = utf16(&format!("{header_start}{new_header}"));
        if header_bytes.len() > PAGE_BYTES {
            return Err(ModelFault::Archive.into());
        }

        Ok(Change {
            header: header_bytes,
            files: stored_files,
            directory: directory_bytes,
        })
    }
}

impl ChangedBackup {
    pub(in crate::data_model) fn write_to(
        &self,
        out: &mut impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let Change {
            header,
            files,
            directory,
        } = &self.change;
        out(header)?;
        fill_page(out, header.len())?;
        for file in files {
            out(match file {
                Stored::Old(place) => slice(&self.old, place)?,
                Stored::New(bytes) => bytes,
            })?;
        }
        fill_page(out, files.iter().map(Stored::byte_count).sum())?;
        out(directory)?;
        fill_page(out, directory.len())
    }
}

fn check_whole(stored: &[u8]) -> Result<()> {
    let (content, known) = stored
        .split_last_chunk::<CHECKSUM_BYTES>()
        .ok_or(ModelFault::Archive)?;
    let mut checksum = Checksum::new();
    checksum.add(content);
    if checksum.finish() == *known {
        Ok(())
    } else {
        Err(ModelFault::Archive.into())
    }
}

/// Copies a list and writes the numbers that `number_for` gives for a field. It also gets the text
/// of `key` in the same record, which stands before them.
fn list_with(
    xml: &str,
    key: &[u8],
    number_for: impl Fn(&str, &[u8]) -> Option<usize>,
) -> Result<String> {
    let mut reader = XmlReader::new(xml.as_bytes(), "");
    let mut list = String::with_capacity(xml.len());
    let mut copied_end = 0;
    let mut record = String::new();
    loop {
        match reader.next_token()? {
            Token::Start(tag) if tag.local_name() == key => {
                record.clear();
                reader.read_text(&mut record)?;
            }
            Token::Start(tag) => {
                let Some(number) = number_for(&record, tag.local_name()) else {
                    continue;
                };
                list.push_str(&xml[copied_end..usize_from_u64(reader.offset())]);
                number.push_to(&mut list, Place::Content);
                reader.skip_element()?;
                let after = usize_from_u64(reader.offset());
                copied_end = xml[..after].rfind('<').ok_or(ModelFault::Archive)?;
            }
            Token::Finish => {
                list.push_str(&xml[copied_end..]);
                return Ok(list);
            }
            Token::End | Token::Text(_) => {}
        }
    }
}
