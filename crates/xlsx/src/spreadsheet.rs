//! What the parts of a workbook have in common.

use crate::error::{PackageFault, Result, XmlFault};
use crate::escaped_text::decode_escapes;
use crate::input::Input;
use crate::xml::reader::{Token, XmlReader};

/// The second is that of files saved as "Strict Open XML".
const NAMESPACES: [&str; 2] = [
    "http://schemas.openxmlformats.org/spreadsheetml/2006/main",
    "http://purl.oclc.org/ooxml/spreadsheetml/main",
];

/// Takes the part's first start tag, which must be `name` of the spreadsheet format.
pub(crate) fn check_root(xml: &mut XmlReader<impl Input>, name: &[u8]) -> Result<()> {
    let Token::Start(root) = xml.next_token()? else {
        return Err(xml.locate(XmlFault::Syntax));
    };

    let is_root = root.local_name() == name
        && root
            .declared_namespace()
            .is_some_and(|namespace| NAMESPACES.contains(&&*namespace.decode()));
    if is_root {
        Ok(())
    } else {
        Err(xml.locate(PackageFault::Root))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Rich {
    pub(crate) has_runs: bool,
    pub(crate) has_phonetic: bool,
}

impl Rich {
    /// Appends the text of the open `<si>` or `<is>` to `target`, up to its end tag.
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
                    b"rPh" | b"phoneticPr" => {
                        rich.has_phonetic = true;
                        xml.skip_element()?;
                    }
                    _ => xml.skip_element()?,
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
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => return Ok(()),
            Token::Text(_) => {}
        }
    }
}

pub(crate) fn read_text(xml: &mut XmlReader<impl Input>, target: &mut String) -> Result<()> {
    let start = target.len();
    loop {
        match xml.next_token()? {
            Token::Text(text) => target.push_str(&text.decode()),
            Token::Start(_) => xml.skip_element()?,
            Token::End | Token::Finish => {
                decode_escapes(target, start);
                return Ok(());
            }
        }
    }
}
