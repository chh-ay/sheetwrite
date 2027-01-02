pub(crate) mod changed_cells;
mod filled_columns;
mod tiles;
mod written_cell;

use std::fmt;

use sheetwrite_base::{Area, Axis, CellError, CellPos, Col, Lines, Row};
use sheetwrite_document::{
    BlockSize, Color, FileProblems, Problem, SheetProtection, SheetSettings,
};

pub use self::changed_cells::{CellChange, NewContent};
use self::filled_columns::FilledColumns;
pub use self::tiles::PlacedBlock;
use self::tiles::{Formula, Tiles, Value};
pub(crate) use self::written_cell::{write_cell, write_end_tag, write_row_tag, write_value};
pub use self::written_cell::{
    ErrorReason, SpillObstacle, WrittenCell, WrittenFormula, WrittenValue,
};
use crate::address::{parse_area, parse_cell};
use crate::columns::Columns;
use crate::date_system::DateSystem;
use crate::date_text::parse_date;
use crate::defined_names::DefinedName;
use crate::error::{Result, SheetFault};
use crate::escaped_text::decode_escapes;
use crate::filters::{read_filter, read_sort, written_area, SortTag};
use crate::formats::{Palette, Styles};
use crate::input::Input;
use crate::number::{parse_flag, parse_index, parse_number};
use crate::problem::{
    DATA_TABLE, DATE_TEXT, OVERLAPPING_ARRAY, PHONETIC_TEXT, RICH_TEXT, UNKNOWN_ERROR,
};
use crate::rich_errors::RichErrors;
use crate::rows::{self, RowSettings};
use crate::shared_strings::SharedStrings;
use crate::sheet_settings::{FoundSettings, SettingsContent};
use crate::skipped;
use crate::spreadsheet::{check_root, parse_error, read_text, Rich};
use crate::subjects::WORKSHEETS;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Turns the formulas of a file into the text a document keeps. The engine does this, because it
/// alone can move a formula to another cell and knows how Excel spells functions in files.
pub trait FormulaText {
    fn convert(&mut self, at: CellPos, formula: FileFormula<'_>, text: &mut String);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileFormula<'a> {
    /// As the file spells it, without `=`. Empty in a cell that only uses a shared formula.
    pub text: &'a str,
    pub kind: FormulaKind,
    /// Whether the cell carries the mark (`cm`) by which Excel tells a formula that spills from an
    /// array formula entered with Ctrl+Shift+Enter.
    pub is_marked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaKind {
    Normal,
    /// One text for several cells. The first cell with a number has the text; the others use it as
    /// if it had been copied from there.
    Shared(u32),
    /// Fills an area with its results.
    Array,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Shared<'a> {
    pub(crate) strings: &'a SharedStrings,
    pub(crate) rich_errors: &'a RichErrors,
    pub(crate) palette: &'a Palette,
    pub(crate) date_system: DateSystem,
    pub(crate) styles: &'a Styles,
    pub(crate) keeps_sheet_markup: bool,
    pub(crate) keeps_filled_values: bool,
}

pub struct SheetReader<'a, I> {
    xml: XmlReader<I>,
    shared: Shared<'a>,
    phase: Phase,
    next_row: u32,
    tiles: Tiles,
    filled: FilledColumns,
    value: String,
    formula: String,
    kept_formula: String,
    columns: Columns,
    settings: FoundSettings,
    rows: Vec<RowSettings>,
    filtered_area: Option<Area>,
    problems: FileProblems,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    BeforeCells,
    InCells,
    Finished,
}

#[derive(Clone, Copy)]
struct CellTag {
    at: CellPos,
    /// 0 when the cell doesn't say, whatever its row and column have. Excel leaves out a 0.
    style: u32,
    kind: CellType,
    is_marked: bool,
    /// Its value is not in the cell but in a part of its own (`vm`). 0 for a usual cell.
    rich_value: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellType {
    Number,
    Bool,
    Error,
    Shared,
    Text,
    Date,
    Inline,
}

#[derive(Clone, Copy)]
struct FormulaTag {
    /// `None` for a data table, which has values but no formula.
    kind: Option<FormulaKind>,
    area: Option<Area>,
}

/// An element beside the cells, after its start tag.
enum Element {
    Settings(SettingsContent),
    Skipped(skipped::Rest),
}

impl Element {
    fn open(tag: StartTag<'_>, settings: &mut FoundSettings, problems: &mut FileProblems) -> Self {
        match settings.open(tag, problems) {
            Some(content) => Self::Settings(content),
            None => Self::Skipped(skipped::add_sheet_element(problems, tag)),
        }
    }
}

impl<'a, I: Input> SheetReader<'a, I> {
    pub(crate) fn new(mut xml: XmlReader<I>, name: &str, shared: Shared<'a>) -> Result<Self> {
        if shared.keeps_sheet_markup {
            xml.keep_markup();
        }

        check_root(&mut xml, WORKSHEETS.word.as_bytes())?;

        Ok(Self {
            xml,
            shared,
            phase: Phase::BeforeCells,
            next_row: 0,
            tiles: Tiles::default(),
            filled: FilledColumns::default(),
            value: String::new(),
            formula: String::new(),
            kept_formula: String::new(),
            columns: Columns::default(),
            settings: FoundSettings::default(),
            rows: Vec::new(),
            filtered_area: None,
            problems: FileProblems::on_sheet(name),
        })
    }

    /// `sheet` is its place in the workbook's list.
    pub(crate) fn read_page_names(&mut self, names: &[DefinedName], sheet: usize) {
        self.settings
            .read_page_names(names, sheet, &mut self.problems);
    }

    /// The next cells of the sheet, or `None` once the whole part was read. No two blocks overlap.
    /// Of two in the same columns, the upper one comes first.
    pub fn next_block(&mut self, formulas: &mut impl FormulaText) -> Result<Option<PlacedBlock>> {
        loop {
            if let Some(block) = self.tiles.take_finished() {
                return Ok(Some(block));
            }

            match self.phase {
                Phase::BeforeCells => self.find_cells()?,
                Phase::InCells => self.read_next_row(formulas)?,
                Phase::Finished => return Ok(None),
            }
        }
    }

    /// The last column with a width or a format of its own.
    pub fn last_set_column(&self) -> Option<u32> {
        self.columns.last()
    }

    /// Once [`Self::next_block`] gave `None`. [`Self::problems`] has what couldn't be read only after
    /// this.
    pub fn take_settings(&mut self) -> SheetSettings {
        SheetSettings {
            rows: rows::runs_for_document(&self.rows, self.shared.styles, &mut self.problems),
            columns: self.columns.take_runs(self.shared.styles),
            ..std::mem::take(&mut self.settings.settings)
        }
    }

    pub const fn tab_color(&self) -> Option<Color> {
        self.settings.tab_color
    }

    /// The number of each run's format, in the order of the file. Where two runs of a damaged file
    /// overlap, both are here.
    pub fn column_formats(&self) -> impl Iterator<Item = (Lines, u32)> + '_ {
        self.columns.formats()
    }

    pub fn rows(&self) -> &[RowSettings] {
        &self.rows
    }

    /// Where the sheet's own filter hides rows, if it does. It is known once [`Self::next_block`]
    /// gave `None`. Tables have filters of their own.
    pub const fn filtered_area(&self) -> Option<Area> {
        self.filtered_area
    }

    /// `None` for a sheet that isn't protected. It is known once [`Self::next_block`] gave `None`.
    pub const fn protection(&self) -> Option<&SheetProtection> {
        self.settings.settings.protection.as_ref()
    }

    /// The part as the file has it, but without its rows, once [`Self::next_block`] gave `None`.
    /// Empty unless [`WorkbookReader::keep_sheet_markup`](crate::WorkbookReader::keep_sheet_markup)
    /// asked for it.
    pub fn take_markup(&mut self) -> Vec<u8> {
        self.xml.take_markup()
    }

    /// What the sheet has and isn't kept as it is, or not read. It is complete once
    /// [`Self::next_block`] gave `None`, because most of it comes after the cells.
    pub fn problems(&self) -> &[Problem] {
        self.problems.as_slice()
    }

    fn find_cells(&mut self) -> Result<()> {
        loop {
            match self.xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"sheetData" => {
                    self.phase = Phase::InCells;
                    self.xml.leave_out_content();
                    return Ok(());
                }

                Token::Start(tag) if tag.local_name() == b"cols" => {
                    self.columns.read(
                        &mut self.xml,
                        self.shared.styles.cell_format_count(),
                        self.settings.settings.line_defaults.width,
                        &mut self.problems,
                    )?;
                }
                // A damaged file can have elements here that belong after the cells.
                Token::Start(tag) => {
                    let element = Element::open(tag, &mut self.settings, &mut self.problems);
                    self.finish_element(element)?;
                }
                Token::Finish => {
                    self.phase = Phase::Finished;
                    return Ok(());
                }
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn read_next_row(&mut self, formulas: &mut impl FormulaText) -> Result<()> {
        match self.xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"row" => {
                let parsed = parse_row(tag, self.next_row).and_then(|row| {
                    let settings =
                        RowSettings::parse(tag, row, self.shared.styles.cell_format_count())?;
                    Ok((row, settings))
                });
                let (row, settings) = parsed.map_err(|fault| self.xml.locate(fault))?;
                settings.add_to(&mut self.rows);

                self.read_row(row, formulas)
            }
            Token::Start(tag) => {
                skipped::add_unknown_element(&mut self.problems, "sheet", tag.local_name());
                self.xml.skip_element()
            }
            Token::End | Token::Finish => self.finish(),
            Token::Text(_) => Ok(()),
        }
    }

    /// Reads what follows the cells, because the part's checksum comes at its end.
    fn finish(&mut self) -> Result<()> {
        if self.shared.keeps_sheet_markup {
            self.xml.keep_markup();
        }

        loop {
            match self.xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"autoFilter" => {
                    let area = written_area(tag);
                    self.read_filter(area)?;
                }
                Token::Start(tag) if tag.local_name() == b"sortState" => {
                    let sort = SortTag::parse(tag);
                    let colors = self.shared.styles.filter_colors();
                    let written = read_sort(&mut self.xml, sort, colors, &mut self.problems)?;
                    self.settings.add_sort(written, &mut self.problems);
                }
                Token::Start(tag) => {
                    let element = Element::open(tag, &mut self.settings, &mut self.problems);
                    self.finish_element(element)?;
                }
                Token::Finish => break,
                Token::End | Token::Text(_) => {}
            }
        }

        self.tiles.finish();
        self.phase = Phase::Finished;
        Ok(())
    }

    fn finish_element(&mut self, element: Element) -> Result<()> {
        match element {
            Element::Settings(content) => self.settings.read_content(
                content,
                &mut self.xml,
                self.shared.palette,
                &mut self.problems,
            ),
            Element::Skipped(rest) => skipped::skip(&mut self.problems, rest, &mut self.xml),
        }
    }

    fn read_filter(&mut self, area: Option<Area>) -> Result<()> {
        let colors = self.shared.styles.filter_colors();
        let written = read_filter(&mut self.xml, colors, &mut self.problems)?;
        self.filtered_area = area.filter(|_| written.condition_count > 0);
        self.settings.add_filter(area, written, &mut self.problems);
        Ok(())
    }

    fn read_row(&mut self, row: Row, formulas: &mut impl FormulaText) -> Result<()> {
        self.next_row = row.index() + 1;

        let mut next_column = 0;
        loop {
            match self.xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"c" => {
                    let cell = CellTag::parse(tag, row, next_column)
                        .map_err(|fault| self.xml.locate(fault))?;
                    next_column = cell.at.col.index() + 1;
                    self.read_cell(cell, formulas)?;
                }
                Token::Start(tag) => {
                    skipped::add_unknown_element(&mut self.problems, "row", tag.local_name());
                    self.xml.skip_element()?;
                }
                Token::End | Token::Finish => return Ok(()),
                Token::Text(_) => {}
            }
        }
    }

    /// `row` is the one that is read now.
    fn row_style(&self, row: u32) -> u32 {
        let last = self.rows.last().filter(|run| run.rows.contains(row));
        last.and_then(|run| run.style).unwrap_or_default()
    }

    fn set_blank(&mut self, cell: CellTag, is_filled: bool) -> Result<()> {
        if cell.style != 0 {
            return self.tiles.set(cell.at, cell.style, Value::Blank, None);
        }

        // Without it, the format of the row or the column would show here.
        let [row, column] = [cell.at.row.index(), cell.at.col.index()];
        if is_filled || self.row_style(row) != 0 || self.columns.style_of(column) != 0 {
            return self.tiles.set_plain_blank(cell.at);
        }
        Ok(())
    }

    fn read_cell(&mut self, cell: CellTag, formulas: &mut impl FormulaText) -> Result<()> {
        self.value.clear();
        self.formula.clear();
        let mut formula = None;

        loop {
            match self.xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"v" => read_value(&mut self.xml, &mut self.value)?,
                    b"f" => {
                        let parsed = FormulaTag::parse(tag, cell.at);
                        formula = Some(parsed.map_err(|fault| self.xml.locate(fault))?);
                        read_text(&mut self.xml, &mut self.formula)?;
                    }
                    b"is" => {
                        let rich = Rich::read(&mut self.xml, &mut self.value)?;
                        self.report_rich(rich, cell.at);
                    }
                    name => {
                        skipped::add_unknown_element(&mut self.problems, "cell", name);
                        self.xml.skip_element()?;
                    }
                },
                Token::End | Token::Finish => break,
                Token::Text(_) => {}
            }
        }

