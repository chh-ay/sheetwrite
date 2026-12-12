//! Reads a worksheet part as a pull stream of rows and cells.
//!
//! Nothing is allocated per cell: a number, a boolean and a shared string
//! index are parsed from the window's bytes, an address goes straight to its
//! row and column, and text is decoded into two buffers the reader keeps and
//! clears. Everything outside `sheetData` is skipped without being built.

use super::{Cell, Formula, FormulaKind, Row, SheetEvent, SheetSource, Value};
use crate::error::{Error, FormatFault, Limit, Result, XmlFault};
use crate::io::Input;
use crate::limits::Limits;
use crate::number::{parse_index, parse_number};
use crate::problem::{report, Problem, ProblemCode};
use crate::reference::{parse_cell, parse_range, CellAddress, CellRange};
use crate::schema::MAIN_NAMESPACES;
use crate::xml::reader::{
    attributes as xml_attributes, declares_namespace, local_name, Span, Token, XmlReader,
};
use crate::xml::text::{decode_escapes, decode_text, push_utf8};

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
    /// Whether `number` or `index` already holds the value of a scalar cell.
    scalar_parsed: bool,
    number: f64,
    index: u32,
    has_formula: bool,
    formula_kind: FormulaKind,
    formula_range: Option<CellRange>,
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
            scalar_parsed: false,
            number: 0.0,
            index: 0,
            has_formula: false,
            formula_kind: FormulaKind::Normal,
            formula_range: None,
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
    row: Row,
    next_row: u32,
    next_column: u32,
    pending: Pending,
    value_text: String,
    formula_text: String,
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
            row: Row::plain(0),
            next_row: 0,
            next_column: 0,
            pending: Pending::new(CellAddress { row: 0, column: 0 }),
            value_text: String::new(),
            formula_text: String::new(),
            text_start: 0,
            problems: Vec::new(),
        }
    }

    /// The problems found since the last call: what was read but not kept as the file had it.
    pub fn take_problems(&mut self) -> Vec<Problem> {
        std::mem::take(&mut self.problems)
    }

    fn advance(&mut self) -> Result<Option<Emit>> {
        loop {
            let emitted = match self.xml.next()? {
                Token::Start { name, attributes } => self.open(name, attributes)?,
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

    fn open(&mut self, name: Span, attributes: Span) -> Result<Option<Emit>> {
        let pending = &self.pending;
        let place = match (self.place, local_name(self.xml.bytes(name))) {
            (Place::Document, b"worksheet") => Place::Worksheet,
            (Place::Document, _) => return Err(FormatFault::Root.into()),
            (Place::Worksheet, b"sheetData") => Place::SheetData,
            (Place::Worksheet, b"dimension") => return self.read_dimension(attributes),
            (Place::SheetData, b"row") => Place::Row,
            (Place::Row, b"c") => Place::Cell,
            (Place::Cell, b"v") if !pending.has_value => Place::Value,
            (Place::Cell, b"f") if !pending.has_formula => Place::Formula,
            (Place::Cell, b"is") if pending.kind == CellType::InlineString => Place::Inline,
            (Place::Inline, b"t") => Place::InlineText,
            (Place::Inline, b"r") => Place::Run,
            (Place::Run, b"t") => Place::RunText,
            (place, element) => {
                self.pending.phonetic |=
                    place == Place::Inline && matches!(element, b"rPh" | b"phoneticPr");
                self.xml.skip_element()?;
                return Ok(None);
            }
        };
        self.place = place;
        self.enter(place, name, attributes)
    }

    /// The range of a `<dimension>`, when it has a valid one.
    #[cold]
    #[inline(never)]
    fn read_dimension(&mut self, attributes: Span) -> Result<Option<Emit>> {
        let mut range = None;
        for attribute in xml_attributes(self.xml.bytes(attributes)) {
            let (name, value) = attribute?;
            if name == b"ref" {
                range = parse_range(value);
            }
        }
        self.xml.skip_element()?;
        Ok(range.map(Emit::Dimension))
    }

    /// Reads the attributes of the element just opened.
    fn enter(&mut self, place: Place, name: Span, attributes: Span) -> Result<Option<Emit>> {
        let raw = self.xml.bytes(attributes);
        match place {
            Place::Worksheet => {
                if !declares_namespace(self.xml.bytes(name), raw, MAIN_NAMESPACES) {
                    return Err(FormatFault::Root.into());
                }
            }
            Place::Row => {
                self.row = parse_row(raw, self.next_row)?;
                if self.row.index >= self.rows_max {
                    return Err(Limit::Rows.into());
                }
                self.next_row = self.row.index + 1;
                self.next_column = 0;
                return Ok(Some(Emit::Row));
            }
            Place::Cell => self.enter_cell(attributes)?,
            Place::Formula => {
                self.pending.has_formula = true;
                parse_formula_tag(raw, &mut self.pending)?;
            }
            Place::Value | Place::Inline => self.pending.has_value = true,
            Place::Run => self.pending.rich = true,
            Place::InlineText | Place::RunText => self.text_start = self.value_text.len(),
            Place::Document | Place::SheetData => {}
        }
        Ok(None)
    }

    fn enter_cell(&mut self, attributes: Span) -> Result<()> {
        let inferred = CellAddress {
            row: self.row.index,
            column: self.next_column,
        };
        self.pending = Pending::new(inferred);
        parse_cell_tag(self.xml.bytes(attributes), &mut self.pending)?;
        let address = self.pending.address;
        if address.row != self.row.index {
            return Err(FormatFault::Reference.into());
        }
        if address.column >= self.columns_max {
            return Err(Limit::Columns.into());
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
                if self.pending.scalar() && whole {
                    parse_scalar(raw, &mut self.pending)?;
                    return Ok(None);
                }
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
                self.close_value()?;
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
                self.report_text_problems();
                return Ok(Some(Emit::Cell));
            }
            Place::Row => Place::SheetData,
            Place::SheetData => Place::Worksheet,
            Place::Worksheet | Place::Document => Place::Document,
        };
        Ok(None)
    }

    /// Ends a `<v>`: text gets its escapes decoded, and a scalar that the
    /// one-token path did not parse is parsed from its collected pieces.
    #[inline]
    fn close_value(&mut self) -> Result<()> {
        if self.pending.kind == CellType::Text {
            decode_escapes(&mut self.value_text, 0);
        }
        if self.pending.scalar() && !self.pending.scalar_parsed {
            return self.close_scalar_pieces();
        }
        Ok(())
    }

    /// A scalar whose `<v>` was empty, or was cut by a comment or a `CDATA` section.
    #[cold]
    #[inline(never)]
    fn close_scalar_pieces(&mut self) -> Result<()> {
        if self.value_text.trim_ascii().is_empty() {
            self.pending.has_value = false;
            return Ok(());
        }
        parse_scalar(self.value_text.as_bytes(), &mut self.pending)
    }

    #[inline]
    fn report_text_problems(&mut self) {
        if self.pending.rich || self.pending.phonetic {
            self.report_text_problems_cold();
        }
    }

    #[cold]
    #[inline(never)]
    fn report_text_problems_cold(&mut self) {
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

    #[cold]
    fn locate(&self, error: Error) -> Error {
        self.xml.locate(error)
    }
}

impl<I: Input> SheetSource for SheetReader<I> {
    fn next_event(&mut self) -> Result<Option<SheetEvent<'_>>> {
        match self.advance() {
            Ok(Some(Emit::Dimension(range))) => Ok(Some(SheetEvent::Dimension(range))),
            Ok(Some(Emit::Row)) => Ok(Some(SheetEvent::Row(self.row))),
            Ok(Some(Emit::Cell)) => Ok(Some(SheetEvent::Cell(self.cell()))),
            Ok(None) => Ok(None),
            Err(error) => Err(self.locate(error)),
        }
    }
}

/// `1` or `true`, as `xsd:boolean` spells true.
fn xml_true(value: &[u8]) -> bool {
    value == b"1" || value.eq_ignore_ascii_case(b"true")
}

fn parse_row(raw: &[u8], next_row: u32) -> Result<Row> {
    let mut row = Row::plain(next_row);
    for attribute in xml_attributes(raw) {
        let (name, value) = attribute?;
        match name {
            b"r" => {
                let number = parse_index(value).filter(|number| *number > 0);
                row.index = number.ok_or(FormatFault::Reference)? - 1;
            }
            b"s" => row.style = Some(parse_index(value).ok_or(FormatFault::Attribute)?),
            b"ht" => row.height = parse_number(value),
            b"customHeight" => row.custom_height = xml_true(value),
            b"customFormat" => row.custom_format = xml_true(value),
            b"hidden" => row.hidden = xml_true(value),
            b"collapsed" => row.collapsed = xml_true(value),
            b"outlineLevel" => {
                let level = parse_index(value).and_then(|level| u8::try_from(level).ok());
                row.outline_level = level.ok_or(FormatFault::Attribute)?;
            }
            _ => {}
        }
    }
    Ok(row)
}

fn parse_cell_tag(raw: &[u8], pending: &mut Pending) -> Result<()> {
    for attribute in xml_attributes(raw) {
        let (name, value) = attribute?;
        match name {
            b"r" => pending.address = parse_cell(value).ok_or(FormatFault::Reference)?,
            b"s" => pending.style = Some(parse_index(value).ok_or(FormatFault::Attribute)?),
            b"t" => pending.kind = parse_cell_type(value)?,
            b"cm" => pending.cell_metadata = parse_index(value).ok_or(FormatFault::Attribute)?,
            b"vm" => pending.value_metadata = parse_index(value).ok_or(FormatFault::Attribute)?,
            _ => {}
        }
    }
    Ok(())
}

fn parse_cell_type(value: &[u8]) -> Result<CellType> {
    Ok(match value {
        b"n" => CellType::Number,
        b"s" => CellType::SharedString,
        b"b" => CellType::Boolean,
        b"str" => CellType::Text,
        b"inlineStr" => CellType::InlineString,
        b"e" => CellType::Error,
        b"d" => CellType::Date,
        _ => return Err(FormatFault::Attribute.into()),
    })
}

fn parse_formula_tag(raw: &[u8], pending: &mut Pending) -> Result<()> {
    let mut shared_index = None;
    for attribute in xml_attributes(raw) {
        let (name, value) = attribute?;
        match name {
            b"t" => {
                pending.formula_kind = match value {
                    b"normal" => FormulaKind::Normal,
                    b"array" => FormulaKind::Array,
                    b"shared" => FormulaKind::Shared(0),
                    b"dataTable" => FormulaKind::DataTable,
                    _ => FormulaKind::Unknown,
                };
            }
            b"ref" => pending.formula_range = parse_range(value),
            b"si" => shared_index = parse_index(value),
            _ => {}
        }
    }
    if matches!(pending.formula_kind, FormulaKind::Shared(_)) {
        pending.formula_kind = FormulaKind::Shared(shared_index.ok_or(FormatFault::Attribute)?);
    }
    Ok(())
}

/// Parses the value of a number, boolean or shared string cell from its bytes.
fn parse_scalar(raw: &[u8], pending: &mut Pending) -> Result<()> {
    match pending.kind {
        CellType::Number => pending.number = parse_number(raw).ok_or(FormatFault::Number)?,
        CellType::SharedString => pending.index = parse_index(raw).ok_or(FormatFault::Number)?,
        CellType::Boolean => pending.index = u32::from(xml_true(raw.trim_ascii())),
        CellType::InlineString | CellType::Text | CellType::Error | CellType::Date => {}
    }
    pending.scalar_parsed = true;
    Ok(())
}
