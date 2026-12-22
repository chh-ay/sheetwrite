//! Opens a workbook package: reads the workbook part and its relationships,
//! then hands out one streamed reader per sheet.

use super::external::{read_link, ExternalBook};
use super::{CopiedPart, SheetEntry, SheetInfo, Visibility, Workbook, WorkbookFields};
use crate::convert::usize_from_u32;
use crate::error::{FormatFault, Limit, Result, ZipFault};
use crate::io::{Input, RandomAccess};
use crate::limits::Limits;
use crate::opc::{read_relationships, relationships_part, Relationship};
use crate::record::{read_root, Namespaces};
use crate::sheet::reader::SheetReader;
use crate::strings::SharedStrings;
use crate::styles::StylesPart;
use crate::xml::reader::XmlReader;
use crate::zip::reader::{Archive, EntryReader, Inflation};

/// The reader of one part of an open workbook, inflated through the archive's buffers.
pub type PartReader<'a, R> = EntryReader<&'a mut R, &'a mut Inflation>;

/// The reader of one sheet of an open workbook.
pub type PartSheetReader<'a, R> = SheetReader<PartReader<'a, R>>;

/// An open workbook: its sheet list and names, and access to each part's stream.
#[derive(Debug)]
pub struct WorkbookReader<R> {
    archive: Archive<R>,
    limits: Limits,
    workbook: Workbook,
    /// For each sheet, the entry of its worksheet part; `None` for a chart or macro sheet.
    sheet_entries: Vec<Option<usize>>,
    /// For each `<externalReference>`, the entry of its link part, if the package has it.
    link_entries: Vec<Option<usize>>,
    relationships: Vec<Relationship>,
}

impl<R: RandomAccess> WorkbookReader<R> {
    /// Opens the package in `file` and reads its workbook part.
    pub fn open(file: R, limits: Limits) -> Result<Self> {
        let mut archive = Archive::open(file, &limits)?;
        let package = read_part_relationships(&mut archive, "", &limits)?;
        let office_document = package
            .iter()
            .find(|relationship| relationship.is("officeDocument"))
            .ok_or(FormatFault::Relationship)?;
        let part = office_document.target.as_str();
        let relationships = read_part_relationships(&mut archive, part, &limits)?;

        let entry = archive.find(part).ok_or(ZipFault::MissingPart)?;
        let mut xml = XmlReader::new(archive.read(entry)?, part, &limits);
        let (namespaces, listed) =
            read_workbook(&mut xml, &limits).map_err(|error| xml.locate(error))?;

        let link_entries = listed
            .external_references
            .iter()
            .map(|reference| {
                let id = reference.relationship.as_deref().unwrap_or_default();
                let related = relationships
                    .iter()
                    .find(|relationship| relationship.id == id);
                related
                    .filter(|relationship| relationship.is("externalLink"))
                    .and_then(|relationship| archive.find(&relationship.target))
            })
            .collect();
        let mut sheets = Vec::with_capacity(listed.sheets.len());
        let mut sheet_entries = Vec::with_capacity(listed.sheets.len());
        for sheet in listed.sheets {
            let (info, relationship_id) = listed_sheet(sheet)?;
            let relationship = relationships
                .iter()
                .find(|relationship| relationship.id == relationship_id)
                .ok_or(FormatFault::Relationship)?;
            let worksheet = relationship.is("worksheet");
            let entry = archive.find(&relationship.target);
            if worksheet && entry.is_none() {
                return Err(ZipFault::MissingPart.into());
            }
            sheet_entries.push(entry.filter(|_| worksheet));
            sheets.push(info);
        }
        let workbook = Workbook {
            namespaces,
            properties: listed.properties,
            sheets,
            defined_names: listed.defined_names,
        };
        Ok(Self {
            archive,
            limits,
            workbook,
            sheet_entries,
            link_entries,
            relationships,
        })
    }

    /// The linked workbooks, in the order formulas number them from 1
    /// (`[1]Annual!C10`); `None` for a link that is not to a workbook, such
    /// as a DDE link, or whose part is missing.
    pub fn external_links(&mut self) -> Result<Vec<Option<ExternalBook>>> {
        let mut books = Vec::with_capacity(self.link_entries.len());
        for &listed in &self.link_entries {
            let Some(entry) = listed else {
                books.push(None);
                continue;
            };
            let part = self.archive.entries()[entry].name().to_owned();
            let relationships = read_part_relationships(&mut self.archive, &part, &self.limits)?;
            let mut xml = XmlReader::new(self.archive.read(entry)?, &part, &self.limits);
            let book = read_link(&mut xml, &relationships, &self.limits)
                .map_err(|error| xml.locate(error))?;
            books.push(book);
        }
        Ok(books)
    }

