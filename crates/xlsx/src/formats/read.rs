mod alignment;
mod border;
mod color;
mod fill;
mod font;

use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_document::{
    Alignment, Borders, BuiltInFormat, CellProtection, Color, FileProblems, Fill, FilterColor,
    Font, FormatCode, NumberFormat, Pattern, PatternFill, Problem, ProblemCode, Style,
};

use self::alignment::parse_alignment;
use self::border::read_borders;
pub(crate) use self::color::Palette;
use self::fill::read_fill;
use self::font::read_font;
use super::{Use, GRAY_FILL_PLACE, NO_FILL_PLACE};
use crate::error::{Result, SheetFault};
use crate::input::Input;
use crate::number::{is_flag_off, parse_flag, parse_index};
use crate::problem::{known, APOSTROPHE, NAMED_STYLE};
use crate::spreadsheet::check_root;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// More than Excel takes, so that no file of another program is refused for its formats alone.
const ENTRIES_MAX: usize = 65_536;
const GENERAL: NumberFormat = NumberFormat::BuiltIn(BuiltInFormat::GENERAL);

#[derive(Debug, Default)]
pub(crate) struct Styles {
    number_formats: FxHashMap<u32, NumberFormat>,
    fonts: Vec<Font>,
    fills: Vec<Option<Fill>>,
    borders: Vec<Borders>,
    cell_formats: Vec<CellFormat>,
    changes: Vec<Style>,
    /// What a filter or a sort means by each change.
    filter_colors: Vec<Option<FilterColor>>,
    problems: FileProblems,
}

/// A format as the file has it: the places of its parts in their lists. Whole formats would take
/// far more memory than the file, because many formats can share one large fill.
#[derive(Debug, Clone)]
struct CellFormat {
    number_format: u32,
    font: usize,
    fill: usize,
    border: usize,
    alignment: Alignment,
    protection: CellProtection,
}

fn built_in_format(id: u32) -> Option<BuiltInFormat> {
    u8::try_from(id).ok().and_then(BuiltInFormat::new)
}

