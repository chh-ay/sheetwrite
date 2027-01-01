//! What cells show for their numbers. It takes many numbers at once,
//! each with the format it has after pivots and conditional formats, and gives
//! all texts as one block.

use std::borrow::Cow;

use sheetwrite_base::CellError;
use sheetwrite_document::{CellInput, EntryNote, Formula};

use crate::calc::parse;
use crate::clock::ChosenClock;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::{format_text, section_color};
use crate::eval::number_locale::{NumberLocale, NumberLocales};
use crate::eval::text_entry::{
    fraction, loses_digits, percent_fraction, Conventions, Entry, EntryFormat, ReadText,
    TextSource, TypedInput,
};
use crate::files::csv::{convert, convert_typed, ColumnType, Convert, FieldValue};
use sheetwrite_base::format_code::{FormatKind, NumberForm};

/// What a typed text is, as `read_entries` numbers it.
mod entry_kind {
    pub(super) const TEXT: u32 = 0;
    pub(super) const NUMBER: u32 = 1;
    pub(super) const BOOLEAN: u32 = 2;
    pub(super) const ERROR: u32 = 3;
    pub(super) const FORMULA: u32 = 4;
}

/// More than there are kinds, so a kind and a format share one number.
const ENTRY_KINDS: u32 = 8;

/// `has_format`: the cell has a number format, not General.
fn read_entry(text: &str, has_format: bool, conventions: &Conventions) -> (u32, f64, EntryFormat) {
    match convert(text, Convert::LikeExcel, conventions) {
        FieldValue::Entry(entry) => (entry_kind::NUMBER, entry.number, entry.format),
        FieldValue::Boolean(value) => (entry_kind::BOOLEAN, f64::from(value), EntryFormat::General),
        FieldValue::Error(_) => (entry_kind::ERROR, 0.0, EntryFormat::General),
        FieldValue::Formula if text.starts_with('=') => {
            (entry_kind::FORMULA, 0.0, EntryFormat::General)
        }
        // A file's `+A1` is a formula. Excel keeps an entered one as text.
        FieldValue::Formula | FieldValue::Text => spaced_date(text, conventions)
            .or_else(|| percent_fraction(text, conventions).filter(|_| has_format))
            .map_or((entry_kind::TEXT, 0.0, EntryFormat::General), |entry| {
                (entry_kind::NUMBER, entry.number, entry.format)
            }),
    }
}

/// A date or a time typed with spaces around it, which a file keeps as text.
/// Excel keeps ` Dec99` too: a month that touches its year.
fn spaced_date(text: &str, conventions: &Conventions) -> Option<Entry> {
    let trimmed = text.trim_matches(' ');
    if trimmed.len() == text.len() {
        return None;
    }

    let FieldValue::Entry(entry) = convert(trimmed, Convert::LikeExcel, conventions) else {
        return None;
    };

    let is_one_word = trimmed.bytes().all(|byte| byte.is_ascii_alphanumeric());
    let joins_year = entry.format == EntryFormat::MonthYear && is_one_word;
    let is_date = entry.format.is_date() || entry.format.is_time();
    (is_date && !joins_year).then_some(entry)
}

/// Of `1/2`, `10:30` and `2-Jan`, only the last one.
fn begins_with_its_only_number(text: &str) -> bool {
    let numbers = text.split(|sign: char| !sign.is_ascii_digit());
    text.starts_with(|first: char| first.is_ascii_digit())
        && numbers.filter(|digits| !digits.is_empty()).count() == 1
}

