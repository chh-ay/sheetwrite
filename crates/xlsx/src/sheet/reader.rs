//! Reads a worksheet part as a pull stream of rows and cells.
//!
//! Nothing is allocated per cell: a number, a boolean and a shared string
//! index are parsed from the window's bytes, an address goes straight to its
//! row and column, and text is decoded into two buffers the reader keeps and
//! clears. Everything outside `sheetData` is skipped without being built.
//!
//! It reads a row as the TypeScript reader it replaces does, also where a
//! file departs from the format: an attribute is found by its local name and
//! the first one counts, a cell type it does not know is a number, numbers
//! are spelled as JavaScript reads them, and what is wrong with a row is
//! reported once the row's markup has been read to its end.

mod fast;

use super::{Cell, Formula, FormulaKind, Row, SheetEvent, SheetSource, Value};
use crate::error::{Error, ErrorKind, FormatFault, Limit, Result, XmlFault};
use crate::io::Input;
use crate::limits::Limits;
use crate::number::{parse_index, parse_number, parse_unsigned};
use crate::problem::{report, Problem, ProblemCode};
use crate::record::Namespaces;
use crate::reference::{parse_cell, parse_range, CellAddress, CellRange};
use crate::schema::MAIN_NAMESPACES;
use crate::worksheet::Worksheet;
use crate::xml::reader::{Span, Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name, Attribute, Attributes};
use crate::xml::text::{decode_escapes, decode_text, push_utf8};

/// Open elements at a `<row>`: the worksheet, `sheetData` and the row.
const ROW_DEPTH: usize = 3;
const OUTLINE_LEVEL_MAX: u8 = 7;

/// The element the reader is inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Document,
    Worksheet,
    SheetData,
    Row,
    Cell,
    Value,
    Formula,
    Inline,
    InlineText,
    Run,
    RunText,
}

/// `t` of `<c>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellType {
    Number,
    Boolean,
    SharedString,
    InlineString,
    Text,
    Error,
    Date,
}

/// The cell being read: everything of it but its text.
#[derive(Debug, Clone, Copy)]
struct Pending {
    address: CellAddress,
    style: Option<u32>,
    kind: CellType,
    cell_metadata: u32,
    value_metadata: u32,
    has_value: bool,
    has_inline: bool,
    /// Whether `number` or `index` already holds the value of a scalar cell.
    scalar_parsed: bool,
    number: f64,
    index: u32,
    has_formula: bool,
    formula_kind: FormulaKind,
    formula_range: Option<CellRange>,
    formula_always: bool,
    rich: bool,
    phonetic: bool,
}

impl Pending {
    const fn new(address: CellAddress) -> Self {
        Self {
            address,
            style: None,
            kind: CellType::Number,
            cell_metadata: 0,
            value_metadata: 0,
            has_value: false,
            has_inline: false,
            scalar_parsed: false,
            number: 0.0,
            index: 0,
            has_formula: false,
            formula_kind: FormulaKind::Normal,
            formula_range: None,
            formula_always: false,
            rich: false,
            phonetic: false,
        }
    }

    /// Whether the value is parsed from its bytes and never kept as text.
    const fn scalar(&self) -> bool {
        matches!(
            self.kind,
            CellType::Number | CellType::Boolean | CellType::SharedString
        )
    }

    /// Whether a value that cannot be read is left out instead of refused:
    /// a formula's saved value is only a fallback for its result. A data
    /// table has no formula to compute, so its saved value must read.
    fn value_optional(&self) -> bool {
        self.has_formula && self.formula_kind != FormulaKind::DataTable
    }
}

/// The attributes of one tag already met, by local name: the first of a name counts.
#[derive(Default)]
struct Met(u8);

impl Met {
    /// Whether no earlier attribute had the name of `bit`.
    const fn first(&mut self, bit: u8) -> bool {
        let fresh = self.0 & bit == 0;
        self.0 |= bit;
        fresh
    }
}

/// Resolves references in character data, or copies a `CDATA` section.
type Decode = fn(&[u8], &mut String) -> Result<(), XmlFault>;

/// Which event the tokens read so far completed.
enum Emit {
    Dimension(CellRange),
    Row,
    Cell,
}

