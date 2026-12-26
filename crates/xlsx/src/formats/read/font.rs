use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::style::Font;
use sheetwrite_document::style::FontName;
use sheetwrite_document::style::FontSize;
use sheetwrite_document::style::Underline;

use super::color::Palette;
use crate::error::input::Input;
use crate::error::Result;
use crate::problem::known;
use crate::xml::file_words::FileWord;
use crate::xml::number::parse_flag;
use crate::xml::number::parse_index;
use crate::xml::number::parse_number;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

pub(super) fn read_font(
    xml: &mut XmlReader<impl Input>,
    palette: &Palette,
    problems: &mut FileProblems,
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

fn set_property(
    font: &mut Font,
    tag: StartTag<'_>,
    palette: &Palette,
    problems: &mut FileProblems,
) {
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
        // `<u/>` is a single one.
        b"u" if written.is_none() => font.underline = Some(Underline::Single),
        b"u" => font.underline = known(problems, FileWord::from_word(value)),
        b"vertAlign" => font.position = known(problems, FileWord::from_word(value)),
        b"sz" => {
            let size = parse_number(value).and_then(FontSize::from_points);
            font.size = known(problems, size);
        }
        b"color" => font.color = known(problems, palette.parse_color(tag)),
        b"name" => {
            let name = written.and_then(|text| FontName::new(&text.decode()));
            font.name = known(problems, name);
        }
        b"family" => font.family = known(problems, FileWord::from_word(value)),
        b"charset" => {
            let set = parse_index(value).and_then(|number| u8::try_from(number).ok());
            font.character_set = known(problems, set);
        }
        b"scheme" => font.theme_font = known(problems, FileWord::from_word(value)),
        _ => {}
    }
}
