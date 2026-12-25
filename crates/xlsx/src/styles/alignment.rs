use sheetwrite_document::{
    Alignment, FileProblems, HorizontalAlignment, Indent, ReadingOrder, RelativeIndent,
    RotationDegrees, TextRotation, VerticalAlignment,
};

use crate::number::{parse_flag, parse_index};
use crate::problem::known;
use crate::xml::tag::StartTag;

/// Up to here `textRotation` counts upwards from level, and after it downwards.
const UPRIGHT_DEGREES: u8 = 90;

pub(super) fn parse_alignment(tag: StartTag<'_>, problems: &mut FileProblems) -> Alignment {
    let mut alignment = Alignment::default();
    for attribute in tag.attributes() {
        let value = attribute.value.bytes();
        let is_on = Some(parse_flag(value));

        match attribute.name {
            b"horizontal" => alignment.horizontal = known(problems, parse_horizontal(value)),
            b"vertical" => alignment.vertical = known(problems, parse_vertical(value)),
            b"textRotation" => alignment.rotation = known(problems, parse_rotation(value)),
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
            b"readingOrder" => alignment.reading_order = known(problems, parse_order(value)),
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

fn parse_rotation(value: &[u8]) -> Option<TextRotation> {
    let degrees = match parse_small_index(value)? {
        254 => return Some(TextRotation::ByContext),
        255 => return Some(TextRotation::Stacked),
        up @ 0..=UPRIGHT_DEGREES => i8::try_from(up).ok()?,
        down => -i8::try_from(down - UPRIGHT_DEGREES).ok()?,
    };

    RotationDegrees::new(degrees).map(TextRotation::Degrees)
}

const fn parse_horizontal(word: &[u8]) -> Option<HorizontalAlignment> {
    Some(match word {
        b"general" => HorizontalAlignment::General,
        b"left" => HorizontalAlignment::Left,
        b"center" => HorizontalAlignment::Center,
        b"right" => HorizontalAlignment::Right,
        b"fill" => HorizontalAlignment::Fill,
        b"justify" => HorizontalAlignment::Justify,
        b"centerContinuous" => HorizontalAlignment::CenterAcrossSelection,
        b"distributed" => HorizontalAlignment::Distributed,
        _ => return None,
    })
}

const fn parse_vertical(word: &[u8]) -> Option<VerticalAlignment> {
    Some(match word {
        b"top" => VerticalAlignment::Top,
        b"center" => VerticalAlignment::Center,
        b"bottom" => VerticalAlignment::Bottom,
        b"justify" => VerticalAlignment::Justify,
        b"distributed" => VerticalAlignment::Distributed,
        _ => return None,
    })
}

const fn parse_order(value: &[u8]) -> Option<ReadingOrder> {
    Some(match value {
        b"0" => ReadingOrder::ByContext,
        b"1" => ReadingOrder::LeftToRight,
        b"2" => ReadingOrder::RightToLeft,
        _ => return None,
    })
}
