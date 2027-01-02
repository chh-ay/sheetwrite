pub(crate) mod parts;
pub(crate) mod relationships;

use std::fmt;
use std::io::{Read, Seek, Write};

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_zip::{ArchiveWriter, DeflatedBytes, EntryWriter, Limits};

use self::parts::{PartChange, PartReader, Parts};
use self::relationships::{
    parse_relationships, relationships_part_name, NewRelationships, Relationship, Target,
};
use crate::error::{Error, PackageFault, Result, XmlFault};
use crate::input::Input;
use crate::part_name::{check_part_name, encode_part_name};
use crate::xml::reader::XmlReader;
use crate::xml::writer::OpenTag;

/// Not a part, so its brackets are not percent-encoded.
pub(crate) const CONTENT_TYPES_ENTRY: &str = "[Content_Types].xml";
const CONTENT_TYPES_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS_CONTENT_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";

/// An open `.xlsx` file. It holds the archive's directory, never the file.
pub struct PackageReader<F> {
    parts: Parts<F>,
}

impl<F: Read + Seek> PackageReader<F> {
    pub fn open(file: F, limits: &Limits) -> Result<Self> {
        Ok(Self {
            parts: Parts::open(file, limits)?,
        })
    }

    pub fn part_names(&self) -> impl Iterator<Item = &str> {
        self.parts.names()
    }

    /// Reads the bytes of a part. Names compare without regard to ASCII case.
    pub fn part(&mut self, name: &str) -> Result<PartReader<'_, F>> {
        self.parts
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
        self.parts.rewrite(changes, output)
    }

    /// What the part `source` refers to; an empty name stands for the package itself.
    pub fn relationships(&mut self, source: &str) -> Result<Vec<Relationship>> {
        let name = relationships_part_name(source);
        match self.parts.part(&name)? {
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
    relationships: NewRelationships,
    needed_parts: FxHashSet<String>,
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

    /// Excel opens no file with a part name outside ASCII, so such a name is refused.
    pub fn start_part(mut self, name: &str, content_type: &str) -> Result<NewPart<W>> {
        check_part_name(name).map_err(|error| error.at(name, None))?;
        if !name.is_ascii() {
            return Err(Error::from(PackageFault::PartName).at(name, None));
        }
        self.contents.take_name(name)?;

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
        let of_package = std::mem::take(&mut self.contents.relationships);
        let archive = self
            .contents
            .write_relationships(self.archive, "", &of_package)?;
        let whole = write_entry(archive, CONTENT_TYPES_ENTRY.to_owned(), &types)?;
        Ok(whole.finish()?)
    }
}

impl<W: Write> NewPart<W> {
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        Ok(self.entry.write(bytes)?)
    }

    pub fn write_deflated(&mut self, bytes: DeflatedBytes<'_>) -> Result<()> {
        Ok(self.entry.write_deflated(bytes)?)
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
            archive: self
                .contents
                .write_relationships(archive, &self.name, &self.relationships)?,
            contents: self.contents,
        })
    }
}

impl Contents {
    fn take_name(&mut self, name: &str) -> Result<()> {
        if self.names.insert(name.to_ascii_lowercase()) {
            Ok(())
        } else {
            Err(Error::from(PackageFault::PartName).at(name, None))
        }
    }

    fn write_relationships<W: Write>(
        &mut self,
        archive: ArchiveWriter<W>,
        source: &str,
        relationships: &NewRelationships,
    ) -> Result<ArchiveWriter<W>> {
        let Some(xml) = relationships.xml() else {
            return Ok(archive);
        };

        let name = relationships_part_name(source);
        self.take_name(&name)?;
        write_entry(archive, encode_part_name(&name), &xml)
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

fn write_entry<W: Write>(
    archive: ArchiveWriter<W>,
    name: String,
    xml: &str,
) -> Result<ArchiveWriter<W>> {
    let mut entry = archive.start(name)?;
    entry.write(xml.as_bytes())?;
    Ok(entry.finish()?)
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
