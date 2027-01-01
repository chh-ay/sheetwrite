use std::str::FromStr;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::StoredColumnType;

use super::{classes as class, column_type, CALCULATED};
use crate::data_model::column_files::segments::Segment;
use crate::data_model::TableLayout;
use crate::error::{ModelFault, Result};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

const BITS_PER_ROW_MAX: u32 = 32;

#[derive(Debug)]
pub(in crate::data_model) struct ColumnLayout {
    /// Excel's, which stays when somebody renames the column.
    pub(in crate::data_model) id: String,
    /// The id, until [`ModelReader::table`](super::super::ModelReader::table) knows the name.
    pub(in crate::data_model) name: String,
    pub(in crate::data_model) column_type: StoredColumnType,
    pub(in crate::data_model) values: ValuesPlace,
    pub(in crate::data_model) rows_file: String,
    pub(in crate::data_model) segments: Vec<Segment>,
}

#[derive(Debug, Default)]
pub(in crate::data_model) enum ValuesPlace {
    /// Every row is blank.
    #[default]
    Nowhere,
    Dictionary(String),
    /// See [`sheetwrite_document::PackedValues::Scaled`].
    Scale {
        /// Absent until it's read, as the other one.
        base: Option<i64>,
        magnitude: Option<f64>,
    },
}

/// An object of the file, by its class and the object around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Object {
    Table,
    Column,
    ColumnStatistics,
    Segment,
    Packing,
    Runs,
    PackedRows,
    Scale,
    Dictionary,
    RowsFile,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Packing {
    #[default]
    Unknown,
    BitsPerRow(u32),
    /// Nothing is stored, because each row has the number after the one before. Only the column
    /// that Excel adds to number the rows has it.
    RowNumbers,
}

/// A segment as the file describes it: two words of 4 bytes are a run.
#[derive(Default)]
struct OpenSegment {
    row_count: u32,
    packing: Packing,
    first_id: i32,
    run_words: u32,
}

/// A column while its element is open.
#[derive(Default)]
struct OpenColumn {
    name: String,
    settings: u32,
    type_number: u32,
    segments: Vec<OpenSegment>,
    values: ValuesPlace,
    rows_file: Option<String>,
}

pub(in crate::data_model) fn read_table_store(xml: &[u8], table: &str) -> Result<TableLayout> {
    let mut reader = XmlReader::new(xml, table);
    let mut open_objects: Vec<Option<Object>> = Vec::new();
    let mut column = OpenColumn::default();
    let mut first_row_count = None;
    let mut columns = Vec::new();
    let mut text = String::new();

    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                let around = open_objects.iter().rev().find_map(|object| *object);
                if tag.local_name() == b"XMObject" {
                    let object = Object::of(tag, around);
                    column.enter(object, tag);
                    open_objects.push(Some(object));
                } else if let Some(field) = around.and_then(|object| Field::of(object, tag)) {
                    text.clear();
                    reader.read_text(&mut text)?;
                    column
                        .set(field, &text)
                        .ok_or_else(|| reader.locate(ModelFault::Layout))?;
                } else {
                    open_objects.push(None);
                }
            }
            Token::End => {
                if open_objects.pop() == Some(Some(Object::Column)) {
                    let done = std::mem::take(&mut column);
                    first_row_count = first_row_count.or(Some(done.row_count()?));
                    columns.extend(done.finish()?);
                }
            }
            Token::Text(_) => {}
            Token::Finish => {
                let row_count = first_row_count.unwrap_or_default();
                return Ok(TableLayout { row_count, columns });
            }
        }
    }
}

impl Object {
    fn of(tag: StartTag<'_>, around: Option<Self>) -> Self {
        let name = attribute(tag, b"class");

        match around {
            None => Self::Table,
            Some(Self::Table) if name == class::COLUMN => Self::Column,
            Some(Self::Column) => match name.as_str() {
                class::COLUMN_STATISTICS => Self::ColumnStatistics,
                class::SEGMENT => Self::Segment,
                class::ROWS_FILE => Self::RowsFile,
                _ if name.starts_with(class::SCALE) => Self::Scale,
                _ if name.starts_with(class::DICTIONARY) => Self::Dictionary,
                _ => Self::Other,
            },
            Some(Self::Segment) if class::packing_in(&name).is_some() => Self::Packing,
            Some(Self::Packing) if name == class::RUNS => Self::Runs,
            Some(Self::Packing) => Self::PackedRows,
            Some(
                Self::Table
                | Self::ColumnStatistics
                | Self::Segment
                | Self::Runs
                | Self::PackedRows
                | Self::Scale
                | Self::Dictionary
                | Self::RowsFile
                | Self::Other,
            ) => Self::Other,
        }
    }
}

