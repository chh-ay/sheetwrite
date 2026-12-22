use std::io::{Read, Seek};

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::Style;

use crate::date_system::DateSystem;
use crate::defined_names::{DefinedName, DefinedNames};
use crate::error::{Error, PackageFault, Result, SheetFault};
use crate::input::Input;
use crate::limits::Limits;
use crate::linked_workbooks::LinkedWorkbook;
use crate::package::relationships::{Relationship, Target};
use crate::package::PackageReader;
use crate::problem::{Problem, Problems};
use crate::rich_errors::{RichErrors, RichValueKinds, RichValues};
use crate::shared_strings::SharedStrings;
use crate::sheet::{Shared, SheetReader};
use crate::skipped::{Skipped, SkippedList};
use crate::spreadsheet::{check_root, relationship_id};
use crate::styles::{Palette, Styles};
use crate::tables::Table;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::zip::reader::PartReader;

/// The second is that of files saved as "Strict Open XML", the third that of newer parts.
const RELATIONSHIPS: [&str; 3] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/",
    "http://purl.oclc.org/ooxml/officeDocument/relationships/",
    "http://schemas.microsoft.com/office/2017/06/relationships/",
];

pub type PartSheetReader<'a, F> = SheetReader<'a, PartReader<'a, F>>;

/// An open workbook. Everything but the cells is read; the cells follow one sheet at a time, in
/// any order.
#[derive(Debug)]
pub struct WorkbookReader<F> {
    package: PackageReader<F>,
    sheets: Vec<Sheet>,
    date_system: DateSystem,
    strings: SharedStrings,
    rich_errors: RichErrors,
    styles: Styles,
    names: Vec<DefinedName>,
    tables: Vec<Table>,
    linked_workbooks: Vec<Option<LinkedWorkbook>>,
    problems: Problems,
    skipped: SkippedList,
    keeps_sheet_markup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub name: String,
    pub visibility: Visibility,
    /// `None` for a sheet without cells, such as a chart sheet.
    part: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    Hidden,
    /// Hidden from Excel's Unhide dialog too.
    VeryHidden,
}

impl<F: Read + Seek> WorkbookReader<F> {
    pub fn open(file: F, limits: &Limits) -> Result<Self> {
        Self::open_family(file, limits)
    }

    /// Apart, or the browser's build puts the whole import into one function.
    #[inline(never)]
    fn open_family(file: F, limits: &Limits) -> Result<Self> {
        let mut package = PackageReader::open(file, limits)?;
        let main_part = related_part(&package.relationships("")?, "officeDocument")
            .ok_or(PackageFault::Relationship)?
            .to_owned();
        let relationships = package.relationships(&main_part)?;

        let mut xml = package.xml(&main_part)?;
        let mut listed = Listed::read(&mut xml, &relationships)?;

        let strings_part = related_part(&relationships, "sharedStrings");
        let styles_part = related_part(&relationships, "styles");
        let sheet_parts = listed
            .sheets
            .iter()
            .filter_map(|sheet| sheet.part.as_deref());
        let read_parts: FxHashSet<String> = sheet_parts
            .chain(strings_part)
            .chain(styles_part)
            .chain([main_part.as_str()])
            .map(str::to_ascii_lowercase)
            .collect();
        for name in package.part_names() {
            if !read_parts.contains(&name.to_ascii_lowercase()) {
                listed.skipped.add_part(name);
            }
        }

        let strings = match strings_part {
            Some(part) => SharedStrings::read(package.xml(part)?)?,
            None => SharedStrings::default(),
        };

        let styles = match styles_part {
            Some(part) => {
                let palette = Palette::read(package.xml(part)?)?;
                Styles::read(package.xml(part)?, &palette)?
            }
            None => Styles::default(),
        };

        let rich_errors = read_rich_errors(&mut package, &relationships)?;
        let mut problems = listed.problems;
        let tables = read_tables(&mut package, &listed.sheets, &listed.names, &mut problems)?;
        let mut linked_workbooks = Vec::new();
        for part in &listed.links {
            let related = package.relationships(part)?;
            let linked = LinkedWorkbook::read(package.xml(part)?, &related, &mut problems)?;
            linked_workbooks.push(linked);
        }

        Ok(Self {
            package,
            sheets: listed.sheets,
            date_system: listed.date_system,
            strings,
            rich_errors,
            styles,
            names: listed.names,
            tables,
            linked_workbooks,
            problems,
            skipped: listed.skipped,
            keeps_sheet_markup: false,
        })
    }

    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    pub const fn date_system(&self) -> DateSystem {
        self.date_system
    }

