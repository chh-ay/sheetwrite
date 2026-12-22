use sheetwrite_document::{Border, Borders, Color, DiagonalBorder, LineStyle};

use super::color::Palette;
use super::{flag, Use};
use crate::error::Result;
use crate::input::Input;
use crate::problem::Problems;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// The directions stand on the `<border>` itself, and the line in its `<diagonal>`.
pub(super) fn parse_diagonal(tag: StartTag<'_>) -> DiagonalBorder {
    DiagonalBorder {
        line: None,
        up: flag(tag, b"diagonalUp"),
        down: flag(tag, b"diagonalDown"),
    }
}

/// Reads the lines of the open `<border>` into `borders`, up to its end tag.
pub(super) fn read_borders(
    xml: &mut XmlReader<impl Input>,
    borders: &mut Borders,
    used_by: Use,
    palette: &Palette,
    problems: &mut Problems,
) -> Result<()> {
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                let side = match tag.local_name() {
                    // Files in the strict form say `start` and `end`.
                    b"left" | b"start" => &mut borders.left,
                    b"right" | b"end" => &mut borders.right,
                    b"top" => &mut borders.top,
                    b"bottom" => &mut borders.bottom,
                    b"diagonal" => &mut borders.diagonal.line,
                    b"vertical" => &mut borders.inner_vertical,
                    b"horizontal" => &mut borders.inner_horizontal,
                    _ => {
                        xml.skip_element()?;
                        continue;
                    }
                };

                // `None` for no line. A line of an unknown style stays unset instead.
                let line = match tag.attribute(b"style").map(|word| word.bytes()) {
                    None | Some(b"none") => None,
                    Some(word) => Some(problems.known(parse_line_style(word))),
                };
                let color = palette.read_color(xml, problems)?;

                *side = match line {
                    Some(known) => known.map(|style| Border::Line {
                        style,
                        color: color.unwrap_or(Color::Automatic),
                    }),
                    None => (used_by == Use::Change).then_some(Border::None),
                };
            }
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

const fn parse_line_style(word: &[u8]) -> Option<LineStyle> {
    Some(match word {
        b"hair" => LineStyle::Hair,
        b"thin" => LineStyle::Thin,
        b"medium" => LineStyle::Medium,
        b"thick" => LineStyle::Thick,
        b"double" => LineStyle::Double,
        b"dotted" => LineStyle::Dotted,
        b"dashed" => LineStyle::Dashed,
        b"dashDot" => LineStyle::DashDot,
        b"dashDotDot" => LineStyle::DashDotDot,
        b"mediumDashed" => LineStyle::MediumDashed,
        b"mediumDashDot" => LineStyle::MediumDashDot,
        b"mediumDashDotDot" => LineStyle::MediumDashDotDot,
        b"slantDashDot" => LineStyle::SlantDashDot,
        _ => return None,
    })
}
