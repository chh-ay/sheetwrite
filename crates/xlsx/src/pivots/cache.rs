//! The cache of a pivot: its source, and its fields with their items.

use sheetwrite_base::Area;
use sheetwrite_document::{CellText, FiniteNumber, PivotDatePart, ScalarValue};

use crate::address::parse_area;
use crate::date_system::DateSystem;
use crate::date_text::parse_date;
use crate::error::Result;
use crate::escaped_text::decode_escapes;
use crate::file_words::FileWord;
use crate::input::Input;
use crate::number::{parse_flag, parse_number};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// `None` for an error value and for an item that can't be read.
pub(super) type FileItem = Option<ScalarValue>;

#[derive(Debug, Default)]
pub(super) struct FileCache {
    pub source: FileSource,
    pub fields: Vec<CacheField>,
}

#[derive(Debug, Default)]
pub(super) enum FileSource {
    /// Another program's data, or a data model.
    #[default]
    Other,
    OtherWorkbook,
    /// A table or a name.
    Name(String),
    Cells {
        sheet_name: Option<String>,
        area: Option<Area>,
    },
}

#[derive(Debug, Default)]
pub(super) struct CacheField {
    pub name: String,
    /// Without the `=`.
    pub formula: Option<String>,
    /// Otherwise it groups other fields or calculates with them.
    pub is_in_source: bool,
    pub items: Vec<FileItem>,
    pub group: Option<FieldGroup>,
}

#[derive(Debug, Default)]
pub(super) struct FieldGroup {
    /// The place of the grouped field. `None` is the field itself.
    pub base: Option<usize>,
    pub ranges: Option<FileRanges>,
    /// For each item of the grouped field, the place of its group in `items`.
    pub members: Vec<Option<usize>>,
    pub items: Vec<FileItem>,
}

/// Equal ranges of numbers, or parts of dates.
#[derive(Debug, Clone, Copy)]
pub(super) struct FileRanges {
    /// `None` groups numbers.
    pub part: Option<PivotDatePart>,
    pub first: f64,
    pub last: f64,
    pub is_first_automatic: bool,
    pub is_last_automatic: bool,
    pub width: f64,
}

impl FileCache {
    pub(super) fn read(xml: &mut XmlReader<impl Input>) -> Result<Self> {
        let mut cache = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"pivotCacheDefinition" | b"cacheSource" | b"cacheFields" => {}
                    b"worksheetSource" => cache.source = FileSource::of(tag),
                    b"cacheField" => {
                        let mut field = CacheField::of(tag);
                        field.read_children(xml)?;
                        cache.fields.push(field);
                    }
                    _ => xml.skip_element()?,
                },
                Token::End | Token::Text(_) => {}
                Token::Finish => return Ok(cache),
            }
        }
    }
}

impl FileSource {
    fn of(tag: StartTag<'_>) -> Self {
        // `r:id` leads to the other workbook.
        let mut attributes = tag.attributes();
        if attributes.any(|attribute| attribute.name.ends_with(b":id")) {
            return Self::OtherWorkbook;
        }
        if let Some(name) = text(tag, b"name") {
            return Self::Name(name);
        }

        let area = tag.attribute(b"ref");
        Self::Cells {
            sheet_name: text(tag, b"sheet"),
            area: area.and_then(|written| parse_area(written.bytes())),
        }
    }
}

impl CacheField {
    fn of(tag: StartTag<'_>) -> Self {
        Self {
            name: text(tag, b"name").unwrap_or_default(),
            formula: text(tag, b"formula"),
            is_in_source: flag(tag, b"databaseField").unwrap_or(true),
            items: Vec::new(),
            group: None,
        }
    }

    fn read_children(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"sharedItems" => self.items = read_items(xml)?,
                    b"fieldGroup" => {
                        let mut group = FieldGroup {
                            base: place(tag, b"base"),
                            ..FieldGroup::default()
                        };
                        group.read_children(xml)?;
                        self.group = Some(group);
                    }
                    _ => xml.skip_element()?,
                },
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl FieldGroup {
    fn read_children(&mut self, xml: &mut XmlReader<impl Input>) -> Result<()> {
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"rangePr" => {
                        self.ranges = FileRanges::of(tag);
                        xml.skip_element()?;
                    }
                    b"discretePr" => self.members = read_places(xml)?,
                    b"groupItems" => self.items = read_items(xml)?,
                    _ => xml.skip_element()?,
                },
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }
}

impl FileRanges {
    /// `None` when a bound is missing or the grouping isn't known.
    fn of(tag: StartTag<'_>) -> Option<Self> {
        let written = tag.attribute(b"groupBy");
        let word = written.map_or(&b"range"[..], |value| value.bytes());
        let (part, first, last) = if word == b"range" {
            (None, number(tag, b"startNum")?, number(tag, b"endNum")?)
        } else {
            let date = |name: &[u8]| parse_date(&text(tag, name)?, DateSystem::From1900);
            let part = PivotDatePart::from_word(word)?;
            (Some(part), date(b"startDate")?, date(b"endDate")?)
        };

        Some(Self {
            part,
            first,
            last,
            is_first_automatic: flag(tag, b"autoStart").unwrap_or(true),
            is_last_automatic: flag(tag, b"autoEnd").unwrap_or(true),
            width: match tag.attribute(b"groupInterval") {
                Some(width) => parse_number(width.bytes())?,
                None => 1.0,
            },
        })
    }
}

/// The items in the open element.
fn read_items(xml: &mut XmlReader<impl Input>) -> Result<Vec<FileItem>> {
    let mut items = Vec::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                items.push(item(tag));
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(items),
            Token::Text(_) => {}
        }
    }
}

/// The places in the open element, each in an `x` of its own.
fn read_places(xml: &mut XmlReader<impl Input>) -> Result<Vec<Option<usize>>> {
    let mut places = Vec::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                places.push(place(tag, b"v"));
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(places),
            Token::Text(_) => {}
        }
    }
}

fn item(tag: StartTag<'_>) -> FileItem {
    let as_number = |number: f64| FiniteNumber::new(number).map(ScalarValue::Number);
    match tag.local_name() {
        b"m" => Some(ScalarValue::Null),
        b"s" => CellText::new(&text(tag, b"v").unwrap_or_default()).map(ScalarValue::Text),
        b"n" => as_number(number(tag, b"v")?),
        b"b" => Some(ScalarValue::Logical(flag(tag, b"v")?)),
        // Cells hold the numbers of 1900, also from a file that counts from 1904.
        b"d" => as_number(parse_date(&text(tag, b"v")?, DateSystem::From1900)?),
        _ => None,
    }
}

pub(super) fn text(tag: StartTag<'_>, name: &[u8]) -> Option<String> {
    let mut text = tag.attribute(name)?.decode().into_owned();
    decode_escapes(&mut text, 0);
    Some(text)
}

pub(super) fn flag(tag: StartTag<'_>, name: &[u8]) -> Option<bool> {
    tag.attribute(name).map(|value| parse_flag(value.bytes()))
}

pub(super) fn number(tag: StartTag<'_>, name: &[u8]) -> Option<f64> {
    parse_number(tag.attribute(name)?.bytes())
}

/// A place in a list, `None` for a missing or negative one.
pub(super) fn place(tag: StartTag<'_>, name: &[u8]) -> Option<usize> {
    let digits = std::str::from_utf8(tag.attribute(name)?.bytes()).ok()?;
    digits.trim().parse().ok()
}