    pub fn names(&self) -> &[DefinedName] {
        &self.names
    }

    /// The tables of all sheets.
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    /// The workbooks that formulas refer to by number: `[1]` is the first. `None` for a link to a
    /// running program.
    pub fn linked_workbooks(&self) -> &[Option<LinkedWorkbook>] {
        &self.linked_workbooks
    }

    /// What was read outside the sheets but not kept as the file has it.
    pub fn problems(&self) -> impl Iterator<Item = &Problem> {
        let of_texts = self.strings.problems().iter();
        of_texts
            .chain(self.styles.problems())
            .chain(self.problems.as_slice())
    }

    /// How many formats the cells of the workbook choose from.
    pub fn cell_format_count(&self) -> u32 {
        self.styles.cell_format_count()
    }

    /// The format of the cells with style `index`. It is complete: what is unset is off, whatever
    /// the cell's column has.
    pub fn cell_format(&self, index: u32) -> Option<Style> {
        self.styles.cell_format(index)
    }

    /// What conditional formats and table styles change of a cell's format, in the order they refer
    /// to. What is unset stays as the cell has it.
    pub fn format_changes(&self) -> &[Style] {
        self.styles.changes()
    }

    /// What the file holds besides its sheets and nothing reads. Each sheet has its own list.
    pub fn skipped(&self) -> &[Skipped] {
        self.skipped.as_slice()
    }

    /// Sheets opened from now on also give the rest of their part, for a caller that reads what
    /// this crate doesn't. So each part is inflated only once.
    pub const fn keep_sheet_markup(&mut self) {
        self.keeps_sheet_markup = true;
    }

    /// Reads the cells of the sheet at `index` of [`Self::sheets`]. `None` if it has no cells.
    pub fn sheet(&mut self, index: usize) -> Result<Option<PartSheetReader<'_, F>>> {
        let listed = self.sheets.get(index);
        let Some(part) = listed.and_then(|sheet| sheet.part.as_deref()) else {
            return Ok(None);
        };

        let shared = Shared {
            strings: &self.strings,
            rich_errors: &self.rich_errors,
            date_system: self.date_system,
            cell_format_count: self.styles.cell_format_count(),
            keeps_sheet_markup: self.keeps_sheet_markup,
        };

        SheetReader::new(self.package.xml(part)?, shared).map(Some)
    }
}

/// What the lists of sheets and of linked workbooks can still refer to.
struct Unlisted<'a> {
    relationships: FxHashMap<&'a str, &'a Relationship>,
    /// The parts already listed, in lower case.
    listed_parts: FxHashSet<String>,
}

impl<'a> Unlisted<'a> {
    fn new(relationships: &'a [Relationship]) -> Self {
        Self {
            relationships: relationships
                .iter()
                .map(|relationship| (relationship.id.as_str(), relationship))
                .collect(),
            listed_parts: FxHashSet::default(),
        }
    }

    fn take(&mut self, tag: StartTag<'_>) -> Option<&'a Relationship> {
        self.relationships.remove(&*relationship_id(tag)?)
    }

    /// Gives `false` for a part that was listed before. A small file could otherwise list one
    /// large part again and again.
    fn list_part(&mut self, name: &str) -> bool {
        self.listed_parts.insert(name.to_ascii_lowercase())
    }

    fn take_link(&mut self, tag: StartTag<'_>) -> Option<String> {
        let part = part_of(self.take(tag)?, "externalLink")?;
        self.list_part(part).then(|| part.to_owned())
    }
}

#[derive(Default)]
struct Listed {
    sheets: Vec<Sheet>,
    date_system: DateSystem,
    names: Vec<DefinedName>,
    /// The parts of the linked workbooks.
    links: Vec<String>,
    problems: Problems,
    skipped: SkippedList,
}

impl Listed {
    fn read(xml: &mut XmlReader<impl Input>, relationships: &[Relationship]) -> Result<Self> {
        check_root(xml, b"workbook")?;

        let mut unlisted = Unlisted::new(relationships);
        let mut names = DefinedNames::default();
        let mut listed = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"workbookPr" => {
                        listed.date_system = DateSystem::parse(tag);
                        listed.skipped.add_date_system(listed.date_system);
                    }
                    b"sheet" => {
                        let sheet = Sheet::parse(tag, &mut unlisted);
                        listed
                            .sheets
                            .push(sheet.map_err(|error| xml.locate(error))?);
                    }
                    b"externalReference" => {
                        let part = unlisted.take_link(tag).ok_or(SheetFault::Link);
                        listed.links.push(part.map_err(|fault| xml.locate(fault))?);
                    }
                    b"definedName" => {
                        let parsed = DefinedName::parse(tag, &mut listed.problems);
                        let defined = parsed.ok_or_else(|| xml.locate(SheetFault::Name))?;
                        names.read(defined, xml)?;
                    }
                    b"sheets" | b"externalReferences" | b"definedNames" => {}
                    _ => {
                        let rest = listed.skipped.add_workbook_element(tag);
                        listed.skipped.skip(rest, xml)?;
                    }
                },
                Token::Finish => {
                    let finished = names.finish(listed.sheets.len());
                    listed.names = finished.ok_or_else(|| xml.locate(SheetFault::Name))?;
                    return Ok(listed);
                }
                Token::End | Token::Text(_) => {}
            }
        }
    }
}

