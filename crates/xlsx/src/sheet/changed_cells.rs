//! Changes cells in the XML of a sheet. Every byte that belongs to no changed cell is copied, so
//! what this program doesn't know stays in the file.

use std::iter::Peekable;
use std::ops::Range;
use std::slice::Iter;

use rustc_hash::FxHashMap;
use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::{Area, CellError, CellPos, Row};

use super::filled_columns::FilledColumns;
use super::{parse_row, CellTag, FormulaKind, FormulaTag};
use crate::address::parse_area;
use crate::convert::usize_from_u64;
use crate::error::{Result, SheetFault};
use crate::escaped_text::push_with_escapes;
use crate::number::{parse_flag, parse_index};
use crate::spreadsheet::{check_root, read_text};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{Attribute, StartTag};
use crate::xml::text::push_escaped;

/// Numbers outside this range are written with an exponent, as Excel does.
const PLAIN_NUMBERS: Range<f64> = 1e-9..1e21;

#[derive(Debug, Clone, Copy)]
pub struct CellChange<'a> {
    pub at: CellPos,
    pub content: NewContent<'a>,
}

/// What a cell holds from now on. It keeps its format.
#[derive(Debug, Clone, Copy)]
pub enum NewContent<'a> {
    Value(NewValue<'a>),
    /// The text as a file spells it, without `=`.
    Formula {
        text: &'a str,
        result: NewValue<'a>,
    },
    /// The formula stays, and so does the one that fills this cell. Only the result is new.
    Result(NewValue<'a>),
    /// The same for the first cell of a formula that now fills `area`. The other cells of the old
    /// and the new area need a change of their own.
    ResultWithArea {
        value: NewValue<'a>,
        area: Area,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NewValue<'a> {
    Blank,
    Number(f64),
    Bool(bool),
    Error(CellError),
    Text(&'a str),
}

/// Writes a formula of the first cell as it reads in the second.
pub(crate) type MoveFormula<'m> = dyn FnMut(&str, CellPos, CellPos) -> String + 'm;

pub(crate) struct ChangedSheet {
    pub(crate) xml: String,
    /// Whether other cells have formulas than before.
    pub(crate) has_other_formulas: bool,
}

/// Changes the cells of the sheet `xml`. `changes` go by row and then by column, one for a cell.
pub(crate) fn change_cells(
    xml: &str,
    part: &str,
    changes: &[CellChange<'_>],
    move_formula: &mut MoveFormula<'_>,
) -> Result<ChangedSheet> {
    debug_assert!(
        changes.is_sorted_by(|one, next| one.at < next.at),
        "one change for a cell, in the order of the file"
    );

    let mut rewriter = Rewriter {
        xml,
        reader: XmlReader::new(xml.as_bytes(), part),
        output: String::with_capacity(xml.len()),
        copied_end: 0,
        changes: changes.iter().peekable(),
        prefix: String::new(),
        column_styles: Vec::new(),
        filled: FilledColumns::default(),
        emptied: Vec::new(),
        unshared: FxHashMap::default(),
        has_other_formulas: false,
        move_formula,
    };
    rewriter.rewrite(bounds_of(changes))?;

    if rewriter.changes.peek().is_some() {
        return Err(rewriter.reader.locate(SheetFault::NoPlaceForCells));
    }

    rewriter.copy_until(xml.len());
    Ok(ChangedSheet {
        xml: rewriter.output,
        has_other_formulas: rewriter.has_other_formulas,
    })
}

struct Rewriter<'a, 'm> {
    xml: &'a str,
    reader: XmlReader<&'a [u8]>,
    output: String,
    /// The bytes of `xml` before this are in the output, changed or not.
    copied_end: usize,
    changes: Peekable<Iter<'a, CellChange<'a>>>,
    /// `x:` where the file writes `<x:row>`.
    prefix: String,
    column_styles: Vec<ColumnStyle>,
    filled: FilledColumns,
    /// Areas that a formula filled before it was replaced.
    emptied: Vec<Area>,
    /// Shared formulas whose first cell was replaced, by their number.
    unshared: FxHashMap<u32, SharedText>,
    has_other_formulas: bool,
    move_formula: &'m mut MoveFormula<'m>,
}

struct ColumnStyle {
    columns: Range<u32>,
    style: u32,
}

struct SharedText {
    at: CellPos,
    text: String,
}

#[derive(Clone, Copy)]
struct TagShape {
    byte_count: usize,
    is_self_closing: bool,
}

/// Where a start tag lies.
#[derive(Clone, Copy)]
struct TagPlace {
    start: usize,
    end: usize,
    is_self_closing: bool,
}

/// A `<c>` up to its end tag.
struct OldCell {
    at: CellPos,
    start: usize,
    end: usize,
    kept: KeptAttributes,
    formula: Option<OldFormula>,
}

/// The attributes of a cell that changes, each with a space before it. Empty for another cell.
#[derive(Default)]
struct KeptAttributes {
    /// What belongs to the cell whatever it holds, such as its format.
    of_cell: String,
    /// The mark (`cm`) of a formula that spills.
    of_formula: String,
}

/// The `<f>` of a cell.
struct OldFormula {
    place: Range<usize>,
    /// `None` for a what-if data table.
    kind: Option<FormulaKind>,
    area: Option<Area>,
    text: String,
    /// Its start tag without `ref` and without the closing `>`. Empty without an area.
    open_tag: String,
}

impl CellChange<'_> {
    /// Whether it lies in `row` and before `end`.
    fn is_in(&self, row: Row, end: Option<CellPos>) -> bool {
        self.at.row == row && end.is_none_or(|cell| self.at < cell)
    }
}

impl TagShape {
    fn of(tag: StartTag<'_>) -> Self {
        Self {
            byte_count: tag.byte_count(),
            is_self_closing: tag.is_self_closing(),
        }
    }
}

impl Rewriter<'_, '_> {
    fn rewrite(&mut self, changed: Option<Area>) -> Result<()> {
        check_root(&mut self.reader, b"worksheet")?;

        loop {
            match self.reader.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"dimension" => {
                        let used = tag.attribute(b"ref");
                        let used = used.and_then(|area| parse_area(area.bytes()));
                        let name = text_of(tag.name());
                        let shape = TagShape::of(tag);
                        let place = self.place_of(shape);
                        self.reader.skip_element()?;
                        let widened = around(used, changed);
                        if widened != used {
                            self.copy_until(place.start);
                            self.write_dimension(&name, widened);
                            self.copied_end = self.position();
                        }
                    }
                    b"cols" => self.read_column_styles()?,
                    b"sheetData" => {
                        let prefix = text_of(tag.prefix());
                        let shape = TagShape::of(tag);
                        if !prefix.is_empty() {
                            self.prefix = format!("{prefix}:");
                        }

                        let place = self.place_of(shape);
                        self.rewrite_rows(place)?;
                    }
                    _ => self.reader.skip_element()?,
                },
                Token::Finish => return Ok(()),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn read_column_styles(&mut self) -> Result<()> {
        loop {
            match self.reader.next_token()? {
                Token::Start(tag) => {
                    let index = |name: &[u8]| {
                        let value = tag.attribute(name);
                        value.and_then(|written| parse_index(written.bytes()))
                    };
                    if let (Some(first), Some(last), Some(style)) =
                        (index(b"min"), index(b"max"), index(b"style"))
                    {
                        self.column_styles.push(ColumnStyle {
                            columns: first.saturating_sub(1)..last,
                            style,
                        });
                    }

                    self.reader.skip_element()?;
                }
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    fn rewrite_rows(&mut self, sheet_data: TagPlace) -> Result<()> {
        if sheet_data.is_self_closing {
            self.reader.skip_element()?;
            if self.changes.peek().is_some() {
                self.open_element(sheet_data);
                self.write_new_rows(None)?;
                self.close_element("sheetData");
            }

            return Ok(());
        }

        let mut next_row = 0;
        loop {
            match self.reader.next_token()? {
                Token::Start(tag) if tag.local_name() == b"row" => {
                    let row = parse_row(tag, next_row);
                    let shape = TagShape::of(tag);
                    let style = row_style(tag);

                    let row = row.map_err(|fault| self.reader.locate(fault))?;
                    next_row = row.index() + 1;
                    let place = self.place_of(shape);
                    let has_rows_before = self
                        .changes
                        .peek()
                        .is_some_and(|change| change.at.row < row);
                    if has_rows_before {
                        self.copy_until(place.start);
                        self.write_new_rows(Some(row))?;
                    }
                    self.rewrite_row(row, place, style)?;
                }
                Token::Start(_) => self.reader.skip_element()?,
                Token::End | Token::Finish => {
                    if self.changes.peek().is_some() {
                        self.copy_until(self.start_of_end_tag());
                        self.write_new_rows(None)?;
                    }

                    return Ok(());
                }
                Token::Text(_) => {}
            }
        }
    }

    fn rewrite_row(&mut self, row: Row, place: TagPlace, style: Option<u32>) -> Result<()> {
        if place.is_self_closing {
            self.reader.skip_element()?;
            if self.has_change_in(row, None) {
                self.open_element(place);
                self.write_new_cells(row, None, style)?;
                self.close_element("row");
            }

            return Ok(());
        }

        let mut next_column = 0;
        loop {
            match self.reader.next_token()? {
                Token::Start(tag) if tag.local_name() == b"c" => {
                    let cell = CellTag::parse(tag, row, next_column);
                    let shape = TagShape::of(tag);
                    let is_changed = cell.as_ref().is_ok_and(|cell| {
                        let next = self.changes.peek();
                        next.is_some_and(|change| change.at == cell.at) || !self.emptied.is_empty()
                    });
                    let kept = if is_changed {
                        KeptAttributes::of(tag)
                    } else {
                        KeptAttributes::default()
                    };

                    let at = cell.map_err(|fault| self.reader.locate(fault))?.at;
                    next_column = at.col.index() + 1;
                    let start = self.place_of(shape).start;
                    if self.has_change_in(row, Some(at)) {
                        self.copy_until(start);
                        self.write_new_cells(row, Some(at), style)?;
                    }

                    let formula = self.read_formula(at)?;
                    self.rewrite_cell(&OldCell {
                        at,
                        start,
                        end: self.position(),
                        kept,
                        formula,
                    })?;
                }
                Token::Start(_) => self.reader.skip_element()?,
                Token::End | Token::Finish => {
                    if self.has_change_in(row, None) {
                        self.copy_until(self.start_of_end_tag());
                        self.write_new_cells(row, None, style)?;
                    }

                    return Ok(());
                }
                Token::Text(_) => {}
            }
        }
    }

    /// Reads the rest of a `<c>`.
    fn read_formula(&mut self, at: CellPos) -> Result<Option<OldFormula>> {
        let mut formula = None;
        loop {
            match self.reader.next_token()? {
                Token::Start(tag) if tag.local_name() == b"f" => {
                    let parsed = FormulaTag::parse(tag, at);
                    let shape = TagShape::of(tag);
                    let has_area = parsed.as_ref().is_ok_and(|formula| formula.area.is_some());
                    let open_tag = if has_area {
                        tag_without_area(tag)
                    } else {
                        String::new()
                    };

                    let FormulaTag { kind, area } =
                        parsed.map_err(|fault| self.reader.locate(fault))?;
                    let start = self.place_of(shape).start;
                    let mut text = String::new();
                    read_text(&mut self.reader, &mut text)?;
                    formula = Some(OldFormula {
                        place: start..self.position(),
                        kind,
                        area,
                        text,
                        open_tag,
                    });
                }
                Token::Start(_) => self.reader.skip_element()?,
                Token::End | Token::Finish => return Ok(formula),
                Token::Text(_) => {}
            }
        }
    }

    fn rewrite_cell(&mut self, cell: &OldCell) -> Result<()> {
        let change = self.changes.next_if(|change| change.at == cell.at);
        let is_filled = self.filled.contains(cell.at);
        let Some(change) = change else {
            self.keep_cell(cell);
            return Ok(());
        };

        match change.content {
            NewContent::Value(_) | NewContent::Formula { .. } if is_filled => {
                return Err(self.reader.locate(SheetFault::InsideArray));
            }
            NewContent::Value(value) => {
                self.forget_formula(cell);
                self.start_cell(cell, false);
                self.finish_cell("", value, false);
            }
            NewContent::Formula { text, result } => {
                self.forget_formula(cell);
                self.has_other_formulas = true;
                self.start_cell(cell, false);
                let formula = self.written_formula(text);
                self.finish_cell(&formula, result, true);
            }
            NewContent::Result(value) => {
                let formula = self.kept_formula(cell);
                self.start_cell(cell, true);
                self.finish_cell(&formula, value, true);
            }
            NewContent::ResultWithArea { value, area } => {
                self.filled.add(area);
                let formula = self.formula_with_area(cell, area);
                self.start_cell(cell, true);
                self.finish_cell(&formula, value, true);
            }
        }

        self.copied_end = cell.end;
        Ok(())
    }
}

impl<'a> Rewriter<'a, '_> {
    /// Copies a cell without a change of its own, unless a changed formula reached into it.
    fn keep_cell(&mut self, cell: &OldCell) {
        let Some(formula) = &cell.formula else {
            if self.emptied.iter().any(|area| area.contains(cell.at)) {
                self.start_cell(cell, false);
                self.finish_cell("", NewValue::Blank, false);
                self.copied_end = cell.end;
            }

            return;
        };

        if let Some(area) = formula.area {
            self.filled.add(area);
        }

        if let Some(text) = self.unshared_text(cell.at, formula) {
            self.copy_until(formula.place.start);
            let written = self.written_formula(&text);
            self.output.push_str(&written);
            self.copied_end = formula.place.end;
        }
    }

    /// Notes which other cells need the formula that the cell loses.
    fn forget_formula(&mut self, cell: &OldCell) {
        let Some(formula) = &cell.formula else {
            return;
        };

        self.has_other_formulas = true;
        self.emptied.extend(formula.area);
        if let (Some(FormulaKind::Shared(index)), false) = (formula.kind, formula.text.is_empty()) {
            let text = formula.text.clone();
            self.unshared
                .insert(index, SharedText { at: cell.at, text });
        }
    }

    /// The own text of a cell that used a shared formula whose first cell is gone.
    fn unshared_text(&mut self, at: CellPos, formula: &OldFormula) -> Option<String> {
        let Some(FormulaKind::Shared(index)) = formula.kind else {
            return None;
        };

        if !formula.text.is_empty() {
            // The number stands for a new formula from here on.
            self.unshared.remove(&index);
            return None;
        }

        let shared = self.unshared.get(&index)?;
        Some((self.move_formula)(&shared.text, shared.at, at))
    }

    fn kept_formula(&mut self, cell: &OldCell) -> String {
        let Some(formula) = &cell.formula else {
            return String::new();
        };

        if let Some(area) = formula.area {
            self.filled.add(area);
        }

        match self.unshared_text(cell.at, formula) {
            Some(text) => self.written_formula(&text),
            None => self.xml[formula.place.clone()].to_owned(),
        }
    }

    fn formula_with_area(&mut self, cell: &OldCell, area: Area) -> String {
        let Some(formula) = cell.formula.as_ref().filter(|old| old.area.is_some()) else {
            return self.kept_formula(cell);
        };

        let mut written = format!("{} ref=\"", formula.open_tag);
        write_area(area, &mut written);
        written.push_str("\">");
        push_text(&mut written, &formula.text);
        written.push_str(&format!("</{}f>", self.prefix));
        written
    }

    fn written_formula(&self, text: &str) -> String {
        let prefix = &self.prefix;
        let mut written = format!("<{prefix}f>");
        push_text(&mut written, text);
        written.push_str(&format!("</{prefix}f>"));
        written
    }

    /// Writes the changes before `end` as rows of their own.
    fn write_new_rows(&mut self, end: Option<Row>) -> Result<()> {
        while let Some(change) = self.changes.peek() {
            let row = change.at.row;
            if end.is_some_and(|end_row| row >= end_row) {
                break;
            }

            let before_row = self.output.len();
            let open_tag = format!("<{}row r=\"{}\">", self.prefix, row.index() + 1);
            self.output.push_str(&open_tag);
            let before_cells = self.output.len();

            self.write_new_cells(row, None, None)?;
            if self.output.len() == before_cells {
                self.output.truncate(before_row);
            } else {
                self.close_element("row");
            }
        }

        Ok(())
    }

    /// Writes the changes in `row` before `end` as new cells.
    fn write_new_cells(
        &mut self,
        row: Row,
        end: Option<CellPos>,
        row_style: Option<u32>,
    ) -> Result<()> {
        while let Some(CellChange { at, content }) = self.take_change_in(row, end) {
            let (formula, value, is_result) = match content {
                NewContent::Value(_) | NewContent::Formula { .. } if self.filled.contains(at) => {
                    return Err(self.reader.locate(SheetFault::InsideArray));
                }
                NewContent::Value(value) => (String::new(), value, false),
                NewContent::Formula { text, result } => {
                    self.has_other_formulas = true;
                    (self.written_formula(text), result, true)
                }
                NewContent::Result(value) | NewContent::ResultWithArea { value, .. } => {
                    (String::new(), value, true)
                }
            };
            if formula.is_empty() && value == NewValue::Blank {
                continue;
            }

            let column = at.col.index();
            let of_column = self
                .column_styles
                .iter()
                .find(|styled| styled.columns.contains(&column));
            let style = row_style.or_else(|| of_column.map(|styled| styled.style));

            self.open_cell(at);
            if let Some(index) = style.filter(|index| *index > 0) {
                self.output.push_str(&format!(" s=\"{index}\""));
            }
            self.finish_cell(&formula, value, is_result);
        }

        Ok(())
    }

    fn start_cell(&mut self, cell: &OldCell, keeps_mark: bool) {
        self.copy_until(cell.start);
        self.open_cell(cell.at);
        self.output.push_str(&cell.kept.of_cell);
        if keeps_mark {
            self.output.push_str(&cell.kept.of_formula);
        }
    }

    fn open_cell(&mut self, at: CellPos) {
        self.output.push_str(&format!("<{}c r=\"", self.prefix));
        write_area(Area::new(at, at), &mut self.output);
        self.output.push('"');
    }

    /// Writes the type, the formula and the value of the cell that was opened last.
    fn finish_cell(&mut self, formula: &str, value: NewValue<'_>, is_result: bool) {
        let value_type = match value {
            NewValue::Blank | NewValue::Number(_) => "",
            NewValue::Bool(_) => " t=\"b\"",
            NewValue::Error(_) => " t=\"e\"",
            NewValue::Text(_) if is_result => " t=\"str\"",
            NewValue::Text(_) => " t=\"inlineStr\"",
        };
        self.output.push_str(value_type);
        if formula.is_empty() && value == NewValue::Blank {
            self.output.push_str("/>");
            return;
        }

        self.output.push('>');
        self.output.push_str(formula);
        self.write_value(value, is_result);
        self.close_element("c");
    }

    fn write_value(&mut self, value: NewValue<'_>, is_result: bool) {
        let prefix = &self.prefix;
        let text = match value {
            NewValue::Blank => return,
            NewValue::Text(text) if !is_result => {
                let open_tags = format!("<{prefix}is><{prefix}t xml:space=\"preserve\">");
                self.output.push_str(&open_tags);
                push_text(&mut self.output, text);
                self.output.push_str(&format!("</{prefix}t></{prefix}is>"));
                return;
            }
            NewValue::Text(text) => text.to_owned(),
            NewValue::Number(number) => number_text(number),
            NewValue::Bool(is_true) => u8::from(is_true).to_string(),
            NewValue::Error(error) => saved_error(error).to_owned(),
        };

        self.output.push_str(&format!("<{prefix}v>"));
        push_text(&mut self.output, &text);
        self.output.push_str(&format!("</{prefix}v>"));
    }

    fn write_dimension(&mut self, name: &str, area: Option<Area>) {
        self.output.push_str(&format!("<{name} ref=\""));
        if let Some(used) = area {
            write_area(used, &mut self.output);
        }
        self.output.push_str("\"/>");
    }

    /// Writes a self-closing tag of the file as one that has content.
    fn open_element(&mut self, place: TagPlace) {
        self.copy_until(place.start);
        let tag = &self.xml[place.start..place.end];
        self.output.push_str(tag.trim_end_matches("/>").trim_end());
        self.output.push('>');
        self.copied_end = place.end;
    }

    fn close_element(&mut self, name: &str) {
        self.output.push_str(&format!("</{}{name}>", self.prefix));
    }

    fn copy_until(&mut self, end: usize) {
        debug_assert!(
            self.copied_end <= end,
            "the file is copied from front to back"
        );
        self.output.push_str(&self.xml[self.copied_end..end]);
        self.copied_end = end;
    }

    fn has_change_in(&mut self, row: Row, end: Option<CellPos>) -> bool {
        let next = self.changes.peek();
        next.is_some_and(|change| change.is_in(row, end))
    }

    fn take_change_in(&mut self, row: Row, end: Option<CellPos>) -> Option<CellChange<'a>> {
        self.changes
            .next_if(|change| change.is_in(row, end))
            .copied()
    }

    /// How many bytes of the file the tokens so far cover.
    fn position(&self) -> usize {
        usize_from_u64(self.reader.offset())
    }

    fn place_of(&self, shape: TagShape) -> TagPlace {
        let end = self.position();
        TagPlace {
            start: end - shape.byte_count,
            end,
            is_self_closing: shape.is_self_closing,
        }
    }

    /// Where the end tag that was just read starts.
    fn start_of_end_tag(&self) -> usize {
        let end = self.position();
        self.xml[..end].rfind('<').unwrap_or(end)
    }
}

impl KeptAttributes {
    fn of(tag: StartTag<'_>) -> Self {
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

fn tag_without_area(tag: StartTag<'_>) -> String {
    let mut written = format!("<{}", text_of(tag.name()));
    for attribute in tag.attributes() {
        if attribute.name != b"ref" {
            push_attribute(&mut written, attribute);
        }
    }

    written
}

fn push_attribute(target: &mut String, attribute: Attribute<'_>) {
    target.push_str(&format!(" {}=\"", text_of(attribute.name)));
    push_escaped(target, &attribute.value.decode());
    target.push('"');
}

/// The format of a row's cells that aren't in the file.
fn row_style(tag: StartTag<'_>) -> Option<u32> {
    let has_format = tag
        .attribute(b"customFormat")
        .is_some_and(|flag| parse_flag(flag.bytes()));
    let style = tag.attribute(b"s")?;
    has_format.then(|| parse_index(style.bytes()))?
}

fn push_text(target: &mut String, text: &str) {
    let mut escaped = String::with_capacity(text.len());
    push_with_escapes(&mut escaped, text);
    push_escaped(target, &escaped);
}

/// The shortest text that reads back as the same number.
fn number_text(number: f64) -> String {
    if number == 0.0 || PLAIN_NUMBERS.contains(&number.abs()) {
        number.to_string()
    } else {
        format!("{number:E}")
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
        | CellError::Circular => error.shown_text(),
    }
}

fn text_of(name: &[u8]) -> String {
    String::from_utf8_lossy(name).into_owned()
}

fn bounds_of(changes: &[CellChange<'_>]) -> Option<Area> {
    changes.iter().fold(None, |bounds, change| {
        around(bounds, Some(Area::new(change.at, change.at)))
    })
}

fn around(one: Option<Area>, other: Option<Area>) -> Option<Area> {
    let (Some(first), Some(second)) = (one, other) else {
        return one.or(other);
    };

    let corner = CellPos {
        row: first.first().row.min(second.first().row),
        col: first.first().col.min(second.first().col),
    };
    let opposite = CellPos {
        row: first.last().row.max(second.last().row),
        col: first.last().col.max(second.last().col),
    };
    Some(Area::new(corner, opposite))
}
