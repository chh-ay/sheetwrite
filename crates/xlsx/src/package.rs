mod content_types;
pub(crate) mod relationships;
pub(crate) mod sealed;

use std::fmt;
use std::io::{Read, Seek, Write};

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::ContentId;

use self::content_types::ContentTypes;
use self::relationships::{
    parse_relationships, relationships_part_name, NewRelationships, Relationship, Target,
};
use crate::error::{Error, PackageFault, Result, XmlFault, ZipFault};
use crate::input::Input;
use crate::limits::Limits;
use crate::part_name::{check_part_name, encode_part_name};
use crate::xml::reader::XmlReader;
use crate::xml::writer::OpenTag;
use crate::zip::reader::{Archive, PartReader};
use crate::zip::rewriter::{rewrite, PartChange};
use crate::zip::writer::{ArchiveWriter, DeflatedBytes, EntryWriter};

/// Not a part, so its brackets are not percent-encoded.
pub(crate) const CONTENT_TYPES_ENTRY: &str = "[Content_Types].xml";
const CONTENT_TYPES_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS_CONTENT_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";

/// An open `.xlsx` file. It holds the archive's directory, never the file.
pub struct PackageReader<F> {
    archive: Archive<F>,
    /// Read when somebody first asks.
    content_types: Option<ContentTypes>,
}

impl<F: Read + Seek> PackageReader<F> {
    pub fn open(file: F, limits: &Limits) -> Result<Self> {
        Ok(Self {
            archive: Archive::open(file, limits)?,
            content_types: None,
        })
    }

    pub fn part_names(&self) -> impl Iterator<Item = &str> {
        self.archive.part_names()
    }

    /// A part's name as the archive spells it.
    fn own_name(&self, name: &str) -> Option<&str> {
        self.archive.own_name(name)
    }

    fn content_type(&mut self, part: &str) -> Result<Option<String>> {
        let types = match self.content_types.take() {
            Some(known) => known,
            None => ContentTypes::read(self.xml(CONTENT_TYPES_ENTRY)?)?,
        };

        let content_type = types.of(part).map(str::to_owned);
        self.content_types = Some(types);
        Ok(content_type)
    }

    /// Reads the bytes of a part. Names compare without regard to ASCII case.
    pub fn part(&mut self, name: &str) -> Result<PartReader<'_, F>> {
        self.archive
            .part(name)?
            .ok_or_else(|| Error::from(PackageFault::MissingPart).at(name, None))
    }

    pub fn xml(&mut self, name: &str) -> Result<XmlReader<PartReader<'_, F>>> {
        Ok(XmlReader::new(self.part(name)?, name))
    }

    /// The whole part as text, such as XML to be changed.
    pub(crate) fn text(&mut self, name: &str) -> Result<String> {
        const CHUNK_BYTES: usize = 64 * 1024;

        let mut part = self.part(name)?;
        let mut bytes = Vec::new();
        loop {
            let read_end = bytes.len();
            bytes.resize(read_end + CHUNK_BYTES, 0);
            let count = part.read(&mut bytes[read_end..])?;
            bytes.truncate(read_end + count);
            if count == 0 {
                break;
            }
        }

        #[expect(clippy::map_err_ignore, reason = "the fault says the same")]
        let text =
            String::from_utf8(bytes).map_err(|_| Error::from(XmlFault::Encoding).at(name, None));
        text
    }

    /// Writes the archive with other parts, by their names in lower case. The rest is copied byte
    /// for byte.
    pub(crate) fn write_with<W: Write>(
        &mut self,
        changes: &FxHashMap<String, PartChange>,
        output: W,
    ) -> Result<W> {
        rewrite(&mut self.archive, changes, output)
    }

    /// What the part `source` refers to; an empty name stands for the package itself.
    pub fn relationships(&mut self, source: &str) -> Result<Vec<Relationship>> {
        let name = relationships_part_name(source);
        match self.archive.part(&name)? {
            Some(part) => parse_relationships(XmlReader::new(part, &name), source),
            None => Ok(Vec::new()),
        }
    }
}

impl<F> fmt::Debug for PackageReader<F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PackageReader")
            .finish_non_exhaustive()
    }
}

