use sheetwrite_document::{
    Font, FontFamily, FontName, FontSize, TextPosition, ThemeFont, Underline,
};

use super::color::Palette;
use crate::error::Result;
use crate::input::Input;
use crate::number::{parse_flag, parse_index, parse_number};
use crate::problem::Problems;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// Reads the open `<font>` up to its end tag.
pub(super) fn read_font(
    xml: &mut XmlReader<impl Input>,
    palette: &Palette,
    problems: &mut Problems,
) -> Result<Font> {
    let mut font = Font::default();
    loop {
        match xml.next_token()? {
            Token::Start(tag) => {
                set_property(&mut font, tag, palette, problems);
                xml.skip_element()?;
            }
            Token::End | Token::Finish => return Ok(font),
            Token::Text(_) => {}
        }
    }
}

fn set_property(font: &mut Font, tag: StartTag<'_>, palette: &Palette, problems: &mut Problems) {
    let written = tag.attribute(b"val");
    let value = written.map_or(&b""[..], |text| text.bytes());
    // `<b/>` is on.
    let is_on = Some(written.is_none() || parse_flag(value));

    match tag.local_name() {
        b"b" => font.bold = is_on,
        b"i" => font.italic = is_on,
        b"strike" => font.strikethrough = is_on,
        b"outline" => font.outline = is_on,
        b"shadow" => font.shadow = is_on,
        b"condense" => font.condense = is_on,
        b"extend" => font.extend = is_on,
        b"u" => font.underline = problems.known(parse_underline(value)),
        b"vertAlign" => font.position = problems.known(parse_position(value)),
        b"sz" => {
            let size = parse_number(value).and_then(FontSize::from_points);
            font.size = problems.known(size);
        }
        b"color" => font.color = problems.known(palette.parse_color(tag)),
        b"name" => {
            let name = written.and_then(|text| FontName::new(&text.decode()));
            font.name = problems.known(name);
        }
        b"family" => font.family = problems.known(parse_family(value)),
        b"charset" => {
            let set = parse_index(value).and_then(|number| u8::try_from(number).ok());
            font.character_set = problems.known(set);
        }
        b"scheme" => font.theme_font = problems.known(parse_theme_font(value)),
        _ => {}
    }
}

const fn parse_underline(value: &[u8]) -> Option<Underline> {
    Some(match value {
        b"" | b"single" => Underline::Single,
        b"double" => Underline::Double,
        b"singleAccounting" => Underline::SingleAccounting,
        b"doubleAccounting" => Underline::DoubleAccounting,
        b"none" => Underline::None,
        _ => return None,
    })
}

const fn parse_position(value: &[u8]) -> Option<TextPosition> {
    Some(match value {
        b"baseline" => TextPosition::Baseline,
        b"superscript" => TextPosition::Superscript,
        b"subscript" => TextPosition::Subscript,
        _ => return None,
    })
}

const fn parse_family(value: &[u8]) -> Option<FontFamily> {
    Some(match value {
        b"0" => FontFamily::NotApplicable,
        b"1" => FontFamily::Roman,
        b"2" => FontFamily::Swiss,
        b"3" => FontFamily::Modern,
        b"4" => FontFamily::Script,
        b"5" => FontFamily::Decorative,
        _ => return None,
    })
}

const fn parse_theme_font(value: &[u8]) -> Option<ThemeFont> {
    Some(match value {
        b"none" => ThemeFont::None,
        b"major" => ThemeFont::Headings,
        b"minor" => ThemeFont::Body,
        _ => return None,
    })
}