/// A number, TRUE, FALSE or an error. `None` for what stays a text.
fn entry_input(
    text: &str,
    cell_format: Option<&str>,
    conventions: &Conventions,
) -> Option<TypedInput> {
    let trimmed = text.trim();
    let reads_fraction = |code: &&str| {
        let kind = FormatKind::of_code(code);
        !matches!(
            kind,
            FormatKind::Date | FormatKind::Time | FormatKind::Percent
        )
    };
    let in_fractions = cell_format
        .filter(|_| trimmed.contains('/'))
        .filter(reads_fraction)
        .and_then(|_| fraction(trimmed, conventions));
    let (kind, number, format) = in_fractions.map_or_else(
        || read_entry(text, cell_format.is_some(), conventions),
        |entry| (entry_kind::NUMBER, entry.number, entry.format),
    );

    // Behind a blank, Excel reads a number, and a date only when it begins with its only one.
    let is_date = format.is_date() || format.is_time();
    let reads_behind_blank =
        kind == entry_kind::NUMBER && (!is_date || begins_with_its_only_number(trimmed));
    if text.starts_with(' ') && !reads_behind_blank {
        return None;
    }

    let input = match kind {
        entry_kind::NUMBER => {
            return Some(TypedInput {
                input: CellInput::Number(number),
                entry_code: format.code(conventions),
                note: loses_digits(text, number, conventions).then_some(EntryNote::LostDigits),
            });
        }
        entry_kind::BOOLEAN => CellInput::Bool(number > 0.0),
        _ => CellInput::Error(CellError::from_shown_text(&trimmed.to_ascii_uppercase())?),
    };
    Some(input.into())
}

/// Splits after `units` UTF-16 units, or at the end of a shorter text.
fn split_at_utf16(text: &str, units: usize) -> (&str, &str) {
    let is_ascii = text.as_bytes().get(..units).is_some_and(<[u8]>::is_ascii);
    if is_ascii {
        return text.split_at(units);
    }

    let mut left = units;
    let mut at = 0;
    while let Some(&first) = text.as_bytes().get(at).filter(|_| left > 0) {
        // The first byte tells a character's length; four bytes are two units.
        let (bytes, taken) = match first {
            0..0x80 => (1, 1),
            0x80..0xE0 => (2, 1),
            0xE0..0xF0 => (3, 1),
            _ => (4, 2),
        };
        at += bytes;
        left = left.saturating_sub(taken);
    }

    text.split_at(at)
}

/// Two numbers for each text of `spans`, which `read` gives.
fn read_spans(text: &str, spans: &[u32], read: impl Fn(&str) -> (u32, f64)) -> Vec<f64> {
    let mut entries = Vec::with_capacity(spans.len());
    let mut rest = text;
    let mut passed = 0;

    for &[start, end] in spans.as_chunks::<2>().0 {
        let (_, from_start) = split_at_utf16(rest, usize_from_u32(start.saturating_sub(passed)));
        let (entry, after) = split_at_utf16(from_start, usize_from_u32(end.saturating_sub(start)));
        let (kind, number) = read(entry);
        entries.push(f64::from(kind));
        entries.push(number);
        rest = after;
        passed = end;
    }

    entries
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

/// Shows numbers as cells do, in Excel's locales and those added to it. In any other, and for a
/// number without a format, it answers `None`.
#[derive(Debug, Default)]
pub struct NumberFormatter {
    locales: NumberLocales,
}

/// Reads texts for cells in one number locale.
pub(crate) struct TextReader<'l> {
    /// `None` when nobody has passed the locale, which a text cell doesn't need.
    locale: Option<(&'l NumberLocale, Conventions)>,
}

impl<'l> TextReader<'l> {
    /// As a function, for those who read texts without knowing how.
    pub(crate) fn boxed(self) -> Box<ReadText<'l>> {
        Box::new(move |text, cell_format, source| self.input_for(text, cell_format, source))
    }
}