        self.keep_cell(cell, formula, formulas)
    }

    fn report_rich(&mut self, rich: Rich, at: CellPos) {
        if rich.has_runs {
            self.problems.report(RICH_TEXT, Some(at));
        }

        if rich.has_phonetic {
            self.problems.report(PHONETIC_TEXT, Some(at));
        }
    }

    fn keep_cell(
        &mut self,
        cell: CellTag,
        tag: Option<FormulaTag>,
        formulas: &mut impl FormulaText,
    ) -> Result<()> {
        if cell.style >= self.shared.styles.cell_format_count() {
            return Err(self.xml.locate(SheetFault::Style));
        }

        // Excel writes an empty `<f/>` into the cells that a formula with changing results fills.
        let formula = tag
            .and_then(|parsed| parsed.kind)
            .filter(|kind| *kind != FormulaKind::Normal || !self.formula.is_empty());
        if tag.is_some_and(|parsed| parsed.kind.is_none()) {
            self.problems.report(DATA_TABLE, Some(cell.at));
        }

        // The file has a value here too, but it belongs to the formula that fills the area.
        let is_filled = formula.is_none() && self.filled.contains(cell.at);
        if is_filled && !self.shared.keeps_filled_values {
            return self.set_blank(cell, true);
        }

        let rich_error = self.shared.rich_errors.get(cell.rich_value).filter(|_| {
            cell.kind == CellType::Error && self.value == CellError::Value.shown_text()
        });
        if tag.is_none() && !is_filled && cell.rich_value > 0 && rich_error.is_none() {
            skipped::add_rich_value(&mut self.problems);
        }

        if matches!(cell.kind, CellType::Text | CellType::Error | CellType::Date) {
            decode_escapes(&mut self.value, 0);
        }

        let date = if cell.kind == CellType::Date {
            parse_date(&self.value, self.shared.date_system)
        } else {
            None
        };

        let value = match (rich_error, date) {
            (Some(error), _) => Value::Error(error),
            (None, Some(number)) => Value::Number(number),
            (None, None) => parse_value(cell, &self.value, self.shared.strings, &mut self.problems)
                .map_err(|fault| self.xml.locate(fault))?,
        };
        let Some(kind) = formula else {
            if is_filled && !matches!(value, Value::Blank) {
                self.tiles.set_filled(cell.at, value)?;
            }

            return if is_filled || matches!(value, Value::Blank) {
                self.set_blank(cell, is_filled)
            } else {
                self.tiles.set(cell.at, cell.style, value, None)
            };
        };

        let mut area = tag.and_then(|parsed| parsed.area);
        if area.is_some_and(|filled| !self.filled.add(filled)) {
            self.problems.report(OVERLAPPING_ARRAY, Some(cell.at));
            area = None;
        }

        let from_file = FileFormula {
            text: &self.formula,
            kind,
            is_marked: cell.is_marked,
        };

        self.kept_formula.clear();
        formulas.convert(cell.at, from_file, &mut self.kept_formula);

        let kept = Formula {
            text: &self.kept_formula,
            held_spill: area.and_then(size_of),
        };

        self.tiles.set(cell.at, cell.style, value, Some(kept))
    }
}

