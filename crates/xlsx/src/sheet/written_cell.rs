use std::fmt::Write;
use std::ops::Range;

use sheetwrite_base::place::a1_notation::write_area;
use sheetwrite_base::place::a1_notation::write_column_letters;
use sheetwrite_base::place::Area;
use sheetwrite_base::place::CellPos;
use sheetwrite_base::value::CellError;

use crate::sheet::rows::RowSettings;
use crate::xml::escaped_text::push_cell_text;
use crate::xml::writer::{Place, XmlValue};

/// Numbers outside this range are written with an exponent, as Excel does.
const PLAIN_NUMBERS: Range<f64> = 1e-9..1e21;

/// The first entry of the workbook's `metadata.xml`, by which Excel knows a formula that spills.
const SPILL_MARK: &str = " cm=\"1\"";

/// Without these, Excel shows the saved `#VALUE!` of a blocked spill for good. With them it shows
/// `#SPILL!`, and the result once there is room.
const ALWAYS_CALCULATED_ARRAY: &str = " aca=\"1\" ca=\"1\"";

#[derive(Debug, Clone, Copy)]
pub struct WrittenCell<'a> {
    pub at: CellPos,
    /// Its place in the workbook's list of formats. 0 is the usual one and is left out.
    pub style: u32,
    /// More attributes as XML, each with a space before it.
    pub(crate) other_attributes: &'a str,
    pub formula: Option<WrittenFormula<'a>>,
    /// Whether Excel calculates the formula every time: it is volatile, circular, or reads such a
    /// formula. A blocked spill needs no mark.
    pub is_always_calculated: bool,
    pub value: WrittenValue<'a>,
    /// Written even with nothing in it, so that the format of its row or column doesn't show there.
    pub hides_outer_format: bool,
    /// Why the formula itself returns the `#SPILL!` or `#CALC!` in `value`, if it does.
    pub error_reason: Option<ErrorReason>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorReason {
    /// Excel's number for the reason of a `#CALC!`, such as 3 for an empty array.
    Calculation(u32),
    BlockedSpill {
        by: SpillObstacle,
        /// Of the area that the result needs.
        rows: u32,
        columns: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpillObstacle {
    Cells,
    SheetEdge,
    Table,
    MergedCells,
}

/// The texts are spelled as in a file, without `=`.
#[derive(Debug, Clone, Copy)]
pub enum WrittenFormula<'a> {
    Normal(&'a str),
    /// Entered with Ctrl+Shift+Enter: it fills this area, whatever the size of its result.
    Array {
        area: Area,
        text: &'a str,
    },
    /// Its result fills this area now.
    Spilling {
        area: Area,
        text: &'a str,
    },
    /// The first cell of a formula that all cells of `area` use, each as if copied from here.
    SharedFirst {
        index: u32,
        area: Area,
        text: &'a str,
    },
    SharedUse {
        index: u32,
    },
    /// The whole `<f>` as XML.
    Xml(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WrittenValue<'a> {
    Blank,
    Number(f64),
    Bool(bool),
    Error(CellError),
    /// The result of a formula, in its own cell or in another that it fills.
    ResultText(&'a str),
    /// A text that someone typed, kept in the cell itself.
    TypedText(&'a str),
    /// The place of a typed text in the workbook's shared strings.
    SharedText(u32),
}

impl<'a> WrittenCell<'a> {
    #[must_use]
    pub const fn new(at: CellPos, value: WrittenValue<'a>) -> Self {
        Self {
            at,
            style: 0,
            other_attributes: "",
            formula: None,
            is_always_calculated: false,
            value,
            hides_outer_format: false,
            error_reason: None,
        }
    }
}

impl WrittenCell<'_> {
    pub(crate) fn is_nothing(&self) -> bool {
        self.is_empty()
            && self.style == 0
            && self.other_attributes.is_empty()
            && !self.hides_outer_format
    }

    fn is_empty(&self) -> bool {
        self.formula.is_none() && self.value == WrittenValue::Blank
    }
}

/// Appends the cell to `xml`; a blank one without a format or a formula is left out. `prefix` is
/// the namespace prefix of the file with its colon, mostly empty.
pub(crate) fn write_cell(xml: &mut String, prefix: &str, cell: &WrittenCell<'_>) {
    if cell.is_nothing() {
        return;
    }

    push_parts(xml, &["<", prefix, "c r=\""]);
    write_column_letters(cell.at.col.index(), xml);
    push_whole_number(xml, cell.at.row.index() + 1);
    xml.push('"');
    if cell.style != 0 {
        xml.push_str(" s=\"");
        push_whole_number(xml, cell.style);
        xml.push('"');
    }

    xml.push_str(cell.other_attributes);
    if matches!(cell.formula, Some(WrittenFormula::Spilling { .. })) {
        xml.push_str(SPILL_MARK);
    }

    xml.push_str(type_attribute(cell.value));
    if cell.is_empty() {
        xml.push_str("/>");
        return;
    }

    xml.push('>');
    if let Some(formula) = &cell.formula {
        let is_blocked = matches!(formula, WrittenFormula::Spilling { .. })
            && cell.value == WrittenValue::Error(CellError::Spill);
        write_formula(
            xml,
            prefix,
            formula,
            cell.is_always_calculated || is_blocked,
        );
    }

    write_value(xml, prefix, cell.value);
    push_parts(xml, &["</", prefix, "c>"]);
}

const fn type_attribute(value: WrittenValue<'_>) -> &'static str {
    match value {
        WrittenValue::Number(number) if !number.is_finite() => " t=\"e\"",
        WrittenValue::Blank | WrittenValue::Number(_) => "",
        WrittenValue::Bool(_) => " t=\"b\"",
        WrittenValue::Error(_) => " t=\"e\"",
        WrittenValue::ResultText(_) => " t=\"str\"",
        WrittenValue::TypedText(_) => " t=\"inlineStr\"",
        WrittenValue::SharedText(_) => " t=\"s\"",
    }
}

/// `row` counts from 0. The end of a row with cells is [`write_end_tag`].
pub(crate) fn write_row_tag(
    xml: &mut String,
    prefix: &str,
    row: u32,
    known: Option<&RowSettings>,
    has_cells: bool,
) {
    push_parts(xml, &["<", prefix, "row r=\""]);
    push_whole_number(xml, row + 1);
    xml.push('"');
    if let Some(settings) = known {
        push_row_settings(xml, settings);
    }

    xml.push_str(if has_cells { ">" } else { "/>" });
}

fn push_row_settings(xml: &mut String, settings: &RowSettings) {
    if let Some(style) = settings.style {
        xml.push_str(" s=\"");
        push_whole_number(xml, style);
        xml.push_str("\" customFormat=\"1\"");
    }
    if let Some(height) = settings.height {
        xml.push_str(" ht=\"");
        push_number(xml, height.points);
        xml.push_str(if height.is_custom {
            "\" customHeight=\"1\""
        } else {
            "\""
        });
    }

    if settings.is_hidden {
        xml.push_str(" hidden=\"1\"");
    }
    if settings.outline_level > 0 {
        xml.push_str(" outlineLevel=\"");
        push_whole_number(xml, settings.outline_level);
        xml.push('"');
    }
    if settings.is_collapsed {
        xml.push_str(" collapsed=\"1\"");
    }
}

pub(crate) fn write_end_tag(xml: &mut String, prefix: &str, name: &str) {
    push_parts(xml, &["</", prefix, name, ">"]);
}

/// `name` has its prefix.
pub(super) fn write_dimension(xml: &mut String, name: &str, area: Option<Area>) {
    push_parts(xml, &["<", name, " ref=\""]);
    if let Some(used) = area {
        write_area(used, xml);
    }
    xml.push_str("\"/>");
}

pub(super) fn write_formula(
    xml: &mut String,
    prefix: &str,
    formula: &WrittenFormula<'_>,
    is_always_calculated: bool,
) {
    let (text, array_area, shared) = match *formula {
        WrittenFormula::Xml(whole) => {
            xml.push_str(whole);
            return;
        }
        WrittenFormula::Normal(text) => (text, None, None),
        WrittenFormula::Array { area, text } | WrittenFormula::Spilling { area, text } => {
            (text, Some(area), None)
        }
        WrittenFormula::SharedFirst { index, area, text } => (text, Some(area), Some(index)),
        WrittenFormula::SharedUse { index } => ("", None, Some(index)),
    };

    push_parts(xml, &["<", prefix, "f"]);
    match shared {
        Some(index) => {
            xml.push_str(" t=\"shared\" si=\"");
            push_whole_number(xml, index);
            xml.push('"');
        }
        None if array_area.is_some() => xml.push_str(" t=\"array\""),
        None => {}
    }

    if is_always_calculated {
        let is_array = array_area.is_some() && shared.is_none();
        xml.push_str(if is_array {
            ALWAYS_CALCULATED_ARRAY
        } else {
            " ca=\"1\""
        });
    }

    finish_formula(xml, prefix, array_area, text);
}

/// What comes after the other attributes of a formula.
pub(super) fn finish_formula(
    xml: &mut String,
    prefix: &str,
    filled_area: Option<Area>,
    text: &str,
) {
    if let Some(area) = filled_area {
        xml.push_str(" ref=\"");
        write_area(area, xml);
        xml.push('"');
    }

    if text.is_empty() {
        xml.push_str("/>");
        return;
    }

    xml.push('>');
    push_cell_text(xml, text);
    push_parts(xml, &["</", prefix, "f>"]);
}

pub(crate) fn write_value(xml: &mut String, prefix: &str, value: WrittenValue<'_>) {
    if value == WrittenValue::Blank {
        return;
    }

    let is_typed_text = matches!(value, WrittenValue::TypedText(_));
    if is_typed_text {
        let open_tags = ["<", prefix, "is><", prefix, "t xml:space=\"preserve\">"];
        push_parts(xml, &open_tags);
    } else {
        push_parts(xml, &["<", prefix, "v"]);
        let has_outer_space =
            matches!(value, WrittenValue::ResultText(text) if text.trim() != text);
        xml.push_str(if has_outer_space {
            " xml:space=\"preserve\">"
        } else {
            ">"
        });
    }

    match value {
        WrittenValue::Blank => {}
        // Excel has neither infinity nor NaN.
        WrittenValue::Number(number) if !number.is_finite() => {
            xml.push_str(CellError::Num.shown_text());
        }
        WrittenValue::Number(number) => push_number(xml, number),
        WrittenValue::Bool(is_true) => xml.push(if is_true { '1' } else { '0' }),
        WrittenValue::Error(error) => xml.push_str(saved_error(error)),
        WrittenValue::ResultText(text) | WrittenValue::TypedText(text) => {
            push_cell_text(xml, text);
        }
        WrittenValue::SharedText(index) => push_whole_number(xml, index),
    }

    if is_typed_text {
        push_parts(xml, &["</", prefix, "t></", prefix, "is>"]);
    } else {
        push_parts(xml, &["</", prefix, "v>"]);
    }
}

/// The shortest text that reads back as the same number. Excel has no subnormal numbers and takes
/// them for 0.
pub(crate) fn push_number(xml: &mut String, number: f64) {
    _ = if number.is_subnormal() {
        write!(xml, "0")
    } else if number == 0.0 || PLAIN_NUMBERS.contains(&number.abs()) {
        write!(xml, "{number}")
    } else {
        write!(xml, "{number:E}")
    };
}

impl XmlValue for f64 {
    fn push_to(self, xml: &mut String, _: Place) {
        push_number(xml, self);
    }
}

fn push_whole_number(xml: &mut String, number: u32) {
    _ = write!(xml, "{number}");
}

fn push_parts(xml: &mut String, parts: &[&str]) {
    for part in parts {
        xml.push_str(part);
    }
}

/// Excel saves its newer errors as `#VALUE!`, for the programs that don't know them.
const fn saved_error(error: CellError) -> &'static str {
    match error {
        CellError::Spill | CellError::Calc | CellError::Busy => CellError::Value.shown_text(),
        CellError::DivZero
        | CellError::Ref
        | CellError::Num
        | CellError::Value
        | CellError::Name
        | CellError::Na
        | CellError::Loading
        | CellError::Null
        | CellError::GettingData
        | CellError::Circular => error.shown_text(),
    }
}

#[cfg(test)]
mod tests;
