use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::style::Border;
use sheetwrite_document::style::Borders;
use sheetwrite_document::style::Color;
use sheetwrite_document::style::DiagonalBorder;

use super::color::Palette;
use super::flag;
use crate::error::input::Input;
use crate::error::Result;
use crate::formats::Use;
use crate::problem::known;
use crate::xml::file_words::FileWord;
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

pub(super) fn read_borders(
    xml: &mut XmlReader<impl Input>,
    borders: &mut Borders,
    used_by: Use,
    palette: &Palette,
    problems: &mut FileProblems,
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
                    Some(word) => Some(known(problems, FileWord::from_word(word))),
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
