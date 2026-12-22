use sheetwrite_document::{
    Color, Fill, FiniteNumber, Fraction, Gradient, GradientShape, GradientStop, GradientStops,
    InnerRectangle, Pattern, PatternFill,
};

use super::color::Palette;
use super::Use;
use crate::error::Result;
use crate::input::Input;
use crate::number::parse_number;
use crate::problem::Problems;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Excel stores at most 256; the rest would only take memory.
const STOPS_READ_MAX: usize = 257;

/// What `patternType` says.
#[derive(Clone, Copy)]
enum PatternType {
    LeftOut,
    None,
    Solid,
    Lines(Pattern),
}

/// Reads the open `<fill>` up to its end tag. `None` leaves the fill unset.
pub(super) fn read_fill(
    xml: &mut XmlReader<impl Input>,
    used_by: Use,
    palette: &Palette,
    problems: &mut Problems,
) -> Result<Option<Fill>> {
    let mut fill = None;
    loop {
        match xml.next_token()? {
            Token::Start(tag) => match tag.local_name() {
                b"patternFill" => {
                    let written = tag.attribute(b"patternType");
                    let pattern = problems.known(parse_pattern(written.map(|word| word.bytes())));
                    let colors = PatternColors::read(xml, palette, problems)?;
                    fill = pattern.and_then(|kind| colors.fill(kind, used_by));
                }
                b"gradientFill" => {
                    let shape = problems.known(parse_shape(tag));
                    let stops = read_stops(xml, palette, problems)?;
                    let gradient = shape.zip(problems.known(GradientStops::new(stops)));
                    fill = gradient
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
        problems: &mut Problems,
    ) -> Result<Self> {
        let mut colors = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"fgColor" => {
                    colors.foreground = problems.known(palette.parse_color(tag));
                    xml.skip_element()?;
                }
                Token::Start(tag) if tag.local_name() == b"bgColor" => {
                    colors.background = problems.known(palette.parse_color(tag));
                    xml.skip_element()?;
                }
                Token::Start(_) => xml.skip_element()?,
                Token::End | Token::Finish => return Ok(colors),
                Token::Text(_) => {}
            }
        }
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

const fn parse_pattern(written: Option<&[u8]>) -> Option<PatternType> {
    let Some(word) = written else {
        return Some(PatternType::LeftOut);
    };

    Some(PatternType::Lines(match word {
        b"none" => return Some(PatternType::None),
        b"solid" => return Some(PatternType::Solid),
        b"darkGray" => Pattern::DarkGray,
        b"mediumGray" => Pattern::MediumGray,
        b"lightGray" => Pattern::LightGray,
        b"gray125" => Pattern::Gray125,
        b"gray0625" => Pattern::Gray0625,
        b"darkHorizontal" => Pattern::DarkHorizontal,
        b"darkVertical" => Pattern::DarkVertical,
        b"darkDown" => Pattern::DarkDown,
        b"darkUp" => Pattern::DarkUp,
        b"darkGrid" => Pattern::DarkGrid,
        b"darkTrellis" => Pattern::DarkTrellis,
        b"lightHorizontal" => Pattern::LightHorizontal,
        b"lightVertical" => Pattern::LightVertical,
        b"lightDown" => Pattern::LightDown,
        b"lightUp" => Pattern::LightUp,
        b"lightGrid" => Pattern::LightGrid,
        b"lightTrellis" => Pattern::LightTrellis,
        _ => return None,
    }))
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
    problems: &mut Problems,
) -> Result<Vec<GradientStop>> {
    let mut stops = Vec::new();
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"stop" => {
                let position = tag
                    .attribute(b"position")
                    .and_then(|value| Fraction::new(parse_number(value.bytes())?));
                let color = palette.read_color(xml, problems)?;
                let stop = problems.known(position.zip(color));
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