/// A worksheet part read as [`SheetEvent`]s.
#[derive(Debug)]
pub struct SheetReader<I> {
    xml: XmlReader<I>,
    rows_max: u32,
    columns_max: u32,
    cells_left: u64,
    place: Place,
    /// Whether the part's first `sheetData` and its first `dimension` were met: only they count.
    sheet_data_met: bool,
    dimension_met: bool,
    /// Whether the part's bytes outside its rows are kept; see [`Self::keep_frame`].
    keeps_frame: bool,
    /// What was read of the worksheet outside its rows.
    worksheet: Worksheet,
    /// The elements held before the child of `sheetData` being read; see `XmlReader::release_elements`.
    held_before_row: u64,
    row: Row,
    /// Whether the row's `s` applies to its cells and cannot be read.
    row_style_unreadable: bool,
    next_row: u32,
    next_column: u32,
    pending: Pending,
    value_text: String,
    formula_text: String,
    /// An attribute value with its references resolved.
    attribute_text: String,
    /// Where the `<t>` being read starts in `value_text`.
    text_start: usize,
    problems: Vec<Problem>,
}

impl<I: Input> SheetReader<I> {
    /// Reads the worksheet `input` holds; `part` names it in errors.
    pub fn new(input: I, part: &str, limits: &Limits) -> Self {
        Self {
            xml: XmlReader::new(input, part, limits),
            rows_max: limits.rows_max,
            columns_max: limits.columns_max,
            cells_left: limits.cells_max,
            place: Place::Document,
            sheet_data_met: false,
            dimension_met: false,
            keeps_frame: false,
            worksheet: Worksheet::default(),
            held_before_row: 0,
            row: Row::plain(0),
            row_style_unreadable: false,
            next_row: 0,
            next_column: 0,
            pending: Pending::new(CellAddress { row: 0, column: 0 }),
            value_text: String::new(),
            formula_text: String::new(),
            attribute_text: String::new(),
            text_start: 0,
            problems: Vec::new(),
        }
    }

    /// The problems found since the last call: what was read but not kept as the file had it.
    pub fn take_problems(&mut self) -> Vec<Problem> {
        std::mem::take(&mut self.problems)
    }

    /// Keeps the worksheet's frame as the part is read: every byte of it
    /// outside the content of its first `sheetData`, which is what holds the
    /// rows. The columns, merged cells, views, validations and the rest of
    /// what a worksheet is besides its cells are in there, for a reader of
    /// that markup. It is as large as the part without its rows.
    #[must_use]
    pub fn keep_frame(mut self) -> Self {
        self.keeps_frame = true;
        self.xml.keep(true);
        self
    }

    /// What the worksheet says besides its rows, as far as it was read: at
    /// the first row, all that comes before the rows. Empty with
    /// [`Self::keep_frame`], which gives it as markup.
    pub const fn worksheet(&self) -> &Worksheet {
        &self.worksheet
    }

    /// The frame kept so far, as a whole worksheet: at a row, the part up
    /// to its rows (views, sizes and columns), with an empty `sheetData` and
    /// the root's end tag added. A copy; [`Self::take_frame`] still gives
    /// the whole frame at the end. Empty without [`Self::keep_frame`].
    pub fn frame_head(&mut self) -> Vec<u8> {
        self.xml.kept_with_root_closed()
    }

    /// The frame kept since the last call: after the last event, the whole
    /// worksheet with an empty `sheetData`, well formed. Empty without
    /// [`Self::keep_frame`].
    pub fn take_frame(&mut self) -> Vec<u8> {
        self.xml.take_kept()
    }

    fn advance(&mut self) -> Result<Option<Emit>> {
        loop {
            let plain = (self.place == Place::Row)
                .then(|| self.plain_cell())
                .flatten();
            if plain.is_some() {
                return Ok(plain);
            }
            let emitted = match self.xml.next()? {
                Token::Start { name } => self.open(name)?,
                Token::End => self.close()?,
                Token::Text(span) => self.text(span, decode_text)?,
                Token::Literal(span) => self.text(span, push_utf8)?,
                Token::Finish => return Ok(None),
            };
            if emitted.is_some() {
                return Ok(emitted);
            }
        }
    }