impl TextReader<'_> {
    /// What a text makes in a cell. `cell_format` is `None` for General. The answer is `None`
    /// when it needs a locale that nobody has passed.
    pub(crate) fn input_for(
        &self,
        text: &str,
        cell_format: Option<&str>,
        source: TextSource,
    ) -> Option<TypedInput> {
        match source {
            TextSource::Typed => self.typed_input(text, cell_format),
            TextSource::Pasted {
                brings_format,
                runs_formulas,
            } => {
                let as_formula = (runs_formulas && text.starts_with('='))
                    .then(|| Formula::new(text).filter(|_| parse(text).is_ok()))
                    .flatten();
                if as_formula.is_some() && cell_format != Some("@") {
                    return Some(CellInput::Formula(Cow::Owned(text.to_owned())).into());
                }
                self.pasted_input(text, cell_format, brings_format)
            }
        }
    }

    /// Unlike a typed text, one from another program keeps its apostrophe, and is no formula.
    /// Without a format of its own, it is read as in a General cell.
    fn pasted_input(
        &self,
        text: &str,
        cell_format: Option<&str>,
        brings_format: bool,
    ) -> Option<TypedInput> {
        let as_text = || CellInput::Text(Cow::Owned(text.to_owned()));
        if text.is_empty() {
            return Some(CellInput::Blank.into());
        }
        if cell_format == Some("@") || text.trim().is_empty() {
            return Some(as_text().into());
        }

        let (locale, conventions) = self.locale.as_ref()?;
        let format_along = cell_format.filter(|_| brings_format);
        let read = if brings_format { text.trim() } else { text };
        let entry = entry_input(read, format_along, conventions);
        if entry.is_some() {
            return entry;
        }

        // An accounting format shows 0 as a dash.
        let shows_zero = |code| locale.cell_text(0.0, code).trim() == text.trim();
        let is_zero = format_along.is_some_and(shows_zero);
        let input = if is_zero {
            CellInput::Number(0.0)
        } else {
            as_text()
        };
        Some(input.into())
    }

    fn typed_input(&self, text: &str, cell_format: Option<&str>) -> Option<TypedInput> {
        let as_text = |kept: &str| CellInput::Text(Cow::Owned(kept.to_owned()));
        let trimmed = text.trim();
        let input = if trimmed.is_empty() {
            CellInput::Blank
        } else if cell_format == Some("@") {
            as_text(text)
        } else if text.starts_with('\'') {
            as_text(&trimmed[1..])
        } else if trimmed.len() > 1 && trimmed.starts_with('=') {
            CellInput::Formula(Cow::Owned(trimmed.to_owned()))
        } else {
            let (_, conventions) = self.locale.as_ref()?;
            let entry = entry_input(text, cell_format, conventions);
            return Some(entry.unwrap_or_else(|| as_text(text).into()));
        };

        Some(input.into())
    }
}

impl NumberFormatter {
    pub(crate) const fn locales(&self) -> &NumberLocales {
        &self.locales
    }

