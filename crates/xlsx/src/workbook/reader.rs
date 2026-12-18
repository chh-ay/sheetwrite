//! Opens a workbook package: reads the workbook part and its relationships,
//! then hands out one streamed reader per sheet.

use super::external::{read_link, ExternalBook};
use super::{CopiedPart, DefinedName, SheetInfo, Visibility, Workbook};
use crate::convert::usize_from_u32;
use crate::error::{FormatFault, Limit, Result, ZipFault};
use crate::io::{Input, RandomAccess};
use crate::limits::Limits;
use crate::number::parse_index;
use crate::opc::{attribute_text, read_relationships, relationships_part, Relationship};
use crate::schema::MAIN_NAMESPACES;
use crate::sheet::reader::SheetReader;
use crate::strings::SharedStrings;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name, Attributes};
use crate::xml::text::{decode_escapes, decode_text, push_utf8};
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

/// A sheet of the workbook part before its relationship is resolved.
struct ListedSheet {
    info: SheetInfo,
    relationship_id: String,
}

/// What the workbook part lists, before its relationships are resolved.
#[derive(Default)]
struct Listed {
    sheets: Vec<ListedSheet>,
    /// The `r:id` of each `<externalReference>`, in order.
    links: Vec<String>,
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
        let mut workbook = Workbook::default();
        let listed =
            read_workbook(&mut xml, &mut workbook, &limits).map_err(|error| xml.locate(error))?;

        let link_entries = listed
            .links
            .iter()
            .map(|id| {
                let related = relationships
                    .iter()
                    .find(|relationship| relationship.id == *id);
                related
                    .filter(|relationship| relationship.is("externalLink"))
                    .and_then(|relationship| archive.find(&relationship.target))
            })
            .collect();
        let mut sheet_entries = Vec::with_capacity(listed.sheets.len());
        for sheet in listed.sheets {
            let relationship = relationships
                .iter()
                .find(|relationship| relationship.id == sheet.relationship_id)
                .ok_or(FormatFault::Relationship)?;
            let worksheet = relationship.is("worksheet");
            let entry = archive.find(&relationship.target);
            if worksheet && entry.is_none() {
                return Err(ZipFault::MissingPart.into());
            }
            sheet_entries.push(entry.filter(|_| worksheet));
            workbook.sheets.push(sheet.info);
        }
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

/// The element the workbook reader is inside.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Document,
    Workbook,
    Sheets,
    ExternalReferences,
    DefinedNames,
    DefinedName,
}

fn read_workbook<I: Input>(
    xml: &mut XmlReader<I>,
    workbook: &mut Workbook,
    limits: &Limits,
) -> Result<Listed> {
    let mut place = Place::Document;
    let mut listed = Listed::default();
    loop {
        let token = xml.next()?;
        let (name, raw) = match token {
            Token::Start { name } => (xml.bytes(name), xml.attributes()),
            Token::End => {
                place = close(place, xml.depth(), workbook);
                continue;
            }
            Token::Text(span) => {
                if let Some(formula) = open_formula(place, workbook) {
                    decode_text(xml.bytes(span), formula)?;
                }
                continue;
            }
            Token::Literal(span) => {
                if let Some(formula) = open_formula(place, workbook) {
                    push_utf8(xml.bytes(span), formula)?;
                }
                continue;
            }
            Token::Finish => return Ok(listed),
        };
        match (place, xml.depth(), local_name(name)) {
            (Place::Document, _, b"workbook")
                if declares_namespace(name, raw.clone(), MAIN_NAMESPACES) =>
            {
                place = Place::Workbook;
            }
            (Place::Document, ..) => return Err(FormatFault::Root.into()),
            (Place::Workbook, 2, b"workbookPr") => workbook.date_1904 = parse_date_1904(raw),
            (Place::Workbook, 2, b"sheets") => place = Place::Sheets,
            (Place::Workbook, 2, b"externalReferences") => place = Place::ExternalReferences,
            (Place::ExternalReferences, 3, b"externalReference") => {
                if listed.links.len() >= usize_from_u32(limits.sheets_max) {
                    return Err(Limit::Sheets.into());
                }
                let id = raw
                    .clone()
                    .find(|attribute| local_name(attribute.name) == b"id");
                listed.links.push(match id {
                    Some(attribute) => attribute_text(attribute.value)?,
                    None => String::new(),
                });
            }
            (Place::Workbook, 2, b"definedNames") => place = Place::DefinedNames,
            (Place::Sheets, 3, b"sheet") => {
                if listed.sheets.len() >= usize_from_u32(limits.sheets_max) {
                    return Err(Limit::Sheets.into());
                }
                listed.sheets.push(parse_sheet(raw)?);
            }
            (Place::DefinedNames, 3, b"definedName") => {
                if workbook.defined_names.len() >= usize_from_u32(limits.defined_names_max) {
                    return Err(Limit::DefinedNames.into());
                }
                workbook.defined_names.push(parse_defined_name(raw)?);
                place = Place::DefinedName;
            }
            _ => {}
        }
    }
}

