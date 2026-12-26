use rustc_hash::FxHashMap;
use sheetwrite_base::NumberKey;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::eval::number_format::section_color;
use crate::eval::number_locale::NumberLocale;

/// Scrolling meets most numbers again in the next frame. Finding the text of one takes about
/// 11 ns, writing it 160 to 280.
const NUMBERS_MAX: usize = 16_384;
const FORMATS_MAX: usize = 1_024;

/// What a reader keeps from one view to the next: the texts of numbers. It is only faster with
/// it. One memory can serve several workbooks.
#[derive(Debug, Default)]
pub struct ViewMemory {
    formats: Vec<KnownFormat>,
    /// Mostly one for each code: a sheet has few number locales.
    formats_by_code: FxHashMap<String, Vec<FormatPlace>>,
    numbers: FxHashMap<(NumberKey, FormatPlace), KnownNumber>,
    texts: String,
}

/// It has its whole locale, because two workbooks can call different ones by the same tag.
#[derive(Debug)]
struct KnownFormat {
    /// Empty for General.
    code: String,
    locale: NumberLocale,
}

/// Where a format is in the memory. It is only valid until the memory is emptied.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct FormatPlace(u32);

#[derive(Clone, Copy, Debug)]
struct KnownNumber {
    text_start: u32,
    text_end: u32,
    section_color: u8,
}

impl ViewMemory {
    /// Empties a memory that is full. It keeps twice the cells of a view: with fewer, a view of
    /// more numbers than [`NUMBERS_MAX`] would write all of them again each time.
    pub(super) fn make_room(&mut self, cell_count: usize) {
        let of_view = cell_count.saturating_mul(2);
        let is_full = self.numbers.len() > NUMBERS_MAX.max(of_view)
            || self.formats.len() > FORMATS_MAX.max(of_view);
        if is_full {
            *self = Self::default();
        }
    }

    pub(super) fn format(&mut self, code: &str, locale: &NumberLocale) -> FormatPlace {
        let of_code = self.formats_by_code.get(code);
        let known = of_code.into_iter().flatten().copied().find(|place| {
            let format = &self.formats[usize_from_u32(place.0)];
            format.locale == *locale
        });
        known.unwrap_or_else(|| {
            let place = FormatPlace(u32_from_usize(self.formats.len()));
            self.formats.push(KnownFormat {
                code: code.to_owned(),
                locale: locale.clone(),
            });
            let of_code = self.formats_by_code.entry(code.to_owned());
            of_code.or_default().push(place);
            place
        })
    }

    /// The text of a number and the color of its format's section.
    pub(super) fn shown_number(&mut self, number: f64, format: FormatPlace) -> (&str, u8) {
        let Self {
            formats,
            numbers,
            texts,
            ..
        } = self;
        let key = (NumberKey::of(number), format);
        let known = *numbers.entry(key).or_insert_with(|| {
            let KnownFormat { code, locale } = &formats[usize_from_u32(format.0)];
            let text_start = u32_from_usize(texts.len());
            texts.push_str(&locale.cell_text(number, code));
            KnownNumber {
                text_start,
                text_end: u32_from_usize(texts.len()),
                section_color: section_color(number, code),
            }
        });

        let text = usize_from_u32(known.text_start)..usize_from_u32(known.text_end);
        (&texts[text], known.section_color)
    }
}

#[cfg(test)]
mod tests;
