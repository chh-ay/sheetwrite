use sheetwrite_document::problem::FileProblems;
use sheetwrite_document::style::Alignment;
use sheetwrite_document::style::Indent;
use sheetwrite_document::style::RelativeIndent;

use crate::formats::rotation_from_number;
use crate::problem::known;
use crate::xml::file_words::FileWord;
use crate::xml::number::parse_flag;
use crate::xml::number::parse_index;
use crate::xml::tag::StartTag;

pub(super) fn parse_alignment(tag: StartTag<'_>, problems: &mut FileProblems) -> Alignment {
    let mut alignment = Alignment::default();
    for attribute in tag.attributes() {
        let value = attribute.value.bytes();
        let is_on = Some(parse_flag(value));

        match attribute.name {
            b"horizontal" => alignment.horizontal = known(problems, FileWord::from_word(value)),
            b"vertical" => alignment.vertical = known(problems, FileWord::from_word(value)),
            b"textRotation" => {
                let rotation = parse_small_index(value).and_then(rotation_from_number);
                alignment.rotation = known(problems, rotation);
            }
            b"wrapText" => alignment.wrap_text = is_on,
            b"shrinkToFit" => alignment.shrink_to_fit = is_on,
            b"justifyLastLine" => alignment.justify_last_line = is_on,
            b"indent" => {
                let indent = parse_small_index(value).and_then(Indent::new);
                alignment.indent = known(problems, indent);
            }
            b"relativeIndent" => {
                let indent = parse_relative_indent(value);
                alignment.relative_indent = known(problems, indent);
            }
            b"readingOrder" => {
                alignment.reading_order = known(problems, FileWord::from_word(value))
            }
            _ => {}
        }
    }

    alignment
}

fn parse_small_index(value: &[u8]) -> Option<u8> {
    u8::try_from(parse_index(value)?).ok()
}

fn parse_relative_indent(value: &[u8]) -> Option<RelativeIndent> {
    let (digits, sign) = match value.strip_prefix(b"-") {
        Some(rest) => (rest, -1),
        None => (value, 1),
    };

    RelativeIndent::new(i8::try_from(parse_small_index(digits)?).ok()? * sign)
}