/// The formula text of the `<definedName>` the reader is inside, if it is inside one.
fn open_formula(place: Place, workbook: &mut Workbook) -> Option<&mut String> {
    let defined = workbook.defined_names.last_mut()?;
    (place == Place::DefinedName).then_some(&mut defined.formula)
}

/// The place after an end tag left the reader `depth` elements deep.
fn close(place: Place, depth: usize, workbook: &mut Workbook) -> Place {
    match (place, depth) {
        (Place::DefinedName, 2) => {
            if let Some(defined) = workbook.defined_names.last_mut() {
                decode_escapes(&mut defined.formula, 0);
            }
            Place::DefinedNames
        }
        (Place::Sheets | Place::ExternalReferences | Place::DefinedNames, 1) => Place::Workbook,
        (Place::Workbook, 0) => Place::Document,
        (inside, _) => inside,
    }
}

fn parse_date_1904(mut attributes: Attributes<'_>) -> bool {
    let written = attributes.find(|attribute| attribute.name == b"date1904");
    written.is_some_and(|attribute| {
        attribute.value == b"1" || attribute.value.eq_ignore_ascii_case(b"true")
    })
}

fn parse_sheet(attributes: Attributes<'_>) -> Result<ListedSheet> {
    let (mut written_name, mut written_id) = (None, None);
    let mut visibility = Visibility::Visible;
    for attribute in attributes {
        let value = attribute.value;
        match attribute.name {
            b"name" => written_name = Some(attribute_text(value)?),
            b"state" => {
                visibility = match value {
                    b"hidden" => Visibility::Hidden,
                    b"veryHidden" => Visibility::VeryHidden,
                    _ => Visibility::Visible,
                };
            }
            b"sheetId" => {}
            qualified if local_name(qualified) == b"id" => {
                written_id = Some(attribute_text(value)?);
            }
            _ => {}
        }
    }
    let (Some(name), Some(relationship_id)) = (written_name, written_id) else {
        return Err(FormatFault::Attribute.into());
    };
    Ok(ListedSheet {
        info: SheetInfo { name, visibility },
        relationship_id,
    })
}

fn parse_defined_name(attributes: Attributes<'_>) -> Result<DefinedName> {
    let mut defined = DefinedName {
        name: String::new(),
        formula: String::new(),
        sheet: None,
        hidden: false,
    };
    for attribute in attributes {
        let value = attribute.value;
        match attribute.name {
            b"name" => defined.name = attribute_text(value)?,
            b"localSheetId" => {
                defined.sheet = Some(parse_index(value).ok_or(FormatFault::Attribute)?);
            }
            b"hidden" => defined.hidden = value == b"1" || value.eq_ignore_ascii_case(b"true"),
            _ => {}
        }
    }
    if defined.name.is_empty() {
        return Err(FormatFault::Attribute.into());
    }
    Ok(defined)
}
