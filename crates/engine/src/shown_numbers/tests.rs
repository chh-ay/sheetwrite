use super::{NumberFormat, NumberFormatter};
use crate::convert::usize_from_u32;

/// Cuts a block as the host does.
fn cut(block: &[u8], count: usize) -> Vec<(String, u8)> {
    let (ends, rest) = block.split_at(count * 4);
    let (colors, text) = rest.split_at(count);
    let units: Vec<u16> = std::str::from_utf8(text).unwrap().encode_utf16().collect();
    let mut start = 0;
    ends.as_chunks::<4>()
        .0
        .iter()
        .zip(colors)
        .map(|(&bytes, &color)| {
            let end = usize_from_u32(u32::from_le_bytes(bytes));
            let shown = String::from_utf16(&units[start..end]).unwrap();
            start = end;
            (shown, color)
        })
        .collect()
}

#[test]
fn a_block_holds_each_text_with_its_section_color() {
    let formats = [
        "",
        "0.0%;[Red]-0.0%",
        "m/d/yyyy",
        "[$€-407] 0;[Color 10]0",
        "[$😀]0",
    ]
    .map(|code| NumberFormat { code, locale: "" });
    let cases = [
        (1234.5, 0, "1234.5", 0),
        (-0.5, 1, "-50.0%", 3),
        (-1.0, 2, "#", 0),
        (2469.0, 3, "€ 2469", 0),
        (-7.0, 3, "7", 10),
        (1.0, 4, "😀1", 0),
        (0.25, 9, "0.25", 0),
    ];

    let numbers = cases.map(|(number, ..)| number);
    let indices = cases.map(|(_, index, ..)| index);
    let block = NumberFormatter::default().show_numbers(&numbers, &indices, &formats, &[]);
    let expected = cases.map(|(.., text, color)| (text.to_owned(), color));
    assert_eq!(cut(&block, cases.len()), expected);
}

#[test]
fn places_narrow_general_numbers_only() {
    let formats = ["", "0.00"].map(|code| NumberFormat { code, locale: "" });
    let numbers = [1234.5678, 1234.5678, 1234.5678, 1234.5678];
    let block =
        NumberFormatter::default().show_numbers(&numbers, &[0, 0, 0, 1], &formats, &[6, 3, 0, 3]);
    let expected = ["1234.6", "#", "1234.5678", "1234.57"].map(|text| (text.to_owned(), 0));
    assert_eq!(cut(&block, numbers.len()), expected);
}
