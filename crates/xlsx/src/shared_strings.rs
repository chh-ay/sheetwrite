use sheetwrite_base::number_conversion::usize_from_u32;

use crate::error::Result;
use crate::input::Input;
use crate::problem::{Problem, ProblemKind, Problems};
use crate::spreadsheet::{check_root, Rich};
use crate::xml::reader::{Token, XmlReader};

/// The texts most cells refer to by number, in one buffer.
#[derive(Debug, Default)]
pub(crate) struct SharedStrings {
    text: String,
    /// Where each text ends; it starts where the one before ends.
    ends: Vec<usize>,
    problems: Problems,
}

impl SharedStrings {
    pub(crate) fn read(mut xml: XmlReader<impl Input>) -> Result<Self> {
        check_root(&mut xml, b"sst")?;

        let mut strings = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) if tag.local_name() == b"si" => {
                    let rich = Rich::read(&mut xml, &mut strings.text)?;
                    strings.end_text(rich);
                }
                Token::Start(_) => xml.skip_element()?,
                Token::Finish => return Ok(strings),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    fn end_text(&mut self, rich: Rich) {
        self.ends.push(self.text.len());

        if rich.has_runs {
            self.problems.report(ProblemKind::RichText, None);
        }

        if rich.has_phonetic {
            self.problems.report(ProblemKind::PhoneticText, None);
        }
    }

    pub(crate) fn get(&self, index: u32) -> Option<&str> {
        let position = usize_from_u32(index);
        let end = *self.ends.get(position)?;
        let start = position
            .checked_sub(1)
            .map_or(0, |before| self.ends[before]);

        self.text.get(start..end)
    }

    pub(crate) fn problems(&self) -> &[Problem] {
        self.problems.as_slice()
    }
}
