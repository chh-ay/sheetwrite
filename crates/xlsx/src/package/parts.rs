//! The parts of a package: the entries of its archive, by names that compare as Excel does it.

use std::fmt;
use std::io::{Read, Seek, SeekFrom, Write};

use rustc_hash::FxHashMap;
use sheetwrite_zip::{Archive, ArchiveWriter, EntryReader, Limits};

use crate::error::{Error, PackageFault, Result};
use crate::input::Input;
use crate::part_name::{compare_part_names, decode_part_name};

const COMPOUND_FILE_SIGNATURE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";

pub(crate) struct Parts<F> {
    archive: Archive<F>,
    /// The name of each part and the number of its entry, ordered by [`compare_part_names`].
    numbers: Vec<(String, usize)>,
}

pub(crate) enum PartChange {
    /// The new bytes, not compressed.
    Replace(Vec<u8>),
    Remove,
}

impl<F: Read + Seek> Parts<F> {
    pub(crate) fn open(mut file: F, limits: &Limits) -> Result<Self> {
        refuse_compound_file(&mut file)?;
        let archive = Archive::open(file, limits)?;

        let mut numbers = Vec::with_capacity(archive.names().len());
        for (number, raw_name) in archive.names().enumerate() {
            numbers.extend(part_of(raw_name)?.map(|name| (name, number)));
        }

        numbers.sort_unstable_by(|(one, _), (other, _)| compare_part_names(one, other));
        let is_repeated =
            |pair: &[(String, usize)]| compare_part_names(&pair[0].0, &pair[1].0).is_eq();
        if numbers.windows(2).any(is_repeated) {
            return Err(PackageFault::PartName.into());
        }

        Ok(Self { archive, numbers })
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.numbers.iter().map(|(name, _)| name.as_str())
    }

    pub(crate) fn part(&mut self, name: &str) -> Result<Option<PartReader<'_, F>>> {
        let found = self
            .numbers
            .binary_search_by(|(own, _)| compare_part_names(own, name));
        let Ok(index) = found else {
            return Ok(None);
        };

        let (own_name, number) = &self.numbers[index];
        let entry = self.archive.entry(*number);
        Ok(Some(PartReader {
            name: own_name,
            bytes: entry.map_err(|error| Error::from(error).at(own_name, None))?,
        }))
    }

    /// Writes the archive again. An entry that isn't in `changes` is copied byte for byte, and all
    /// keep their order. `changes` goes by part name in lower case.
    pub(crate) fn rewrite<W: Write>(
        &mut self,
        changes: &FxHashMap<String, PartChange>,
        output: W,
    ) -> Result<W> {
        // The archive was opened, so its size was accepted.
        let mut writer = ArchiveWriter::new(output, Limits::NONE);

        let encoded: Vec<Box<[u8]>> = self.archive.names().map(Box::from).collect();
        for (number, raw_name) in encoded.iter().enumerate() {
            let part = part_of(raw_name)?;
            match part.and_then(|name| changes.get(&name.to_ascii_lowercase())) {
                Some(PartChange::Remove) => {}
                Some(PartChange::Replace(bytes)) => {
                    let name = String::from_utf8_lossy(raw_name).into_owned();
                    let mut entry = writer.start(name)?;
                    entry.write(bytes)?;
                    writer = entry.finish()?;
                }
                None => writer.copy(&mut self.archive, number)?,
            }
        }

        Ok(writer.finish()?)
    }
}

/// The bytes of one part.
pub struct PartReader<'a, F> {
    name: &'a str,
    bytes: EntryReader<'a, F>,
}

impl<F> PartReader<'_, F> {
    #[must_use]
    pub const fn name(&self) -> &str {
        self.name
    }
}

impl<F: Read> Input for PartReader<'_, F> {
    fn read(&mut self, target: &mut [u8]) -> Result<usize> {
        let count = self.bytes.read(target);
        count.map_err(|error| Error::from(error).at(self.name, Some(self.bytes.position())))
    }
}

impl<F> fmt::Debug for PartReader<'_, F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PartReader")
            .field("name", &self.name)
            .field("bytes", &self.bytes)
            .finish()
    }
}

/// An `.xls` file or a workbook with a password. It is no archive, and has a hint of its own.
fn refuse_compound_file(file: &mut (impl Read + Seek)) -> Result<()> {
    let mut start = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(8).read_to_end(&mut start)?;
    if start == COMPOUND_FILE_SIGNATURE {
        return Err(PackageFault::CompoundFile.into());
    }
    Ok(())
}

/// `None` for a folder, whose name has to be safe as well.
fn part_of(raw_name: &[u8]) -> Result<Option<String>> {
    match raw_name.strip_suffix(b"/") {
        Some(folder) => decode_part_name(folder).map(|_| None),
        None => decode_part_name(raw_name).map(Some),
    }
}
