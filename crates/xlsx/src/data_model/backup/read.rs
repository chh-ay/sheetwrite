//! The archive inside the part, a backup of Analysis Services ([MS-XLDM] 2.1). A header names the
//! directory at the end; the directory has the place of each file, and a log their paths.

use std::ops::Range;

use rustc_hash::FxHashMap;

use super::lz77::decompress;
use super::{CHECKSUM_BYTES, PAGE_BYTES, SERVER_ROOT};
use crate::data_model::text_from_utf16;
use crate::error::{ModelFault, Result};
use crate::fields::Fields;
use crate::limits::Limits;
use crate::xml::reader::{Token, XmlReader};
use sheetwrite_base::number_conversion::{u64_from_usize, usize_from_u64};

/// The one file that the directory lists by a name of its own.
pub(super) const LOG: &str = "LOG";
/// What the directory says about a file.
pub(super) const DIRECTORY_FIELDS: [&[u8]; 3] = [b"Path", b"m_cbOffsetHeader", b"Size"];
/// What errors in the archive's lists name as their place.
const LISTS: &str = "the data model";

#[derive(Debug)]
pub(in crate::data_model) struct Backup<B> {
    pub(super) part: B,
    pub(super) files: Vec<StoredFile>,
    pub(in crate::data_model) is_from_sheetwrite: bool,
}

#[derive(Debug)]
pub(super) struct StoredFile {
    pub(super) path: String,
    place: Range<usize>,
}

/// A piece of a file: two sizes of 2 bytes, then what is stored. It is compressed if that is
/// shorter.
struct Block<'a> {
    size: usize,
    stored: &'a [u8],
}

struct Blocks<'a>(Fields<'a>);

impl<'a> Iterator for Blocks<'a> {
    type Item = Result<Block<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        (!self.0 .0.is_empty()).then(|| {
            let size = usize::from(self.0.u16()?);
            let stored_size = usize::from(self.0.u16()?);
            let stored = self.0.take(stored_size)?;
            Ok(Block { size, stored })
        })
    }
}

impl<B: AsRef<[u8]>> Backup<B> {
    pub(in crate::data_model) fn open(part: B) -> Result<Self> {
        let places = stored_places(part.as_ref())?;
        let log_place = places.get(LOG).ok_or(ModelFault::Archive)?;
        let log = list_xml(slice(part.as_ref(), log_place)?)?;
        let roots = records(&log, b"BackupLog", [b"ServerRoot"])?;

        let mut files = Vec::new();
        for [path, name] in records(&log, b"BackupFile", [b"Path", b"StoragePath"])? {
            let place = places.get(&name).ok_or(ModelFault::Archive)?.clone();
            slice(part.as_ref(), &place)?;
            files.push(StoredFile { path, place });
        }
        Ok(Self {
            part,
            files,
            is_from_sheetwrite: roots.first().is_some_and(|[root]| root == SERVER_ROOT),
        })
    }

    pub(in crate::data_model) fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|file| file.path.as_str())
    }

    /// `others` are the bytes of other files that the caller holds.
    pub(in crate::data_model) fn unpack(
        &self,
        index: usize,
        limits: &Limits,
        others: u64,
    ) -> Result<Vec<u8>> {
        let file = self.files.get(index).ok_or(ModelFault::MissingFile)?;
        unpack_blocks(slice(self.part.as_ref(), &file.place)?, limits, others)
            .map_err(|error| error.at(&file.path, None))
    }
}

fn unpack_blocks(stored: &[u8], limits: &Limits, others: u64) -> Result<Vec<u8>> {
    let mut size = 0;
    for block in Blocks(Fields(stored)) {
        size += block?.size;
    }
    limits.check(u64_from_usize(size), others)?;

    let mut content = Vec::new();
    content.try_reserve_exact(size)?;
    for read in Blocks(Fields(stored)) {
        let block = read?;
        if block.stored.len() == block.size {
            content.extend_from_slice(block.stored);
        } else {
            decompress(block.stored, block.size, &mut content)?;
        }
    }

    Ok(content)
}

/// Where each file is, by the name that the directory gives it.
type StoredPlaces = FxHashMap<String, Range<usize>>;

fn stored_places(part: &[u8]) -> Result<StoredPlaces> {
    let header = part.get(..PAGE_BYTES).ok_or(ModelFault::Archive)?;
    let sizes = records(
        &list_xml(header)?,
        b"BackupLog",
        [b"m_cbOffsetHeader", b"DataSize"],
    )?;
    let [directory_offset, directory_size] = sizes.first().ok_or(ModelFault::Archive)?;
    let directory = list_xml(slice(part, &place(directory_offset, directory_size)?)?)?;

    let mut places = StoredPlaces::default();
    for [name, offset, size] in records(&directory, b"BackupFile", DIRECTORY_FIELDS)? {
        let mut content = place(&offset, &size)?;
        content.end = content
            .end
            .checked_sub(CHECKSUM_BYTES)
            .filter(|end| *end >= content.start)
            .ok_or(ModelFault::Archive)?;
        places.insert(name, content);
    }

    Ok(places)
}

pub(super) fn slice<'a>(part: &'a [u8], place: &Range<usize>) -> Result<&'a [u8]> {
    part.get(place.clone())
        .ok_or_else(|| ModelFault::Archive.into())
}

#[expect(
    clippy::map_err_ignore,
    reason = "the fault already says that a place is wrong"
)]
pub(super) fn place(offset: &str, size: &str) -> Result<Range<usize>> {
    let number = |digits: &str| digits.parse::<u64>().map_err(|_| ModelFault::Archive);
    let start = number(offset)?;
    let end = start
        .checked_add(number(size)?)
        .ok_or(ModelFault::Archive)?;
    Ok(usize_from_u64(start)..usize_from_u64(end))
}

fn list_xml(bytes: &[u8]) -> Result<String> {
    split_list(bytes).map(|(_, xml)| xml)
}

/// What stands before the XML of a list, such as a signature, and the XML. The list is UTF-16 and
/// can have zeros after it.
pub(super) fn split_list(bytes: &[u8]) -> Result<(String, String)> {
    let mut text = text_from_utf16(bytes.as_chunks().0.iter().copied());
    let ends = text.find('<').zip(text.rfind('>'));
    let (start, end) = ends
        .filter(|(start, end)| start < end)
        .ok_or(ModelFault::Archive)?;
    text.truncate(end + 1);
    let xml = text.split_off(start);
    Ok((text, xml))
}

/// The texts of `fields` in each element `record`, empty for a field it lacks.
pub(super) fn records<const COUNT: usize>(
    xml: &str,
    record: &[u8],
    fields: [&[u8]; COUNT],
) -> Result<Vec<[String; COUNT]>> {
    let mut reader = XmlReader::new(xml.as_bytes(), LISTS);
    let mut found: Vec<[String; COUNT]> = Vec::new();
    loop {
        match reader.next_token()? {
            Token::Start(tag) if tag.local_name() == record => {
                found.push(std::array::from_fn(|_| String::new()));
            }
            Token::Start(tag) => {
                let field = fields.iter().position(|field| *field == tag.local_name());
                if let Some((index, last)) = field.zip(found.last_mut()) {
                    reader.read_text(&mut last[index])?;
                }
            }
            Token::End | Token::Text(_) => {}
            Token::Finish => return Ok(found),
        }
    }
}