    fn open(&mut self, name: Span) -> Result<Option<Emit>> {
        let pending = &self.pending;
        let place = match (self.place, local_name(self.xml.bytes(name))) {
            (Place::Document, b"worksheet") => Place::Worksheet,
            (Place::Document, _) => return Err(FormatFault::Root.into()),
            (Place::Worksheet, b"sheetData") if !self.sheet_data_met => Place::SheetData,
            (Place::Worksheet, b"dimension") if !self.dimension_met => {
                return self.read_dimension();
            }
            (Place::SheetData, b"row") => Place::Row,
            (Place::Row, b"c") => Place::Cell,
            // An inline string's text is its first `<is>`; a `<v>` beside it is not read.
            (Place::Cell, b"v") if !pending.has_value && pending.kind != CellType::InlineString => {
                Place::Value
            }
            (Place::Cell, b"f") if !pending.has_formula => Place::Formula,
            (Place::Cell, b"is")
                if !pending.has_inline && pending.kind == CellType::InlineString =>
            {
                Place::Inline
            }
            (Place::Inline, b"t") => Place::InlineText,
            (Place::Inline, b"r") => Place::Run,
            (Place::Run, b"t") => Place::RunText,
            (Place::Worksheet, _) if !self.keeps_frame => return self.read_worksheet_child(name),
            (place, element) => {
                let phonetic = place == Place::Inline && matches!(element, b"rPh" | b"phoneticPr");
                return self.skip(place, phonetic);
            }
        };
        self.place = place;
        self.enter(place, name)
    }

    /// Reads a child of the worksheet that is not its rows.
    #[cold]
    #[inline(never)]
    fn read_worksheet_child(&mut self, name: Span) -> Result<Option<Emit>> {
        let element = String::from_utf8_lossy(local_name(self.xml.bytes(name))).into_owned();
        if !self.worksheet.read_child(&element, &mut self.xml)? {
            self.xml.skip_element()?;
        }
        Ok(None)
    }

    /// Passes over an element the reader keeps nothing of; `phonetic` says it is a phonetic guide.
    fn skip(&mut self, place: Place, phonetic: bool) -> Result<Option<Emit>> {
        self.pending.phonetic |= phonetic;
        let held = self.xml.held_elements().saturating_sub(1);
        self.xml.skip_element()?;
        if place == Place::SheetData {
            self.xml.release_elements(held);
        }
        Ok(None)
    }

    /// The range of the part's `<dimension>`. One without `ref` gives none;
    /// a `ref` that is no range is refused.
    #[cold]
    #[inline(never)]
    fn read_dimension(&mut self) -> Result<Option<Emit>> {
        self.dimension_met = true;
        let mut attributes = self.xml.attributes();
        let written = attributes.find(|attribute| local_name(attribute.name) == b"ref");
        let range = match written {
            Some(attribute) if !attribute.value.is_empty() => {
                let text = resolved(attribute, &mut self.attribute_text)?;
                let range = parse_range(text);
                Some(range.ok_or_else(|| Error::from(FormatFault::Range).with_input(text))?)
            }
            Some(_) | None => None,
        };
        self.xml.skip_element()?;
        let Some(declared) = range else {
            return Ok(None);
        };
        if declared.last.row >= self.rows_max {
            return Err(Limit::Rows.into());
        }
        if declared.last.column >= self.columns_max {
            return Err(Limit::Columns.into());
        }
        Ok(Some(Emit::Dimension(declared)))
    }

    /// Reads the attributes of the element just opened.
    fn enter(&mut self, place: Place, name: Span) -> Result<Option<Emit>> {
        let attributes = self.xml.attributes();
        match place {
            Place::Worksheet => {
                if !declares_namespace(self.xml.bytes(name), attributes, MAIN_NAMESPACES) {
                    return Err(FormatFault::Root.into());
                }
                self.worksheet.namespaces = Namespaces::read(&self.xml)?;
            }
            Place::SheetData => {
                self.sheet_data_met = true;
                if self.keeps_frame {
                    self.xml.keep_without_content();
                }
            }
            Place::Row => {
                self.held_before_row = self.xml.held_elements().saturating_sub(1);
                self.next_column = 0;
                let read = RowRead {
                    next_row: self.next_row,
                    rows_max: self.rows_max,
                };
                (self.row, self.row_style_unreadable) =
                    parse_row(attributes, read, &mut self.attribute_text)?;
                self.next_row = self.row.index + 1;
                return Ok(Some(Emit::Row));
            }
            Place::Cell => self.enter_cell()?,
            Place::Formula => {
                self.pending.has_formula = true;
                parse_formula_tag(attributes, &mut self.pending, &mut self.attribute_text)?;
            }
            Place::Value => self.pending.has_value = true,
            Place::Inline => self.pending.has_inline = true,
            Place::Run => self.pending.rich = true,
            Place::InlineText | Place::RunText => self.text_start = self.value_text.len(),
            Place::Document => {}
        }
        Ok(None)
    }