/// An `.xlsx` file between two parts. It is written front to back, so `W` can be a stream.
pub struct PackageWriter<W> {
    archive: ArchiveWriter<W>,
    contents: Contents,
}

struct Contents {
    types: Vec<PartType>,
    /// In small letters, because names that differ only there are the same.
    names: FxHashSet<String>,
    /// Names of parts that come later, spelled as in `names`.
    claimed_names: FxHashSet<String>,
    /// By the start of a name.
    last_numbers: FxHashMap<&'static str, u32>,
    /// The names of the images that the file has.
    images: FxHashMap<ContentId, String>,
    relationships: NewRelationships,
    needed_parts: FxHashSet<String>,
}

/// A name that no other part of the file can take any more.
#[must_use = "the part has to be written"]
pub(crate) struct PartName(String);

impl PartName {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

struct PartType {
    part: String,
    content_type: String,
}

pub struct NewPart<W> {
    entry: EntryWriter<W>,
    name: String,
    relationships: NewRelationships,
    contents: Contents,
}

impl<W: Write> PackageWriter<W> {
    pub fn new(output: W) -> Self {
        Self::with_limits(output, Limits::default())
    }

    pub fn with_limits(output: W, limits: Limits) -> Self {
        Self {
            archive: ArchiveWriter::new(output, limits),
            contents: Contents {
                types: Vec::new(),
                names: FxHashSet::default(),
                claimed_names: FxHashSet::default(),
                last_numbers: FxHashMap::default(),
                images: FxHashMap::default(),
                relationships: NewRelationships::default(),
                needed_parts: FxHashSet::default(),
            },
        }
    }

    /// Relates the package itself to `target`, as it is to its workbook. `kind` is a URI.
    pub fn relate(&mut self, kind: &str, target: Target) -> Result<()> {
        self.contents.relationships.add(kind, target)?;
        Ok(())
    }

    /// For a part that had this name in another file.
    pub(crate) fn claim_free_name(&mut self, wanted: &str) -> PartName {
        self.contents.claim_free_name(wanted)
    }

    /// Such as `xl/charts/chart3.xml` for the third part with this start and end.
    pub(crate) fn claim_numbered_name(&mut self, stem: &'static str, extension: &str) -> PartName {
        self.contents.claim_numbered_name(stem, extension)
    }

    pub(crate) fn start_claimed(
        mut self,
        name: PartName,
        content_type: &str,
    ) -> Result<NewPart<W>> {
        self.contents
            .claimed_names
            .remove(&name.0.to_ascii_lowercase());
        self.start_part(&name.0, content_type)
    }

    /// Excel opens no file with a part name outside ASCII, so such a name is refused.
    pub fn start_part(mut self, name: &str, content_type: &str) -> Result<NewPart<W>> {
        check_part_name(name).map_err(|error| error.at(name, None))?;
        let is_free = self.contents.is_free(name);
        if !name.is_ascii() || !is_free {
            return Err(Error::from(ZipFault::Name).at(name, None));
        }

        self.contents.names.insert(name.to_ascii_lowercase());
        self.contents.types.push(PartType {
            part: name.to_owned(),
            content_type: content_type.to_owned(),
        });

        Ok(NewPart {
            entry: self.archive.start(encode_part_name(name))?,
            name: name.to_owned(),
            relationships: NewRelationships::default(),
            contents: self.contents,
        })
    }

    /// Fails when something refers to a part that wasn't written.
    pub fn finish(mut self) -> Result<W> {
        self.contents.need(None);
        let mut needed = self.contents.needed_parts.iter();
        if let Some(missing) = needed.find(|name| !self.contents.names.contains(*name)) {
            return Err(Error::from(PackageFault::MissingPart).at(missing, None));
        }

        let types = self.contents.types_xml();
        write_relationships(self.archive, "", &self.contents.relationships)
            .and_then(|archive| write_entry(archive, CONTENT_TYPES_ENTRY.to_owned(), &types))?
            .finish()
    }
}

impl<W: Write> NewPart<W> {
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.entry.write(bytes)
    }

    pub fn write_deflated(&mut self, bytes: DeflatedBytes<'_>) -> Result<()> {
        self.entry.write_deflated(bytes)
    }

