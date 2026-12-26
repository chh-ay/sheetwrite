use std::io::Write;

use super::BUFFER_BYTES;
use crate::error::Result;
use crate::package::NewPart;
use crate::xml::distinct_texts::DistinctTexts;
use crate::xml::escaped_text::CellText;
use crate::xml::spreadsheet::spreadsheet_part;
use crate::xml::writer::OpenTag;

pub(super) fn write_shared_strings<W: Write>(
    part: &mut NewPart<W>,
    texts: &DistinctTexts,
) -> Result<()> {
    let mut xml = String::new();
    let root = spreadsheet_part(&mut xml, "sst").content().leave_open();
    for text in texts.iter() {
        if xml.len() >= BUFFER_BYTES {
            part.write(xml.as_bytes())?;
            xml.clear();
        }

        let is_trimmed = text.trim() == text && !text.contains('\n');
        OpenTag::new(&mut xml, "si")
            .content()
            .child("t")
            .optional_attribute("xml:space", (!is_trimmed).then_some("preserve"))
            .text(CellText(text));
    }

    root.resume(&mut xml).end();
    part.write(xml.as_bytes())
}