    fn enter_cell(&mut self) -> Result<()> {
        let inferred = CellAddress {
            row: self.row.index,
            column: self.next_column,
        };
        self.pending = Pending::new(inferred);
        let attributes = self.xml.attributes();
        let style_unreadable =
            parse_cell_tag(attributes, &mut self.pending, &mut self.attribute_text)?;
        let address = self.pending.address;
        if address.row != self.row.index {
            return Err(FormatFault::CellOutsideRow.into());
        }
        if address.column >= self.columns_max {
            return Err(Limit::Columns.into());
        }
        // The cell's own style counts first; without one, the row's must read when it applies.
        let inherits = self.pending.style.is_none() && !style_unreadable;
        if style_unreadable || (inherits && self.row_style_unreadable) {
            return Err(FormatFault::StyleIndex.into());
        }
        self.cells_left = self.cells_left.checked_sub(1).ok_or(Limit::Cells)?;
        self.next_column = address.column + 1;
        self.value_text.clear();
        self.formula_text.clear();
        Ok(())
    }

    /// Takes the character data of a token.
    fn text(&mut self, span: Span, decode: Decode) -> Result<Option<Emit>> {
        let raw = self.xml.bytes(span);
        let target = match self.place {
            Place::Value => {
                // The whole value in one token, as every writer writes it: no copy.
                let whole = self.value_text.is_empty() && self.xml.at_end_tag();
                let direct = self.pending.scalar() && whole && !self.xml.text_has_reference();
                if direct && parse_scalar(raw, &mut self.pending) {
                    return Ok(None);
                }
                // A value in pieces, or one that did not read, is kept for the element's end.
                &mut self.value_text
            }
            Place::InlineText | Place::RunText => &mut self.value_text,
            Place::Formula => &mut self.formula_text,
            Place::Document
            | Place::Worksheet
            | Place::SheetData
            | Place::Row
            | Place::Cell
            | Place::Inline
            | Place::Run => return Ok(None),
        };
        decode(raw, target)?;
        Ok(None)
    }

    fn close(&mut self) -> Result<Option<Emit>> {
        self.place = match self.place {
            Place::Value => {
                self.close_value();
                Place::Cell
            }
            Place::Formula => {
                decode_escapes(&mut self.formula_text, 0);
                Place::Cell
            }
            Place::InlineText => {
                decode_escapes(&mut self.value_text, self.text_start);
                Place::Inline
            }
            Place::RunText => {
                decode_escapes(&mut self.value_text, self.text_start);
                Place::Run
            }
            Place::Run => Place::Inline,
            Place::Inline => Place::Cell,
            Place::Cell => {
                self.place = Place::Row;
                self.close_cell()?;
                return Ok(Some(Emit::Cell));
            }
            Place::Row => {
                self.xml.release_elements(self.held_before_row);
                Place::SheetData
            }
            Place::SheetData => {
                self.xml.keep(self.keeps_frame);
                Place::Worksheet
            }
            Place::Worksheet | Place::Document => Place::Document,
        };
        Ok(None)
    }

    /// Ends a `<v>`: text gets its escapes decoded, and a scalar that the
    /// one-token path did not parse is parsed from its collected pieces.
    #[inline]
    fn close_value(&mut self) {
        if self.pending.kind == CellType::Text {
            decode_escapes(&mut self.value_text, 0);
        }
        if self.pending.scalar() && !self.pending.scalar_parsed {
            self.close_scalar_pieces();
        }
    }