impl Styles {
    pub(crate) fn read(mut xml: XmlReader<impl Input>, palette: &Palette) -> Result<Self> {
        check_root(&mut xml, b"styleSheet")?;
        let mut styles = Self::default();

        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"numFmt" => {
                        let added = styles.add_number_format(tag);
                        added.map_err(|fault| xml.locate(fault))?;
                    }
                    b"font" => {
                        let font = read_font(&mut xml, palette, &mut styles.problems)?;
                        push(&mut styles.fonts, font, &xml)?;
                    }
                    b"fill" => {
                        let fill = read_fill(&mut xml, Use::Cell, palette, &mut styles.problems)?;
                        push(&mut styles.fills, fill.shown, &xml)?;
                    }
                    b"border" => {
                        let mut borders = Borders {
                            diagonal: border::parse_diagonal(tag),
                            ..Borders::default()
                        };
                        read_borders(
                            &mut xml,
                            &mut borders,
                            Use::Cell,
                            palette,
                            &mut styles.problems,
                        )?;
                        push(&mut styles.borders, borders, &xml)?;
                    }
                    b"xf" => {
                        let parsed = CellFormat::parse(tag, &mut styles.problems);
                        let mut format = parsed.map_err(|fault| xml.locate(fault))?;
                        format.read_children(&mut xml, &mut styles.problems)?;
                        styles.check(&format).map_err(|fault| xml.locate(fault))?;
                        push(&mut styles.cell_formats, format, &xml)?;
                    }
                    b"dxf" => {
                        let (change, wanted) = styles.read_change(&mut xml, palette)?;
                        push(&mut styles.changes, change, &xml)?;
                        styles.filter_colors.push(wanted);
                    }
                    b"numFmts" | b"fonts" | b"fills" | b"borders" | b"cellXfs" | b"dxfs" => {}
                    _ => xml.skip_element()?,
                },
                Token::Finish => {
                    styles.report_unknown_numbers();
                    return Ok(styles);
                }
                Token::End | Token::Text(_) => {}
            }
        }
    }

    /// Reports each number format that cells have only by a number that says nothing.
    fn report_unknown_numbers(&mut self) {
        let numbers = self.cell_formats.iter().map(|format| format.number_format);
        let unknown: BTreeSet<u32> = numbers
            .filter(|id| !self.number_formats.contains_key(id))
            .filter(|&id| built_in_format(id).and_then(BuiltInFormat::code).is_none())
            .collect();

        for id in unknown {
            let message = format!(
                "The file doesn't say what its number format {id} is. The cells show plain numbers."
            );
            let the_rest = |count| {
                format!("{count} more number formats aren't known. Their cells show plain numbers.")
            };
            let loss = (ProblemCode::UnknownFormat, message.as_str());
            self.problems.report_own(loss, the_rest, None);
        }
    }

    pub(crate) fn problems(&self) -> &[Problem] {
        self.problems.as_slice()
    }

    /// At least 1: cells without a format use the first one, also in a file that lists none.
    pub(crate) fn cell_format_count(&self) -> u32 {
        u32_from_usize(self.cell_formats.len()).max(1)
    }

    pub(crate) fn cell_format(&self, index: u32) -> Option<Style> {
        let Some(format) = self.cell_formats.get(usize_from_u32(index)) else {
            return (index == 0).then(Style::default);
        };

        Some(Style {
            number_format: self.number_format(format.number_format),
            font: self.fonts.get(format.font).cloned().unwrap_or_default(),
            fill: self.fill(format.fill),
            borders: self.borders.get(format.border).cloned().unwrap_or_default(),
            alignment: format.alignment.clone(),
            protection: format.protection.clone(),
        })
    }

    fn fill(&self, place: usize) -> Option<Fill> {
        match place {
            NO_FILL_PLACE => None,
            GRAY_FILL_PLACE => {
                PatternFill::new(Some(Pattern::Gray125), None, None).map(Fill::Pattern)
            }
            _ => self.fills.get(place).cloned().flatten(),
        }
    }

    pub(crate) fn changes(&self) -> &[Style] {
        &self.changes
    }

    pub(crate) fn filter_colors(&self) -> &[Option<FilterColor>] {
        &self.filter_colors
    }

    fn add_number_format(&mut self, tag: StartTag<'_>) -> Result<(), SheetFault> {
        let id = tag
            .attribute(b"numFmtId")
            .and_then(|value| parse_index(value.bytes()));

        if self.number_formats.len() == ENTRIES_MAX {
            return Err(SheetFault::TooManyStyles);
        }

        if let Some((number, format)) = id.zip(known(&mut self.problems, parse_format_code(tag))) {
            self.number_formats.insert(number, format);
        }

        Ok(())
    }

    /// The file's own format goes before a built-in one with the same id. A number without a
    /// format shows as General, as in Excel, but keeps its number.
    fn number_format(&self, id: u32) -> Option<NumberFormat> {
        let built_in = || built_in_format(id).map(NumberFormat::BuiltIn);
        let format = self.number_formats.get(&id).cloned().or_else(built_in);
        format.filter(|known| *known != GENERAL)
    }

    /// Excel doesn't open a workbook with a format that refers to a part it doesn't have.
    fn check(&self, format: &CellFormat) -> Result<(), SheetFault> {
        let is_complete = format.font < self.fonts.len().max(1)
            && format.fill < self.fills.len().max(1)
            && format.border < self.borders.len().max(1);

        is_complete.then_some(()).ok_or(SheetFault::Style)
    }

    /// With the color that a filter or a sort means by it.
    fn read_change(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        palette: &Palette,
    ) -> Result<(Style, Option<FilterColor>)> {
        let mut change = Style::default();
        let mut fill = None;

        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"font" => change.font = read_font(xml, palette, &mut self.problems)?,
                    b"numFmt" => {
                        change.number_format = known(&mut self.problems, parse_format_code(tag));
                        xml.skip_element()?;
                    }
                    b"fill" => {
                        fill = Some(read_fill(xml, Use::Change, palette, &mut self.problems)?);
                    }
                    b"alignment" => {
                        change.alignment = parse_alignment(tag, &mut self.problems);
                        xml.skip_element()?;
                    }
                    b"border" => {
                        change.borders.diagonal = border::parse_diagonal(tag);
                        read_borders(
                            xml,
                            &mut change.borders,
                            Use::Change,
                            palette,
                            &mut self.problems,
                        )?;
                    }
                    b"protection" => {
                        change.protection = parse_protection(tag);
                        xml.skip_element()?;
                    }
                    _ => xml.skip_element()?,
                },
                Token::End | Token::Finish => break,
                Token::Text(_) => {}
            }
        }

        // Only a sort by the color of letters has it in the font; a filter has that in the fill, too.
        let mut wanted = match fill {
            Some(read) => {
                change.fill = read.shown;
                read.wanted
            }
            None => Some(FilterColor {
                color: change.font.color,
            }),
        };
        // "Automatic" are the cells without a color of their own.
        if let Some(FilterColor { color }) = &mut wanted {
            color.take_if(|own| *own == Color::Automatic);
        }
        Ok((change, wanted))
    }
}