fn parse_value<'a>(
    cell: CellTag,
    text: &'a str,
    strings: &'a SharedStrings,
    problems: &mut FileProblems,
) -> Result<Value<'a>, SheetFault> {
    let is_text = matches!(cell.kind, CellType::Text | CellType::Inline);
    if text.is_empty() && !is_text {
        return Ok(Value::Blank);
    }

    match cell.kind {
        CellType::Number => parse_number(text.as_bytes())
            .map(Value::Number)
            .ok_or(SheetFault::Value),
        CellType::Bool => Ok(Value::Bool(parse_flag(text.as_bytes()))),
        CellType::Shared => parse_index(text.as_bytes())
            .and_then(|index| Some(Value::Shared(index, strings.get(index)?)))
            .ok_or(SheetFault::SharedString),
        CellType::Error => Ok(Value::Error(parse_error(text).unwrap_or_else(|| {
            problems.report(UNKNOWN_ERROR, Some(cell.at));
            CellError::Value
        }))),
        CellType::Date => {
            problems.report(DATE_TEXT, Some(cell.at));
            Ok(Value::Text(text))
        }
        CellType::Text | CellType::Inline => Ok(Value::Text(text)),
    }
}

impl CellTag {
    fn parse(tag: StartTag<'_>, row: Row, next_column: u32) -> Result<Self, SheetFault> {
        let mut written_at = None;
        let mut cell_type = CellType::Number;
        let mut style = 0;
        let mut is_marked = false;
        let mut rich_value = 0;

        for attribute in tag.attributes() {
            let value = attribute.value.bytes();
            match attribute.name {
                b"r" => written_at = Some(parse_cell(value).ok_or(SheetFault::Address)?),
                b"s" => style = parse_index(value).ok_or(SheetFault::Style)?,
                b"t" => cell_type = CellType::parse(value),
                b"cm" => is_marked = parse_index(value).is_some_and(|index| index > 0),
                b"vm" => rich_value = parse_index(value).unwrap_or(0),
                _ => {}
            }
        }

        let at = match written_at {
            Some(written) if written.row == row => written,
            Some(_) => return Err(SheetFault::Address),
            None => CellPos {
                row,
                col: Col::new(next_column).ok_or(SheetFault::Address)?,
            },
        };

        Ok(Self {
            at,
            style,
            kind: cell_type,
            is_marked,
            rich_value,
        })
    }
}