    /// A scalar whose `<v>` was empty, was cut by a comment or a `CDATA`
    /// section, holds a reference, or did not read the first time.
    #[cold]
    #[inline(never)]
    fn close_scalar_pieces(&mut self) {
        // An empty number is no value; an empty boolean is false, as any text but `1` and `true` is.
        let empty_number = self.pending.kind == CellType::Number && self.value_text.is_empty();
        if !empty_number {
            let _read = parse_scalar(self.value_text.as_bytes(), &mut self.pending);
        }
    }

    /// Ends a cell. Only a number cell can be without a value: every other
    /// type reads a missing `<v>` as empty text, which is false for a boolean
    /// and unreadable as a shared string index.
    #[inline]
    fn close_cell(&mut self) -> Result<()> {
        let pending = &self.pending;
        let usual = match pending.kind {
            CellType::Number => !pending.has_value || pending.scalar_parsed,
            CellType::SharedString => pending.has_value && pending.scalar_parsed,
            CellType::Boolean
            | CellType::InlineString
            | CellType::Text
            | CellType::Error
            | CellType::Date => false,
        };
        if !usual {
            self.close_unusual_cell()?;
        }
        if self.pending.rich || self.pending.phonetic {
            self.report_text_problems();
        }
        Ok(())
    }

    /// The body of [`Self::close_cell`] for a cell that is not a number or a
    /// shared string that read.
    #[inline(never)]
    fn close_unusual_cell(&mut self) -> Result<()> {
        let pending = &mut self.pending;
        let readable = match pending.kind {
            // A `<v>` without text is no value, and no fault.
            CellType::Number => {
                pending.has_value = false;
                self.value_text.is_empty()
            }
            CellType::SharedString => pending.has_value && pending.scalar_parsed,
            CellType::Boolean
            | CellType::InlineString
            | CellType::Text
            | CellType::Error
            | CellType::Date => true,
        };
        if readable {
            pending.has_value = pending.kind != CellType::Number;
            return Ok(());
        }
        // A formula's saved value is only a fallback for its result, so one that cannot be read is left out.
        pending.has_value = false;
        if pending.value_optional() {
            Ok(())
        } else if pending.kind == CellType::SharedString {
            Err(FormatFault::SharedStringIndex.into())
        } else {
            Err(FormatFault::Number.into())
        }
    }

    #[cold]
    #[inline(never)]
    fn report_text_problems(&mut self) {
        let cell = Some(self.pending.address);
        if self.pending.rich {
            report(&mut self.problems, ProblemCode::RichTextFlattened, cell);
        }
        if self.pending.phonetic {
            report(&mut self.problems, ProblemCode::PhoneticTextDropped, cell);
        }
    }

    fn cell(&self) -> Cell<'_> {
        let pending = &self.pending;
        let text = self.value_text.as_str();
        let value = if pending.has_value {
            match pending.kind {
                CellType::Number => Value::Number(pending.number),
                CellType::Boolean => Value::Boolean(pending.index != 0),
                CellType::SharedString => Value::SharedString(pending.index),
                CellType::InlineString => Value::InlineString(text),
                CellType::Text => Value::Text(text),
                CellType::Error => Value::Error(text),
                CellType::Date => Value::Date(text),
            }
        } else {
            Value::Blank
        };
        let formula = pending.has_formula.then_some(Formula {
            text: &self.formula_text,
            kind: pending.formula_kind,
            range: pending.formula_range,
            always: pending.formula_always,
        });
        Cell {
            address: pending.address,
            style: pending.style,
            value,
            formula,
            cell_metadata: pending.cell_metadata,
            value_metadata: pending.value_metadata,
        }
    }

    /// What to report for `error`. A rule of the format broken inside a row
    /// is reported once the row's markup was read to its end, so that markup
    /// that is itself broken, or past a limit, is reported instead.
    #[cold]
    #[inline(never)]
    fn settle(&mut self, error: Error) -> Error {
        let of_markup = match error.kind() {
            ErrorKind::Io(_) | ErrorKind::Zip(_) | ErrorKind::Xml(_) => true,
            ErrorKind::Limit(limit) => {
                !matches!(limit, Limit::Rows | Limit::Columns | Limit::Cells)
            }
            ErrorKind::Format(_) => false,
        };
        let in_cell = matches!(
            error.kind(),
            ErrorKind::Format(
                FormatFault::CellOutsideRow
                    | FormatFault::StyleIndex
                    | FormatFault::Number
                    | FormatFault::SharedStringIndex
                    | FormatFault::SharedFormulaIndex
            )
        );
        let placed = if in_cell {
            error.at_cell(self.pending.address)
        } else {
            error
        };
        let located = self.xml.locate(placed);
        if of_markup {
            return located;
        }
        while self.xml.depth() >= ROW_DEPTH {
            if let Err(later) = self.xml.next() {
                return self.xml.locate(later);
            }
        }
        located
    }
}

