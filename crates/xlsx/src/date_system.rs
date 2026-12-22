use crate::number::parse_flag;
use crate::xml::tag::StartTag;

/// The day that date number 0 stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateSystem {
    #[default]
    From1900,
    /// Workbooks that began in Excel for the Mac.
    From1904,
}

impl DateSystem {
    /// Reads a `<workbookPr>`.
    pub(crate) fn parse(tag: StartTag<'_>) -> Self {
        match tag.attribute(b"date1904") {
            Some(flag) if parse_flag(flag.bytes()) => Self::From1904,
            Some(_) | None => Self::From1900,
        }
    }
}
