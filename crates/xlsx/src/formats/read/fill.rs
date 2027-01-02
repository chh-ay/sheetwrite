use sheetwrite_document::{
    Color, FileProblems, Fill, FilterColor, FiniteNumber, Fraction, Gradient, GradientShape,
    GradientStop, GradientStops, InnerRectangle, Pattern, PatternFill,
};

use super::color::Palette;
use crate::error::Result;
use crate::file_words::FileWord;
use crate::formats::Use;
use crate::input::Input;
use crate::number::parse_number;
use crate::problem::known;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Excel stores at most 256; the rest would only take memory.
const STOPS_READ_MAX: usize = 257;

#[derive(Clone, Copy)]
enum PatternType {
    LeftOut,
    None,
    Solid,
    Lines(Pattern),
}

#[derive(Default)]
pub(super) struct FileFill {
    pub(super) shown: Option<Fill>,
    /// What a filter or a sort means by it. `None` when that is no single color.
    pub(super) wanted: Option<FilterColor>,
}

pub(super) fn read_fill(
    xml: &mut XmlReader<impl Input>,
    used_by: Use,
    palette: &Palette,
    problems: &mut FileProblems,
) -> Result<FileFill> {
    let mut fill = FileFill::default();

    loop {
        match xml.next_token()? {
            Token::Start(tag) => match tag.local_name() {
                b"patternFill" => {
                    let written = tag.attribute(b"patternType");
                    let pattern = known(problems, parse_pattern(written.map(|word| word.bytes())));
                    let colors = PatternColors::read(xml, palette, problems)?;
                    fill.wanted = pattern.and_then(|kind| colors.wanted(kind));
                    fill.shown = pattern.and_then(|kind| colors.fill(kind, used_by));
                }
                b"gradientFill" => {
                    let shape = known(problems, parse_shape(tag));
                    let stops = read_stops(xml, palette, problems)?;
                    let gradient = shape.zip(known(problems, GradientStops::new(stops)));
                    fill.shown = gradient
                        .map(|(shape, stops)| Fill::Gradient(Box::new(Gradient { shape, stops })));
                }
                _ => xml.skip_element()?,
            },
            Token::End | Token::Finish => return Ok(fill),
            Token::Text(_) => {}
        }
    }
}

#[derive(Default)]
struct PatternColors {
    foreground: Option<Color>,
    background: Option<Color>,
}

impl PatternColors {
    fn read(
        xml: &mut XmlReader<impl Input>,
        palette: &Palette,
        problems: &mut FileProblems,
    ) -> Result<Self> {
        let mut colors = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"fgColor" => {
                    colors.foreground = known(problems, palette.parse_color(tag));
                    xml.skip_element()?;
                }
                Token::Start(tag) if tag.local_name() == b"bgColor" => {
                    colors.background = known(problems, palette.parse_color(tag));
                    xml.skip_element()?;
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(colors),
                Token::Text(_) => {}
            }
        }
    }

    /// Excel writes the wanted color as the first one, and any color as the second. Other programs
    /// write only the second.
    fn wanted(&self, pattern: PatternType) -> Option<FilterColor> {
        let color = match pattern {
            PatternType::None => None,
            PatternType::LeftOut | PatternType::Solid => self.foreground.or(self.background),
            PatternType::Lines(_) => return None,
        };
        Some(FilterColor { color })
    }

    fn fill(self, pattern: PatternType, used_by: Use) -> Option<Fill> {
        let lines = |pattern| {
            PatternFill::new(pattern, self.foreground, self.background).map(Fill::Pattern)
        };

        match (pattern, used_by) {
            (PatternType::LeftOut | PatternType::None, Use::Cell) => None,
            (PatternType::LeftOut, Use::Change) => lines(None),
            (PatternType::None, Use::Change) => Some(Fill::None),
            (PatternType::Lines(known), Use::Cell | Use::Change) => lines(Some(known)),
            (PatternType::Solid, Use::Cell) => Some(solid(self.foreground)),
            // Excel shows the other colour here than in a cell.
            (PatternType::Solid, Use::Change) => Some(solid(self.background)),
        }
    }
}

const fn solid(color: Option<Color>) -> Fill {
    Fill::Solid(match color {
        Some(known) => known,
        None => Color::Automatic,
    })
}

fn parse_pattern(written: Option<&[u8]>) -> Option<PatternType> {
    match written {
        None => Some(PatternType::LeftOut),
        Some(b"none") => Some(PatternType::None),
        Some(b"solid") => Some(PatternType::Solid),
        Some(word) => Pattern::from_word(word).map(PatternType::Lines),
    }
}

fn parse_shape(tag: StartTag<'_>) -> Option<GradientShape> {
    let number = |name: &[u8]| match tag.attribute(name) {
        Some(value) => parse_number(value.bytes()),
        None => Some(0.0),
    };

    match tag.attribute(b"type").map(|kind| kind.bytes()) {
        Some(b"path") => {
            let edge = |name: &[u8]| number(name).and_then(Fraction::new);
            Some(GradientShape::Path(Box::new(InnerRectangle {
                left: edge(b"left")?,
                right: edge(b"right")?,
                top: edge(b"top")?,
                bottom: edge(b"bottom")?,
            })))
        }
        Some(b"linear") | None => {
            let degrees = FiniteNumber::new(number(b"degree")?)?;
            Some(GradientShape::Linear(degrees))
        }
        Some(_) => None,
    }
}

fn read_stops(
    xml: &mut XmlReader<impl Input>,
    palette: &Palette,
    problems: &mut FileProblems,
) -> Result<Vec<GradientStop>> {
    let mut stops = Vec::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"stop" => {
                let position = tag
                    .attribute(b"position")
                    .and_then(|value| Fraction::new(parse_number(value.bytes())?));
                let color = palette.read_color(xml, problems)?;
                let stop = known(problems, position.zip(color));
                if stops.len() < STOPS_READ_MAX {
                    stops.extend(stop.map(|(position, color)| GradientStop { position, color }));
                }
            }
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => return Ok(stops),
            Token::Text(_) => {}
        }
    }
}