impl Sheet {
    fn parse(tag: StartTag<'_>, unlisted: &mut Unlisted<'_>) -> Result<Self> {
        let name = tag.attribute(b"name").ok_or(SheetFault::Listing)?;
        let relationship = unlisted.take(tag).ok_or(PackageFault::Relationship)?;

        let visibility = match tag.attribute(b"state").map(|state| state.bytes()) {
            Some(b"hidden") => Visibility::Hidden,
            Some(b"veryHidden") => Visibility::VeryHidden,
            Some(_) | None => Visibility::Visible,
        };

        if matches!(relationship.target, Target::Unusable(_)) {
            return Err(PackageFault::Relationship.into());
        }

        let part = part_of(relationship, "worksheet");
        if part.is_some_and(|part_name| !unlisted.list_part(part_name)) {
            return Err(SheetFault::Listing.into());
        }

        Ok(Self {
            name: name.decode().into_owned(),
            visibility,
            part: part.map(str::to_owned),
        })
    }
}

/// Excel opens no workbook where a table has no name of its own. It also refuses tables that
/// overlap and names it doesn't allow; whoever puts the tables into a document checks those.
fn read_tables<F: Read + Seek>(
    package: &mut PackageReader<F>,
    sheets: &[Sheet],
    names: &[DefinedName],
    problems: &mut Problems,
) -> Result<Vec<Table>> {
    let mut tables = Vec::new();
    let mut parts = FxHashSet::default();
    let mut used_names: FxHashSet<String> = names
        .iter()
        .filter(|defined| defined.sheet.is_none())
        .map(|defined| defined.name.to_lowercase())
        .collect();
    for (index, sheet) in sheets.iter().enumerate() {
        let Some(sheet_part) = &sheet.part else {
            continue;
        };

        for relationship in package.relationships(sheet_part)? {
            let Some(part) = part_of(&relationship, "table") else {
                continue;
            };

            if !parts.insert(part.to_ascii_lowercase()) {
                return Err(Error::from(SheetFault::Table).at(part, None));
            }

            let table = Table::read(package.xml(part)?, index, problems)?;
            if table.name.is_empty() || !used_names.insert(table.name.to_lowercase()) {
                return Err(Error::from(SheetFault::Table).at(part, None));
            }

            tables.push(table);
        }
    }

    Ok(tables)
}

fn read_rich_errors<F: Read + Seek>(
    package: &mut PackageReader<F>,
    relationships: &[Relationship],
) -> Result<RichErrors> {
    let parts = related_part(relationships, "sheetMetadata")
        .zip(related_part(relationships, "rdRichValueStructure"))
        .zip(related_part(relationships, "rdRichValue"));
    let Some(((metadata, kinds), values)) = parts else {
        return Ok(RichErrors::default());
    };

    let known_kinds = RichValueKinds::read(package.xml(kinds)?)?;
    let known_values = RichValues::read(package.xml(values)?, &known_kinds)?;
    RichErrors::read(package.xml(metadata)?, &known_values)
}

fn related_part<'a>(relationships: &'a [Relationship], kind: &str) -> Option<&'a str> {
    relationships
        .iter()
        .find_map(|relationship| part_of(relationship, kind))
}

/// The part `relationship` leads to, if it is of the office document's `kind`.
fn part_of<'a>(relationship: &'a Relationship, kind: &str) -> Option<&'a str> {
    let is_kind = RELATIONSHIPS
        .iter()
        .any(|prefix| relationship.kind.strip_prefix(prefix) == Some(kind));
    match &relationship.target {
        Target::Part(name) if is_kind => Some(name),
        Target::Part(_) | Target::Location(_) | Target::External(_) | Target::Unusable(_) => None,
    }
}
