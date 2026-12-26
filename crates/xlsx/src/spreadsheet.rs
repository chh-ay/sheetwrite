use std::borrow::Cow;

use sheetwrite_base::CellError;

use crate::error::{PackageFault, Result, XmlFault};
use crate::escaped_text::decode_escapes;
use crate::input::Input;
use crate::number::{parse_flag, parse_index};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::xml::writer::OpenTag;

pub(crate) const MAIN_NAMESPACE: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

pub(crate) const OFFICE_RELATIONSHIPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The second is that of files saved as "Strict Open XML".
const NAMESPACES: [&str; 2] = [
    MAIN_NAMESPACE,
    "http://purl.oclc.org/ooxml/spreadsheetml/main",
];

/// The root element of one of the workbook's own parts.
pub(crate) fn spreadsheet_part<'x>(xml: &'x mut String, name: &'static str) -> OpenTag<'x> {
    OpenTag::root(xml, name)
        .attribute("xmlns", MAIN_NAMESPACE)
        .attribute("xmlns:r", OFFICE_RELATIONSHIPS)
}

pub(crate) fn check_root(xml: &mut XmlReader<impl Input>, name: &[u8]) -> Result<()> {
    let Token::Start(root) = xml.next_token()? else {
        return Err(xml.locate(XmlFault::Syntax));
    };

    if is_root(root, name) {
        Ok(())
    } else {
        Err(xml.locate(PackageFault::Root))
    }
}

pub(crate) fn is_root(tag: StartTag<'_>, name: &[u8]) -> bool {
    let namespace = tag.declared_namespace();
    tag.local_name() == name
        && namespace.is_some_and(|written| NAMESPACES.contains(&&*written.decode()))
}

pub(crate) fn has_flag(tag: StartTag<'_>, name: &[u8]) -> bool {
    tag.attribute(name)
        .is_some_and(|flag| parse_flag(flag.bytes()))
}

/// What a reader made of an element inside its own.
pub(crate) enum Child {
    Read,
    Unknown,
}

/// Gives the start tag of each element in the open one, up to its end.
pub(crate) fn read_children(
    xml: &mut XmlReader<impl Input>,
    mut read: impl FnMut(StartTag<'_>) -> Child,
) -> Result<()> {
    loop {
        match xml.next_token()? {
            Token::Start(tag) => match read(tag) {
                Child::Read => xml.finish_element()?,
                Child::Unknown => xml.skip_unread()?,
            },
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

/// 0 without the attribute, `None` for one that is no number.
pub(crate) fn number_or_zero(tag: StartTag<'_>, name: &[u8]) -> Option<u32> {
    match tag.attribute(name) {
        Some(written) => parse_index(written.bytes()),
        None => Some(0),
    }
}

/// The value of `r:id`, whose prefix is the file's choice.
pub(crate) fn relationship_id(tag: StartTag<'_>) -> Option<Cow<'_, str>> {
    let id = tag.attribute_where(|name| name.ends_with(b":id"))?;
    Some(id.decode())
}

pub(crate) fn parse_error(text: &str) -> Option<CellError> {
    CellError::from_shown_text(text).filter(|error| *error != CellError::Busy)
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Rich {
    pub(crate) has_runs: bool,
    pub(crate) has_phonetic: bool,
}

impl Rich {
    pub(crate) fn read(xml: &mut XmlReader<impl Input>, target: &mut String) -> Result<Self> {
        let mut rich = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => match tag.local_name() {
                    b"t" => read_text(xml, target)?,
                    b"r" => {
                        rich.has_runs = true;
                        read_run(xml, target)?;
                    }
                    // Whoever opened the file hears of these once for each text.
                    b"rPh" => {
                        rich.has_phonetic = true;
                        xml.leave_out()?;
                    }
                    // How a reading aid looks, which every text of some programs has without one.
                    b"phoneticPr" => xml.leave_out()?,
                    _ => xml.skip_unread()?,
                },
                Token::End | Token::Finish => return Ok(rich),
                Token::Text(_) => {}
            }
        }
    }
}

fn read_run(xml: &mut XmlReader<impl Input>, target: &mut String) -> Result<()> {
    loop {
        match xml.next_token()? {
            Token::Start(tag) if tag.local_name() == b"t" => read_text(xml, target)?,
            // `has_runs` stands for the formats of all runs.
            Token::Start(tag) if tag.local_name() == b"rPr" => xml.leave_out()?,
            Token::Start(_) => xml.skip_unread()?,
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

/// Resolves Excel's own escapes such as `_x000D_` too.
pub(crate) fn read_text(xml: &mut XmlReader<impl Input>, target: &mut String) -> Result<()> {
    let start = target.len();
    xml.read_text(target)?;
    decode_escapes(target, start);
    Ok(())
}
