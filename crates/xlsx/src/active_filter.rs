use sheetwrite_base::Area;

use crate::address::parse_area;
use crate::error::Result;
use crate::input::Input;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

pub(crate) fn filter_area(tag: StartTag<'_>) -> Option<Area> {
    tag.attribute(b"ref")
        .and_then(|written| parse_area(written.bytes()))
}

/// Reads the open `<autoFilter>` up to its end tag, and says whether it has a condition. A column
/// without one only has its button hidden.
pub(crate) fn has_condition(xml: &mut XmlReader<impl Input>) -> Result<bool> {
    let mut is_active = false;
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"filterColumn" => {
                tag.leave_out(&[b"colId", b"hiddenButton", b"showButton"]);
                is_active |= has_child(xml)?;
            }
            // Whoever reads the open element reports that a filter's settings are lost.
            Token::Start(_) => xml.leave_out()?,
            Token::End | Token::Finish => return Ok(is_active),
            Token::Text(_) => {}
        }
    }
}

fn has_child(xml: &mut XmlReader<impl Input>) -> Result<bool> {
    let mut found = false;
    loop {
        match xml.next_token()? {
            Token::Start(_) => {
                found = true;
                xml.leave_out()?;
            }
            Token::End | Token::Finish => return Ok(found),
            Token::Text(_) => {}
        }
    }
}