    pub(crate) fn text_reader(&self, locale: &str) -> TextReader<'_> {
        let known = self.locales.get(locale);
        TextReader {
            locale: known.map(|own| (own, own.conventions())),
        }
    }

    /// Replaces the locales added before with those of a packed table; false, keeping the
    /// ones before, when the table is not whole.
    #[must_use]
    pub fn set_locales(&mut self, packed: &[String]) -> bool {
        let Some(locales) = NumberLocales::new(packed) else {
            return false;
        };

        self.locales = locales;
        true
    }

    /// What the format `code` makes of a number: a decimal (0), a percentage (1), a date (2) or
    /// only a time (3).
    #[must_use]
    pub fn number_form(&self, code: &str) -> u32 {
        match NumberForm::of_code(code) {
            NumberForm::Decimal => 0,
            NumberForm::Percent => 1,
            NumberForm::Date => 2,
            NumberForm::Time => 3,
        }
    }

    /// What a cell shows for a text in the format `code`: its text section.
    #[must_use]
    pub fn show_text(&self, text: &str, code: &str) -> String {
        format_text(text, code)
    }

    /// Reads texts as Excel reads them when they are typed into cells with the format
    /// `cells`, whose locale gives the signs and the date order. They are parts of
    /// `text`: `spans` has where each starts and ends, in order, in UTF-16 units.
    ///
    /// Two numbers for each text. The first is its kind (0 text, 1 number,
    /// 2 boolean, 3 error, 4 formula) plus 8 times the place of its format in
    /// [`Self::entry_formats`]; the second its number, or 1 and 0 for TRUE and
    /// FALSE. A date without a year is in the clock's year.
    #[must_use]
    pub fn read_entries(
        &self,
        text: &str,
        spans: &[u32],
        cells: &NumberFormat<'_>,
        _clock: ChosenClock,
    ) -> Option<Vec<f64>> {
        let conventions = self.locales.get(cells.locale)?.conventions();
        let has_format = !cells.is_general();
        Some(read_spans(text, spans, |entry| {
            let (kind, number, format) = read_entry(entry, has_format, &conventions);
            (kind + ENTRY_KINDS * format.index(), number)
        }))
    }

    /// Reads the texts of a column that holds numbers, or dates with
    /// `holds_dates`, as a CSV column of that type reads them: in US English,
    /// with every digit of a number, and `2026-01-15T09:30:00` is a date. A
    /// date can also be its serial. `text` and `spans` are those of
    /// [`Self::read_entries`], and so are the two numbers for each text, whose
    /// first is only a kind: number, boolean, or text for what does not fit.
    #[must_use]
    pub fn read_column(
        &self,
        text: &str,
        spans: &[u32],
        holds_dates: bool,
        _clock: ChosenClock,
    ) -> Vec<f64> {
        let conventions = Conventions::us();
        let read = |cell: &str, column| convert_typed(cell, column, &conventions);
        read_spans(text, spans, |cell| {
            let date = holds_dates.then(|| read(cell, ColumnType::Date)).flatten();
            match date.or_else(|| read(cell, ColumnType::Number)) {
                Some(FieldValue::Entry(entry)) => (entry_kind::NUMBER, entry.number),
                _ => match convert(cell.trim_matches(' '), Convert::LikeExcel, &conventions) {
                    FieldValue::Boolean(value) => (entry_kind::BOOLEAN, f64::from(value)),
                    FieldValue::Text
                    | FieldValue::Entry(_)
                    | FieldValue::Error(_)
                    | FieldValue::Formula => (entry_kind::TEXT, 0.0),
                },
            }
        })
    }

    /// The number formats that typed text can give a cell in `locale`, empty
    /// for General.
    #[must_use]
    pub fn entry_formats(&self, locale: &str) -> Option<Vec<String>> {
        let conventions = self.locales.get(locale)?.conventions();
        Some(
            EntryFormat::ALL
                .map(|format| format.code(&conventions).into_owned())
                .into(),
        )
    }

    /// The texts of `numbers`, each in the format of `formats` that its index
    /// names. `places` narrows a General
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
    ) -> Option<Vec<u8>> {
        let known: Vec<(&NumberFormat<'_>, &NumberLocale)> = formats
            .iter()
            .map(|format| Some((format, self.locales.get(format.locale)?)))
            .collect::<Option<_>>()?;

        let ends_length = numbers.len() * size_of::<u32>();
        let mut block = vec![0; ends_length + numbers.len()];
        let mut end = 0;
        for (at, (&number, &index)) in numbers.iter().zip(indices).enumerate() {
            let &(format, locale) = known.get(usize_from_u32(index))?;
            let text = match places.get(at) {
                Some(&room) if room > 0 && format.is_general() => {
                    locale.general_text(number, usize::from(room))
                }
                _ => locale.cell_text(number, format.code),
            };

            end += u32_from_usize(text.encode_utf16().count());
            block[at * size_of::<u32>()..][..size_of::<u32>()].copy_from_slice(&end.to_le_bytes());
            block[ends_length + at] = section_color(number, format.code);
            block.extend_from_slice(text.as_bytes());
        }

        Some(block)
    }
}

#[cfg(test)]
mod tests;