impl CellType {
    const fn parse(value: &[u8]) -> Self {
        match value {
            b"b" => Self::Bool,
            b"e" => Self::Error,
            b"s" => Self::Shared,
            b"str" => Self::Text,
            b"d" => Self::Date,
            b"inlineStr" => Self::Inline,
            _ => Self::Number,
        }
    }
}

/// Whether the formula in `at` may fill the area. Excel takes no formula that fills one it doesn't
/// start.
pub(crate) fn fills_from(area: Area, at: CellPos) -> bool {
    area.first() == at
}

impl FormulaTag {
    fn parse(tag: StartTag<'_>, at: CellPos) -> Result<Self, SheetFault> {
        let attribute = |name: &[u8]| tag.attribute(name).map(|value| value.bytes());
        let mut area = None;
        let kind = match attribute(b"t") {
            Some(b"shared") => {
                let index = attribute(b"si").and_then(parse_index);
                Some(FormulaKind::Shared(index.ok_or(SheetFault::Formula)?))
            }
            Some(b"array") => {
                area = Some(match attribute(b"ref") {
                    Some(written) => parse_area(written)
                        .filter(|filled| fills_from(*filled, at))
                        .ok_or(SheetFault::Formula)?,
                    None => Area::new(at, at),
                });
                Some(FormulaKind::Array)
            }
            Some(b"dataTable") => None,
            Some(_) | None => Some(FormulaKind::Normal),
        };

        Ok(Self { kind, area })
    }
}