    /// The sheet list, the defined names and the date system.
    #[must_use]
    pub const fn workbook(&self) -> &Workbook {
        &self.workbook
    }

    /// Streams the cells of the sheet at `index` of the sheet list; `None`
    /// for a sheet without cells, such as a chart sheet.
    pub fn sheet(&mut self, index: u32) -> Result<Option<PartSheetReader<'_, R>>> {
        let listed = self.sheet_entries.get(usize_from_u32(index));
        let Some(entry) = *listed.ok_or(FormatFault::Reference)? else {
            return Ok(None);
        };
        let part = self.archive.entries()[entry].name().to_owned();
        let input = self.archive.read(entry)?;
        Ok(Some(SheetReader::new(input, &part, &self.limits)))
    }

    /// Reads the shared strings table; empty when the workbook has none.
    pub fn shared_strings(&mut self) -> Result<SharedStrings> {
        match self.related_entry("sharedStrings") {
            Some(entry) => {
                let part = self.archive.entries()[entry].name().to_owned();
                SharedStrings::read(self.archive.read(entry)?, &part, &self.limits)
            }
            None => Ok(SharedStrings::default()),
        }
    }

    /// Reads the styles part; `None` when the workbook has none.
    pub fn styles(&mut self) -> Result<Option<StylesPart>> {
        let Some(entry) = self.related_entry("styles") else {
            return Ok(None);
        };
        let part = self.archive.entries()[entry].name().to_owned();
        StylesPart::read(self.archive.read(entry)?, &part, &self.limits).map(Some)
    }

    /// Streams the bytes of a part this crate copies and does not read.
    pub fn copied_part(&mut self, part: CopiedPart) -> Result<Option<PartReader<'_, R>>> {
        let name = match part {
            CopiedPart::Styles => "styles",
            CopiedPart::Theme => "theme",
        };
        match self.related_entry(name) {
            Some(entry) => self.archive.read(entry).map(Some),
            None => Ok(None),
        }
    }

    /// The entry of the part the workbook relates to as `name`.
    fn related_entry(&self, name: &str) -> Option<usize> {
        let relationship = self
            .relationships
            .iter()
            .find(|relationship| relationship.is(name))?;
        self.archive.find(&relationship.target)
    }
}

/// The relationships of `source_part`, or none when it has no `.rels` part.
fn read_part_relationships<R: RandomAccess>(
    archive: &mut Archive<R>,
    source_part: &str,
    limits: &Limits,
) -> Result<Vec<Relationship>> {
    let part = relationships_part(source_part);
    match archive.find(&part) {
        Some(entry) => read_relationships(archive.read(entry)?, &part, source_part, limits),
        None => Ok(Vec::new()),
    }
}

/// Reads the workbook part and checks it against the limits. Every sheet and
/// every defined name must have a name.
fn read_workbook<I: Input>(
    xml: &mut XmlReader<I>,
    limits: &Limits,
) -> Result<(Namespaces, WorkbookFields)> {
    let mut fields = WorkbookFields::default();
    let namespaces = read_root("workbook", &mut fields, xml)?;
    let sheets_max = usize_from_u32(limits.sheets_max);
    if fields.sheets.len() > sheets_max || fields.external_references.len() > sheets_max {
        return Err(Limit::Sheets.into());
    }
    if fields.defined_names.len() > usize_from_u32(limits.defined_names_max) {
        return Err(Limit::DefinedNames.into());
    }
    let unnamed = |name: &Option<String>| name.as_ref().is_none_or(String::is_empty);
    if fields
        .defined_names
        .iter()
        .any(|defined| unnamed(&defined.name))
    {
        return Err(FormatFault::Attribute.into());
    }
    Ok((namespaces, fields))
}

/// The sheet a `<sheet>` lists, and the id of the relationship to its part.
fn listed_sheet(entry: SheetEntry) -> Result<(SheetInfo, String)> {
    let (Some(name), Some(relationship)) = (entry.name, entry.relationship) else {
        return Err(FormatFault::Attribute.into());
    };
    let visibility = match entry.state.as_deref() {
        Some("hidden") => Visibility::Hidden,
        Some("veryHidden") => Visibility::VeryHidden,
        Some(_) | None => Visibility::Visible,
    };
    Ok((SheetInfo { name, visibility }, relationship))
}