impl<I: Input> SheetSource for SheetReader<I> {
    fn next_event(&mut self) -> Result<Option<SheetEvent<'_>>> {
        match self.advance() {
            Ok(Some(Emit::Dimension(range))) => Ok(Some(SheetEvent::Dimension(range))),
            Ok(Some(Emit::Row)) => Ok(Some(SheetEvent::Row(self.row))),
            Ok(Some(Emit::Cell)) => Ok(Some(SheetEvent::Cell(self.cell()))),
            Ok(None) => Ok(None),
            Err(error) => Err(self.settle(error)),
        }
    }
}

/// `1` or `true`, as `xsd:boolean` spells true.
fn xml_true(value: &[u8]) -> bool {
    value == b"1" || value.eq_ignore_ascii_case(b"true")
}

/// An attribute's value with its references resolved; most values hold none
/// and are returned as they are. The tokenizer already checked the references.
#[inline(always)]
fn resolved<'a>(attribute: Attribute<'a>, scratch: &'a mut String) -> Result<&'a [u8]> {
    if attribute.has_reference {
        resolved_references(attribute.value, scratch)
    } else {
        Ok(attribute.value)
    }
}

#[cold]
#[inline(never)]
fn resolved_references<'a>(value: &[u8], scratch: &'a mut String) -> Result<&'a [u8]> {
    scratch.clear();
    decode_text(value, scratch)?;
    Ok(scratch.as_bytes())
}

/// What a row's attributes are read against.
#[derive(Clone, Copy)]
struct RowRead {
    /// The index of a row without `r`.
    next_row: u32,
    rows_max: u32,
}

/// The row a `<row>` tag describes, and whether its `s` applies to its cells
/// and cannot be read. A height, or a flag, that cannot be read is not set.
fn parse_row(
    attributes: Attributes<'_>,
    read: RowRead,
    scratch: &mut String,
) -> Result<(Row, bool)> {
    const NUMBER: u8 = 1;
    const STYLE: u8 = 2;
    const HEIGHT: u8 = 4;
    const CUSTOM_HEIGHT: u8 = 8;
    const CUSTOM_FORMAT: u8 = 16;
    const HIDDEN: u8 = 32;
    const COLLAPSED: u8 = 64;
    const OUTLINE: u8 = 128;
    let mut row = Row::plain(read.next_row);
    let mut met = Met::default();
    let (mut number, mut style, mut outline) = (None, None, Some(0.0));
    for attribute in attributes {
        let value = resolved(attribute, scratch)?;
        match local_name(attribute.name) {
            b"r" if met.first(NUMBER) => number = Some(parse_unsigned(value)),
            b"s" if met.first(STYLE) => style = Some(parse_index(value)),
            b"ht" if met.first(HEIGHT) => row.height = parse_number(value),
            b"customHeight" if met.first(CUSTOM_HEIGHT) => row.custom_height = xml_true(value),
            b"customFormat" if met.first(CUSTOM_FORMAT) => row.custom_format = xml_true(value),
            b"hidden" if met.first(HIDDEN) => row.hidden = xml_true(value),
            b"collapsed" if met.first(COLLAPSED) => row.collapsed = xml_true(value),
            b"outlineLevel" if met.first(OUTLINE) => outline = parse_number(value),
            _ => {}
        }
    }
    if let Some(written) = number {
        let index = written.and_then(|number| number.checked_sub(1));
        let within = index
            .ok_or(FormatFault::RowNumber)?
            .min(u64::from(u32::MAX));
        row.index = u32::try_from(within).unwrap_or(u32::MAX);
    }
    if row.index >= read.rows_max {
        return Err(Limit::Rows.into());
    }
    let level = outline
        .and_then(|written| (0..=OUTLINE_LEVEL_MAX).find(|level| f64::from(*level) == written));
    row.outline_level = level.ok_or(FormatFault::OutlineLevel)?;
    row.style = style.flatten();
    Ok((row, row.custom_format && style == Some(None)))
}

