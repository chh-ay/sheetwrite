use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::usize_from_u32;

use crate::error::{Result, SheetFault};
use crate::input::Input;
use crate::number::{parse_flag, parse_index};
use crate::problem::{ProblemKind, Problems};
use crate::spreadsheet::read_text;
use crate::xml::reader::XmlReader;
use crate::xml::tag::StartTag;

/// A name as the file has it. Excel's own begin with `_xlnm.`, such as `_xlnm.Print_Area`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinedName {
    pub name: String,
    /// The place of its sheet in the workbook's list; `None` for a name of the whole workbook.
    pub sheet: Option<usize>,
    /// As the file spells it, without `=`.
    pub formula: String,
    /// Whether Excel leaves it out of the Name Manager.
    pub is_hidden: bool,
    pub comment: Option<String>,
}

impl DefinedName {
    /// Reads the start tag; the formula follows it.
    pub(crate) fn parse(tag: StartTag<'_>, problems: &mut Problems) -> Option<Self> {
        let flag = |name: &[u8]| {
            let value = tag.attribute(name);
            value.is_some_and(|written| parse_flag(written.bytes()))
        };

        if flag(b"function") || flag(b"vbProcedure") || flag(b"xlm") {
            problems.report(ProblemKind::MacroName, None);
        }

        Some(Self {
            name: tag.attribute(b"name")?.decode().into_owned(),
            sheet: match tag.attribute(b"localSheetId") {
                Some(place) => Some(usize_from_u32(parse_index(place.bytes())?)),
                None => None,
            },
            formula: String::new(),
            is_hidden: flag(b"hidden"),
            comment: tag
                .attribute(b"comment")
                .map(|comment| comment.decode().into_owned()),
        })
    }
}

/// A name's sheet, and the name in lower case.
type NameKey = (Option<usize>, String);

/// A name that comes twice counts once, with its last formula, as in Excel.
#[derive(Debug, Default)]
pub(crate) struct DefinedNames {
    names: Vec<DefinedName>,
    places: FxHashMap<NameKey, usize>,
}

impl DefinedNames {
    /// Reads the formula of `defined`, whose start tag was given last, and adds it.
    pub(crate) fn read(
        &mut self,
        mut defined: DefinedName,
        xml: &mut XmlReader<impl Input>,
    ) -> Result<()> {
        read_text(xml, &mut defined.formula)?;
        if defined.formula.is_empty() {
            return Err(xml.locate(SheetFault::Name));
        }

        let key = (defined.sheet, defined.name.to_lowercase());
        if let Some(place) = self.places.get(&key) {
            self.names[*place] = defined;
        } else {
            self.places.insert(key, self.names.len());
            self.names.push(defined);
        }

        Ok(())
    }

    /// The names, or `None` if one belongs to a sheet that doesn't exist.
    pub(crate) fn finish(self, sheet_count: usize) -> Option<Vec<DefinedName>> {
        let exists = |defined: &DefinedName| defined.sheet.is_none_or(|place| place < sheet_count);
        self.names.iter().all(exists).then_some(self.names)
    }
}
