//! What cells show for their numbers. The host passes many numbers at once,
//! each with the format it has after pivots and conditional formats, and gets
//! all texts as one block, so no text crosses the border alone.

use crate::clock::ChosenClock;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::{format_text, section_color};
use crate::eval::number_locale::{locale_of, NumberLocales, LOCALE_FIELDS};
use crate::eval::text_entry::EntryFormat;
use crate::files::csv::{convert, Convert, FieldValue};

/// What a typed text is, as `read_entries` numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum EntryKind {
    Text,
    Number,
    Boolean,
    Error,
    Formula,
}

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

    /// Reads each text as Excel reads it when it is typed into a cell, in the
    /// signs and the date order of `locale`. Three numbers for each text: its
    /// kind (0 text, 1 number, 2 boolean, 3 error, 4 formula); its number, or
    /// 1 and 0 for TRUE and FALSE; and the place of its format in
    /// [`Self::entry_formats`]. A date without a year is in the clock's year.
    #[must_use]
    pub fn read_entries(&self, texts: &[String], locale: &str, _clock: ChosenClock) -> Vec<f64> {
        let conventions = self.locales.conventions(locale);
        texts
            .iter()
            .flat_map(|text| {
                let (kind, number, format) = match convert(text, Convert::LikeExcel, &conventions) {
                    FieldValue::Entry(entry) => (EntryKind::Number, entry.number, entry.format),
                    FieldValue::Boolean(value) => {
                        (EntryKind::Boolean, f64::from(value), EntryFormat::General)
                    }
                    FieldValue::Error(_) => (EntryKind::Error, 0.0, EntryFormat::General),
                    FieldValue::Formula if text.starts_with('=') => {
                        (EntryKind::Formula, 0.0, EntryFormat::General)
                    }
                    // A file's `+A1` is a formula. Excel keeps an entered one as text.
                    FieldValue::Formula | FieldValue::Text => {
                        (EntryKind::Text, 0.0, EntryFormat::General)
                    }
                };

                [f64::from(kind as u8), number, f64::from(format.index())]
            })
            .collect()
    }

    /// The number formats that typed text can give a cell in `locale`, empty
    /// for General.
    #[must_use]
    pub fn entry_formats(&self, locale: &str) -> Vec<String> {
        let conventions = self.locales.conventions(locale);
        EntryFormat::ALL
            .map(|format| format.code(&conventions).into_owned())
            .into()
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
    pub fn show_numbers(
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

#[cfg(test)]
mod tests;