impl Packing {
    fn of(hybrid: &str) -> Self {
        let Some(packing) = class::packing_in(hybrid) else {
            return Self::Unknown;
        };
        if packing == class::ROW_NUMBERS {
            return Self::RowNumbers;
        }

        class::bits_of(packing)
            .filter(|bits| (1..=BITS_PER_ROW_MAX).contains(bits))
            .map_or(Self::Unknown, Self::BitsPerRow)
    }
}

#[derive(Debug, Clone, Copy)]
enum Field {
    Settings,
    TypeNumber,
    RowCount,
    RunWords,
    FirstId,
    Base,
    Magnitude,
}

impl Field {
    fn of(object: Object, tag: StartTag<'_>) -> Option<Self> {
        match (object, tag.local_name()) {
            (Object::Column, b"Settings") => Some(Self::Settings),
            (Object::ColumnStatistics, b"DBType") => Some(Self::TypeNumber),
            (Object::Segment, b"Records") => Some(Self::RowCount),
            (Object::Runs, b"StorageUsedSize") => Some(Self::RunWords),
            (Object::PackedRows, b"Min") => Some(Self::FirstId),
            (Object::Scale, b"BaseId") => Some(Self::Base),
            (Object::Scale, b"Magnitude") => Some(Self::Magnitude),
            _ => None,
        }
    }
}

impl OpenColumn {
    fn enter(&mut self, object: Object, tag: StartTag<'_>) {
        match object {
            Object::Column => self.name = attribute(tag, b"name"),
            Object::Segment => self.segments.push(OpenSegment::default()),
            Object::Packing => {
                if let Some(segment) = self.segments.last_mut() {
                    segment.packing = Packing::of(&attribute(tag, b"class"));
                }
            }
            Object::Scale => {
                self.values = ValuesPlace::Scale {
                    base: None,
                    magnitude: None,
                }
            }
            // The dictionary of a column of blanks names no file.
            Object::Dictionary if tag.attribute(b"name").is_some() => {
                self.values = ValuesPlace::Dictionary(attribute(tag, b"name"));
            }
            Object::RowsFile => self.rows_file = Some(attribute(tag, b"name")),
            Object::Table
            | Object::ColumnStatistics
            | Object::Runs
            | Object::PackedRows
            | Object::Dictionary
            | Object::Other => {}
        }
    }

    fn set(&mut self, field: Field, text: &str) -> Option<()> {
        match field {
            Field::Settings => self.settings = number(text)?,
            Field::TypeNumber => self.type_number = number(text)?,
            Field::RowCount => self.segments.last_mut()?.row_count = number(text)?,
            Field::RunWords => self.segments.last_mut()?.run_words = number(text)?,
            Field::FirstId => self.segments.last_mut()?.first_id = number(text)?,
            Field::Base => {
                if let ValuesPlace::Scale { base, .. } = &mut self.values {
                    *base = Some(number(text)?);
                }
            }
            Field::Magnitude => {
                if let ValuesPlace::Scale { magnitude, .. } = &mut self.values {
                    *magnitude = Some(number(text)?);
                }
            }
        }

        Some(())
    }

    #[expect(clippy::map_err_ignore, reason = "only a count past u32 fails")]
    fn row_count(&self) -> Result<u32> {
        let counts = self.segments.iter().map(|segment| segment.row_count);
        let sum = counts.map(u64::from).sum::<u64>();
        u32::try_from(sum).map_err(|_| ModelFault::Layout.into())
    }

    /// `None` for a column without rows of its own to read.
    fn finish(self) -> Result<Option<ColumnLayout>> {
        let mut packings = self.segments.iter().map(|segment| segment.packing);
        let numbers_rows = packings.any(|packing| packing == Packing::RowNumbers);
        if numbers_rows || self.settings & CALCULATED != 0 {
            return Ok(None);
        }

        let segments = self.segments.into_iter().map(OpenSegment::finish);
        Ok(Some(ColumnLayout {
            id: self.name.clone(),
            name: self.name,
            column_type: column_type(self.type_number),
            values: self.values,
            rows_file: self.rows_file.ok_or(ModelFault::Layout)?,
            segments: segments.collect::<Result<_>>()?,
        }))
    }
}

impl OpenSegment {
    fn finish(self) -> Result<Segment> {
        let Packing::BitsPerRow(bits_per_row) = self.packing else {
            return Err(ModelFault::Packing.into());
        };

        Ok(Segment {
            row_count: usize_from_u32(self.row_count),
            bits_per_row,
            first_id: self.first_id,
            run_count: usize_from_u32(self.run_words.div_ceil(2)),
        })
    }
}

fn number<T: FromStr>(text: &str) -> Option<T> {
    text.trim().parse().ok()
}

fn attribute(tag: StartTag<'_>, name: &[u8]) -> String {
    let raw = tag.attribute(name);
    raw.map_or_else(String::new, |value| value.decode().into_owned())
}