impl CellFormat {
    /// The `apply…` flags only say what a named style may change later, so Excel shows the parts of
    /// a cell's format whatever they are.
    fn parse(tag: StartTag<'_>, problems: &mut FileProblems) -> Result<Self, SheetFault> {
        let place = |name: &[u8]| match tag.attribute(name) {
            Some(value) => parse_index(value.bytes()).ok_or(SheetFault::Style),
            None => Ok(0),
        };

        if place(b"xfId")? > 0 {
            problems.report(NAMED_STYLE, None);
        }

        if flag(tag, b"quotePrefix") == Some(true) {
            problems.report(APOSTROPHE, None);
        }

        Ok(Self {
            number_format: place(b"numFmtId")?,
            font: usize_from_u32(place(b"fontId")?),
            fill: usize_from_u32(place(b"fillId")?),
            border: usize_from_u32(place(b"borderId")?),
            alignment: Alignment::default(),
            protection: CellProtection::default(),
        })
    }

    fn read_children(
        &mut self,
        xml: &mut XmlReader<impl Input>,
        problems: &mut FileProblems,
    ) -> Result<()> {
        let mut protection: Option<CellProtection> = None;
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"alignment" => {
                    self.alignment = parse_alignment(tag, problems);
                    xml.skip_element()?;
                }
                Token::Start(tag) if tag.local_name() == b"protection" => {
                    let read = parse_protection(tag);
                    protection = Some(match protection.take() {
                        Some(first) => stricter(&first, &read),
                        None => read,
                    });
                    xml.skip_element()?;
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => {
                    self.protection = protection.unwrap_or_default();
                    return Ok(());
                }
                Token::Text(_) => {}
            }
        }
    }
}

/// Some programs list General as a format of the workbook's own.
fn parse_format_code(tag: StartTag<'_>) -> Option<NumberFormat> {
    let code = tag.attribute(b"formatCode")?.decode();
    if code.eq_ignore_ascii_case("General") {
        return Some(GENERAL);
    }

    FormatCode::new(&code).map(NumberFormat::Code)
}

fn parse_protection(tag: StartTag<'_>) -> CellProtection {
    let is_on = |name: &[u8]| Some(!is_flag_off(tag.attribute(name)?.bytes()));
    CellProtection {
        locked: is_on(b"locked"),
        formula_hidden: is_on(b"hidden"),
    }
}

/// Of a damaged format that has two. Without a word about it, a cell is locked.
fn stricter(one: &CellProtection, other: &CellProtection) -> CellProtection {
    let both = [one, other];
    CellProtection {
        locked: Some(both.iter().any(|own| own.locked != Some(false))),
        formula_hidden: Some(both.iter().any(|own| own.formula_hidden == Some(true))),
    }
}

fn flag(tag: StartTag<'_>, name: &[u8]) -> Option<bool> {
    tag.attribute(name).map(|value| parse_flag(value.bytes()))
}

fn push<T>(entries: &mut Vec<T>, entry: T, xml: &XmlReader<impl Input>) -> Result<()> {
    if entries.len() == ENTRIES_MAX {
        return Err(xml.locate(SheetFault::TooManyStyles));
    }

    entries.push(entry);
    Ok(())
}

#[cfg(test)]
mod tests;
