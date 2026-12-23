//! What a change of cells has to know of a sheet's elements, and where they lie in its XML.

use std::ops::Range;

use sheetwrite_base::{Area, CellPos, Row};

use crate::address::parse_area;
use crate::error::SheetFault;
use crate::number::{parse_flag, parse_index};
use crate::sheet::{parse_row, CellTag, FormulaKind, FormulaTag};
use crate::xml::tag::{Attribute, StartTag};
use crate::xml::text::push_escaped;

pub(super) struct ColumnStyle {
    pub(super) columns: Range<u32>,
    pub(super) style: u32,
}

#[derive(Clone, Copy)]
pub(super) struct TagShape {
    pub(super) byte_count: usize,
    pub(super) is_self_closing: bool,
}

/// Where a start tag lies.
#[derive(Clone, Copy)]
pub(super) struct TagPlace {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) is_self_closing: bool,
}

/// An element of a sheet that a change of cells concerns.
pub(super) enum SheetChild {
    /// The used area.
    Dimension {
        tag_name: String,
        area: Option<Area>,
    },
    Columns,
    /// With the namespace prefix of the cells and its colon.
    Rows {
        prefix: String,
    },
}

pub(super) struct RowStart {
    pub(super) row: Result<Row, SheetFault>,
    pub(super) shape: TagShape,
    pub(super) style: Option<u32>,
}

pub(super) struct CellStart {
    pub(super) at: Result<CellPos, SheetFault>,
    pub(super) shape: TagShape,
    pub(super) kept: KeptAttributes,
}

pub(super) struct FormulaStart {
    pub(super) parsed: Result<FormulaTag, SheetFault>,
    pub(super) shape: TagShape,
    pub(super) open_tag: String,
}

/// A `<c>` up to its end tag.
pub(super) struct OldCell {
    pub(super) at: CellPos,
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) row_style: Option<u32>,
    pub(super) kept: KeptAttributes,
    pub(super) formula: Option<OldFormula>,
}

/// The attributes of a cell that changes, each with a space before it. Empty for another cell.
#[derive(Default)]
pub(super) struct KeptAttributes {
    /// What belongs to the cell whatever it holds, such as its format.
    pub(super) of_cell: String,
    /// The mark (`cm`) of a formula that spills.
    pub(super) of_formula: String,
}

/// The `<f>` of a cell.
pub(super) struct OldFormula {
    pub(super) place: Range<usize>,
    /// `None` for a what-if data table.
    pub(super) kind: Option<FormulaKind>,
    pub(super) area: Option<Area>,
    pub(super) text: String,
    /// Its start tag without `ref` and without the closing `>`. Empty without an area.
    pub(super) open_tag: String,
}

impl TagShape {
    pub(super) fn of(tag: StartTag<'_>) -> Self {
        Self {
            byte_count: tag.byte_count(),
            is_self_closing: tag.is_self_closing(),
        }
    }
}

impl SheetChild {
    /// `None` for an element that a change of cells doesn't concern.
    pub(super) fn of(tag: StartTag<'_>) -> Option<Self> {
        Some(match tag.local_name() {
            b"dimension" => Self::Dimension {
                tag_name: text_of(tag.name()),
                area: tag
                    .attribute(b"ref")
                    .and_then(|written| parse_area(written.bytes())),
            },
            b"cols" => Self::Columns,
            b"sheetData" if tag.prefix().is_empty() => Self::Rows {
                prefix: String::new(),
            },
            b"sheetData" => Self::Rows {
                prefix: format!("{}:", text_of(tag.prefix())),
            },
            _ => return None,
        })
    }
}

impl ColumnStyle {
    pub(super) fn of(tag: StartTag<'_>) -> Option<Self> {
        let index = |name: &[u8]| {
            let written = tag.attribute(name)?;
            parse_index(written.bytes())
        };

        Some(Self {
            columns: index(b"min")?.saturating_sub(1)..index(b"max")?,
            style: index(b"style")?,
        })
    }
}

impl RowStart {
    /// `None` for another element.
    pub(super) fn of(tag: StartTag<'_>, next_row: u32) -> Option<Self> {
        (tag.local_name() == b"row").then(|| Self {
            row: parse_row(tag, next_row),
            shape: TagShape::of(tag),
            style: row_style(tag),
        })
    }
}

impl CellStart {
    /// `None` for another element.
    pub(super) fn of(tag: StartTag<'_>, row: Row, next_column: u32) -> Option<Self> {
        (tag.local_name() == b"c").then(|| Self {
            at: CellTag::parse(tag, row, next_column).map(|cell| cell.at),
            shape: TagShape::of(tag),
            kept: KeptAttributes::default(),
        })
    }
}

impl FormulaStart {
    /// `None` for another element.
    pub(super) fn of(tag: StartTag<'_>, at: CellPos) -> Option<Self> {
        if tag.local_name() != b"f" {
            return None;
        }

        let parsed = FormulaTag::parse(tag, at);
        let has_area = parsed.as_ref().is_ok_and(|formula| formula.area.is_some());
        Some(Self {
            parsed,
            shape: TagShape::of(tag),
            open_tag: if has_area {
                tag_without_area(tag)
            } else {
                String::new()
            },
        })
    }
}

impl KeptAttributes {
    pub(super) fn of(tag: StartTag<'_>) -> Self {
        let mut kept = Self::default();
        for attribute in tag.attributes() {
            let target = match attribute.name {
                // The value brings its own type, and the address is written anew.
                b"r" | b"t" | b"vm" => continue,
                b"cm" => &mut kept.of_formula,
                _ => &mut kept.of_cell,
            };
            push_attribute(target, attribute);
        }

        kept
    }
}

pub(super) fn tag_without_area(tag: StartTag<'_>) -> String {
    let mut written = format!("<{}", text_of(tag.name()));
    for attribute in tag.attributes() {
        if attribute.name != b"ref" {
            push_attribute(&mut written, attribute);
        }
    }

    written
}

pub(super) fn push_attribute(target: &mut String, attribute: Attribute<'_>) {
    target.push_str(&format!(" {}=\"", text_of(attribute.name)));
    push_escaped(target, &attribute.value.decode());
    target.push('"');
}

/// The format of a row's cells that aren't in the file.
pub(super) fn row_style(tag: StartTag<'_>) -> Option<u32> {
    let has_format = tag
        .attribute(b"customFormat")
        .is_some_and(|flag| parse_flag(flag.bytes()));
    let style = tag.attribute(b"s")?;
    has_format.then(|| parse_index(style.bytes()))?
}

pub(super) fn text_of(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}