/// The row a `<row>` starts; without `r` it follows the one before. Rows must ascend, as every
/// program writes them: otherwise a small file could make the reader start block after block.
fn parse_row(tag: StartTag<'_>, next_row: u32) -> Result<Row, SheetFault> {
    let index = match tag.attribute(b"r") {
        Some(value) => parse_index(value.bytes())
            .and_then(|number| number.checked_sub(1))
            .ok_or(SheetFault::Address)?,
        None => next_row,
    };

    if index < next_row {
        return Err(SheetFault::RowOrder);
    }

    Row::new(index).ok_or(SheetFault::Address)
}

/// Appends a `<v>` as it is written. Numbers have no escapes, and most cells are numbers.
fn read_value(xml: &mut XmlReader<impl Input>, target: &mut String) -> Result<()> {
    loop {
        match xml.next_token()? {
            Token::Text(text) => target.push_str(&text.decode()),
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => return Ok(()),
        }
    }
}

const fn size_of(area: Area) -> Option<BlockSize> {
    BlockSize::new(
        area.lines(Axis::Row).count(),
        area.lines(Axis::Column).count(),
    )
}

impl<I> fmt::Debug for SheetReader<'_, I> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SheetReader")
            .field("phase", &self.phase)
            .field("next_row", &self.next_row)
            .finish_non_exhaustive()
    }
}
