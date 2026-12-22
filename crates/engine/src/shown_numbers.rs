//! What cells show for their numbers. The host passes many numbers at once,
//! each with the format it has after pivots and conditional formats, and gets
//! all texts as one block, so no text crosses the border alone.

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::{format_text, section_color};
use crate::eval::number_locale::{NumberLocale, NumberLocales};

const MONTHS: usize = 12;
const DAYS: usize = 7;
/// Strings per locale in the host's packed table: tag, decimal separator,
/// group separator, date separator, short date, long time, whether the
/// formula bar shows a whole date's time (`1`, or empty for not), long date,
/// then month names, month abbreviations, day names and day abbreviations from Sunday.
pub(crate) const LOCALE_FIELDS: usize = 8 + 2 * MONTHS + 2 * DAYS;

/// A number format: a code, empty for General, and a locale's tag, empty for
/// US English.
#[derive(Clone, Copy, Debug)]
pub struct NumberFormat<'a> {
    pub code: &'a str,
    pub locale: &'a str,
}

impl NumberFormat<'_> {
    const fn is_general(&self) -> bool {
        self.code.is_empty() || self.code.eq_ignore_ascii_case("general")
    }
}

/// Shows numbers as cells do, in the locales the host has added.
#[derive(Debug, Default)]
pub struct NumberFormatter {
    locales: NumberLocales,
}

impl NumberFormatter {
    /// Replaces the locales with those of a packed table; false, keeping the
    /// ones before, when the table is not whole.
    pub fn set_locales(&mut self, packed: &[String]) -> bool {
        let (rows, rest) = packed.as_chunks::<LOCALE_FIELDS>();
        if !rest.is_empty() {
            return false;
        }

        self.locales = NumberLocales::new(rows.iter().map(|row| (row[0].clone(), locale_of(row))));
        true
    }

    /// What a cell shows for a text in the format `code`: its text section.
    #[must_use]
    pub fn show_text(&self, text: &str, code: &str) -> String {
        format_text(text, code)
    }

    /// The texts of `numbers`, each in the format of `formats` that its index
    /// names; an index past the end is General. `places` narrows a General
    /// number to the characters that fit besides a minus sign, 0 for a cell
    /// wide enough; it may be shorter than `numbers`.
    ///
    /// The block holds where each text ends, as little-endian `u32` counted
    /// in UTF-16 units; then a byte for each number, Excel's color number of
    /// its format section, 1 to 56, or 0; then all texts as UTF-8. A text of
    /// one `#` fills its cell.
    #[must_use]
    pub fn show(
        &self,
        numbers: &[f64],
        indices: &[u32],
        formats: &[NumberFormat<'_>],
        places: &[u8],
    ) -> Vec<u8> {
        const GENERAL: NumberFormat<'_> = NumberFormat {
            code: "",
            locale: "",
        };

        let ends_length = numbers.len() * size_of::<u32>();
        let mut block = vec![0; ends_length + numbers.len()];
        let mut end = 0;
        for (at, (&number, &index)) in numbers.iter().zip(indices).enumerate() {
            let format = formats.get(usize_from_u32(index)).unwrap_or(&GENERAL);
            let locale = (!format.locale.is_empty()).then_some(format.locale);
            let text = match places.get(at) {
                Some(&room) if room > 0 && format.is_general() => {
                    self.locales.general_text(number, usize::from(room), locale)
                }
                _ => self.locales.cell_text(number, Some(format.code), locale),
            };

            end += u32_from_usize(text.encode_utf16().count());
            block[at * size_of::<u32>()..][..size_of::<u32>()].copy_from_slice(&end.to_le_bytes());
            block[ends_length + at] = section_color(number, format.code);
            block.extend_from_slice(text.as_bytes());
        }

        block
    }
}

/// A locale from its packed strings.
pub(crate) fn locale_of(row: &[String; LOCALE_FIELDS]) -> NumberLocale {
    const NAMES: usize = 8;
    let name = |at: usize| row[NAMES + at].clone();
    NumberLocale {
        decimal: row[1].clone(),
        group: row[2].clone(),
        date_separator: row[3].clone(),
        short_date: row[4].clone(),
        long_time: row[5].clone(),
        long_date: row[7].clone(),
        month_names: std::array::from_fn(name),
        month_abbreviations: std::array::from_fn(|month| name(MONTHS + month)),
        day_names: std::array::from_fn(|day| name(2 * MONTHS + day)),
        day_abbreviations: std::array::from_fn(|day| name(2 * MONTHS + DAYS + day)),
        whole_date_shows_time: !row[6].is_empty(),
    }
}

#[cfg(test)]
mod tests {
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
        let block = NumberFormatter::default().show(&numbers, &indices, &formats, &[]);
        let expected = cases.map(|(.., text, color)| (text.to_owned(), color));
        assert_eq!(cut(&block, cases.len()), expected);
    }

    #[test]
    fn places_narrow_general_numbers_only() {
        let formats = ["", "0.00"].map(|code| NumberFormat { code, locale: "" });
        let numbers = [1234.5678, 1234.5678, 1234.5678, 1234.5678];
        let block =
            NumberFormatter::default().show(&numbers, &[0, 0, 0, 1], &formats, &[6, 3, 0, 3]);
        let expected = ["1234.6", "#", "1234.5678", "1234.57"].map(|text| (text.to_owned(), 0));
        assert_eq!(cut(&block, numbers.len()), expected);
    }
}