/// Reads a `<c>` tag into `pending`; true when its `s` cannot be read.
fn parse_cell_tag(
    attributes: Attributes<'_>,
    pending: &mut Pending,
    scratch: &mut String,
) -> Result<bool> {
    const REFERENCE: u8 = 1;
    const STYLE: u8 = 2;
    const TYPE: u8 = 4;
    const CELL_METADATA: u8 = 8;
    const VALUE_METADATA: u8 = 16;
    let mut met = Met::default();
    let mut style_unreadable = false;
    for attribute in attributes {
        let value = resolved(attribute, scratch)?;
        match local_name(attribute.name) {
            b"r" if met.first(REFERENCE) => {
                pending.address = parse_cell(value)
                    .ok_or_else(|| Error::from(FormatFault::CellReference).with_input(value))?;
            }
            b"s" if met.first(STYLE) => {
                pending.style = parse_index(value);
                style_unreadable = pending.style.is_none();
            }
            b"t" if met.first(TYPE) => pending.kind = parse_cell_type(value),
            // A record number that cannot be read names no record.
            b"cm" if met.first(CELL_METADATA) => {
                pending.cell_metadata = parse_index(value).unwrap_or(0);
            }
            b"vm" if met.first(VALUE_METADATA) => {
                pending.value_metadata = parse_index(value).unwrap_or(0);
            }
            _ => {}
        }
    }
    Ok(style_unreadable)
}

/// The type `t` names; a type this reader does not know holds a number.
const fn parse_cell_type(value: &[u8]) -> CellType {
    match value {
        b"s" => CellType::SharedString,
        b"b" => CellType::Boolean,
        b"str" => CellType::Text,
        b"inlineStr" => CellType::InlineString,
        b"e" => CellType::Error,
        b"d" => CellType::Date,
        _ => CellType::Number,
    }
}

fn parse_formula_tag(
    attributes: Attributes<'_>,
    pending: &mut Pending,
    scratch: &mut String,
) -> Result<()> {
    const TYPE: u8 = 1;
    const RANGE: u8 = 2;
    const SHARED: u8 = 4;
    const ALWAYS: u8 = 8;
    let mut met = Met::default();
    let mut shared_index = None;
    for attribute in attributes {
        let value = resolved(attribute, scratch)?;
        match local_name(attribute.name) {
            b"t" if met.first(TYPE) => {
                pending.formula_kind = match value {
                    b"normal" => FormulaKind::Normal,
                    b"array" => FormulaKind::Array,
                    b"shared" => FormulaKind::Shared(0),
                    b"dataTable" => FormulaKind::DataTable,
                    _ => FormulaKind::Unknown,
                };
            }
            b"ref" if met.first(RANGE) => pending.formula_range = parse_range(value),
            b"si" if met.first(SHARED) => shared_index = parse_index(value),
            b"ca" if met.first(ALWAYS) => pending.formula_always = xml_true(value),
            _ => {}
        }
    }
    if matches!(pending.formula_kind, FormulaKind::Shared(_)) {
        pending.formula_kind =
            FormulaKind::Shared(shared_index.ok_or(FormatFault::SharedFormulaIndex)?);
    }
    Ok(())
}

/// Parses the value of a number, boolean or shared string cell from its
/// bytes, and says whether it read. One that did not stays unparsed, for the
/// cell's end to judge.
fn parse_scalar(raw: &[u8], pending: &mut Pending) -> bool {
    match pending.kind {
        CellType::Number => {
            let number = parse_number(raw);
            pending.number = number.unwrap_or(0.0);
            pending.scalar_parsed = number.is_some();
        }
        CellType::SharedString => {
            let index = parse_index(raw);
            pending.index = index.unwrap_or(0);
            pending.scalar_parsed = index.is_some();
        }
        CellType::Boolean => {
            pending.index = u32::from(xml_true(raw));
            pending.scalar_parsed = true;
        }
        CellType::InlineString | CellType::Text | CellType::Error | CellType::Date => {}
    }
    pending.scalar_parsed
}