    /// For a part that comes after this one.
    pub(crate) fn claim_numbered_name(&mut self, stem: &'static str, extension: &str) -> PartName {
        self.contents.claim_numbered_name(stem, extension)
    }

    /// Relates this part to `target` and gives the id by which its XML refers to it. `kind` is a
    /// URI.
    pub fn relate(&mut self, kind: &str, target: Target) -> Result<String> {
        self.relationships.add(kind, target)
    }

    /// The same for a part whose XML has its ids already.
    pub fn relate_with_id(&mut self, relationship: Relationship) -> Result<()> {
        self.relationships.add_with_id(relationship)
    }

    pub fn finish(mut self) -> Result<PackageWriter<W>> {
        self.contents.need(Some(&self.relationships));
        let archive = self.entry.finish()?;
        Ok(PackageWriter {
            archive: write_relationships(archive, &self.name, &self.relationships)?,
            contents: self.contents,
        })
    }
}

impl Contents {
    fn is_free(&self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        !self.names.contains(&key) && !self.claimed_names.contains(&key)
    }

    fn claim(&mut self, name: String) -> PartName {
        self.claimed_names.insert(name.to_ascii_lowercase());
        PartName(name)
    }

    fn claim_numbered_name(&mut self, stem: &'static str, extension: &str) -> PartName {
        let mut number = self.last_numbers.get(stem).copied().unwrap_or(0);
        loop {
            number += 1;
            let name = format!("{stem}{number}{extension}");
            if self.is_free(&name) {
                self.last_numbers.insert(stem, number);
                return self.claim(name);
            }
        }
    }

    /// `wanted`, or with a number behind it if another part has that name. Excel refuses names
    /// outside ASCII.
    fn claim_free_name(&mut self, wanted: &str) -> PartName {
        let ascii: String = wanted
            .chars()
            .map(|letter| if letter.is_ascii() { letter } else { '_' })
            .collect();
        if self.is_free(&ascii) {
            return self.claim(ascii);
        }

        let folder_end = ascii.rfind('/').map_or(0, |slash| slash + 1);
        let dot = ascii[folder_end..].rfind('.');
        let (stem, extension) = ascii.split_at(dot.map_or(ascii.len(), |place| folder_end + place));
        let mut number = 2;
        loop {
            let name = format!("{stem}-{number}{extension}");
            if self.is_free(&name) {
                return self.claim(name);
            }
            number += 1;
        }
    }

    /// Without `of_part`, for the package itself.
    fn need(&mut self, of_part: Option<&NewRelationships>) {
        let relationships = of_part.unwrap_or(&self.relationships);
        self.needed_parts
            .extend(relationships.target_parts().map(str::to_ascii_lowercase));
    }

    fn types_xml(&self) -> String {
        let mut xml = String::new();
        let mut list = OpenTag::root(&mut xml, "Types")
            .attribute("xmlns", CONTENT_TYPES_NAMESPACE)
            .content();
        for (extension, kind) in [
            ("rels", RELATIONSHIPS_CONTENT_TYPE),
            ("xml", "application/xml"),
        ] {
            list.child("Default")
                .attribute("Extension", extension)
                .attribute("ContentType", kind);
        }
        for part_type in &self.types {
            let name = format!("/{}", encode_part_name(&part_type.part));
            list.child("Override")
                .attribute("PartName", name.as_str())
                .attribute("ContentType", part_type.content_type.as_str());
        }

        list.end();
        xml
    }
}

fn write_relationships<W: Write>(
    archive: ArchiveWriter<W>,
    source: &str,
    relationships: &NewRelationships,
) -> Result<ArchiveWriter<W>> {
    match relationships.xml() {
        Some(xml) => {
            let name = encode_part_name(&relationships_part_name(source));
            write_entry(archive, name, &xml)
        }
        None => Ok(archive),
    }
}

fn write_entry<W: Write>(
    archive: ArchiveWriter<W>,
    name: String,
    xml: &str,
) -> Result<ArchiveWriter<W>> {
    let mut entry = archive.start(name)?;
    entry.write(xml.as_bytes())?;
    entry.finish()
}

impl<W> fmt::Debug for PackageWriter<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PackageWriter")
            .finish_non_exhaustive()
    }
}

impl<W> fmt::Debug for NewPart<W> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewPart")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
