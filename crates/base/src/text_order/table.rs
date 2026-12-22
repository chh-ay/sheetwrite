//! Reads `order.bin`, which `scripts/text-order.ts` writes: what each character
//! outside ASCII weighs.

use std::sync::LazyLock;

use super::ascii::ASCII_WEIGHTS;
use super::ascii::LAST_ASCII_WEIGHT;
use crate::number_conversion::u32_from_usize;
use crate::number_conversion::usize_from_u32;

static ORDER: &[u8] = include_bytes!("order.bin");
/// Read on the first text with a character outside ASCII.
static TABLE: LazyLock<Table> = LazyLock::new(Table::read);

const PAGE_BITS: u32 = 6;
const PAGE_SIZE: usize = 1 << PAGE_BITS;
/// Every listed character is below U+10000.
const PAGE_COUNT: usize = 0x1_0000 >> PAGE_BITS;
/// The page that lists nothing, shared by all code ranges without an entry.
const EMPTY_PAGE: u32 = 0;

/// The change from one letter to the next, as the generator numbers them.
const CHANGE_LETTER: u32 = 0;
const CHANGE_VARIANT: u32 = 2;
const CHANGE_LETTER_VARIANT: u32 = 3;
const CHANGE_COUNT: u32 = 4;

/// The first weight's top byte. ASCII weights are even and lie below these.
const LEAD_BITS: u32 = 24;
pub(super) const LEAD_LOWEST: u8 = 1;
const LEAD_BY_CODE: u8 = LAST_ASCII_WEIGHT + 2;
pub(super) const LEAD_HANGUL: u8 = LEAD_BY_CODE + 1;
pub(super) const LEAD_IDEOGRAPH: u8 = LEAD_HANGUL + 1;
pub(super) const LEAD_IDEOGRAPH_EXTENSION: u8 = LEAD_IDEOGRAPH + 1;
const LEAD_REPEATING_SIGN: u8 = LEAD_IDEOGRAPH_EXTENSION + 1;

const FIRST_SYLLABLE: u32 = 0xAC00;
const FIRST_INITIAL: u32 = 0x1100;
const SYLLABLES_PER_INITIAL: u32 = 588;
/// Above every syllable's place.
const HANGUL_VOWELS_AND_FINALS: u32 = 0x1_0000;

pub(super) const VOICED_MARK: char = '\u{3099}';
const VOWEL_KANA: [char; 5] = ['あ', 'い', 'う', 'え', 'お'];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Unlisted,
    Letter,
    /// Reads as several letters; `value` is the start in `several`, and the
    /// letters end at the next `None`.
    Several,
    /// A combining mark; `accent` is its weight.
    Mark,
    /// Counts only between texts that are equal otherwise; `form` is its rank.
    Last,
    Ignored,
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub(super) value: u32,
    pub(super) accent: u16,
    pub(super) form: u8,
    pub(super) kind: Kind,
}

const UNLISTED: Entry = Entry {
    value: 0,
    accent: 0,
    form: 0,
    kind: Kind::Unlisted,
};

pub(super) struct Table {
    /// The page of each 64 codes, in pages.
    pages: Vec<u32>,
    entries: Vec<Entry>,
    several: Vec<Option<char>>,
    vowels: [u32; VOWEL_KANA.len()],
}

/// Numbers of seven bits a byte, the lowest first; the top bit says more follow.
struct Reader(&'static [u8]);

impl Reader {
    // The table is read once, and copies of this at each use made reading it 30% larger.
    #[inline(never)]
    fn number(&mut self) -> u32 {
        let mut value = 0;
        let mut shift = 0;
        while let Some((&byte, rest)) = self.0.split_first() {
            self.0 = rest;
            value |= u32::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        value
    }

    /// `from` moved up or down by the next number, whose lowest bit is the sign.
    fn step(&mut self, from: u32) -> u32 {
        let value = self.number();
        if value & 1 == 0 {
            from.wrapping_add(value >> 1)
        } else {
            from.wrapping_sub((value >> 1) + 1)
        }
    }

    fn small<Small: TryFrom<u32> + Default>(&mut self) -> Small {
        Small::try_from(self.number()).unwrap_or_default()
    }

    /// The next stream: its length, then its bytes.
    fn stream(&mut self) -> Self {
        let length = usize_from_u32(self.number());
        let (stream, rest) = self.0.split_at(length.min(self.0.len()));
        self.0 = rest;
        Self(stream)
    }
}

/// The letter read last, which the next one is a change from.
struct LastLetter {
    entry: Entry,
    /// The ASCII weight before it, and how many letters ago that was.
    lead: u8,
    place: u32,
}

impl LastLetter {
    fn change(&mut self, change: u32, code: u32, variants: &mut Reader) {
        if change == CHANGE_LETTER || change == CHANGE_LETTER_VARIANT {
            let ascii = ASCII_WEIGHTS.get(usize_from_u32(code));
            (self.lead, self.place) = ascii.map_or((self.lead, self.place + 1), |&own| (own, 0));
            self.entry.value = weight(self.lead + u8::from(self.place > 0), self.place);
            (self.entry.accent, self.entry.form) = (0, 0);
        }
        if change == CHANGE_VARIANT || change == CHANGE_LETTER_VARIANT {
            (self.entry.accent, self.entry.form) = (variants.small(), variants.small());
        }
    }
}

const fn weight(lead: u8, place: u32) -> u32 {
    #[expect(clippy::as_conversions, reason = "const: From is not const")]
    let top = (lead as u32) << LEAD_BITS;
    top | place
}

impl Table {
    pub(super) fn get() -> &'static Self {
        &TABLE
    }

    fn read() -> Self {
        let mut table = Self {
            pages: vec![EMPTY_PAGE; PAGE_COUNT],
            entries: vec![UNLISTED; PAGE_SIZE],
            several: Vec::new(),
            vowels: [0; VOWEL_KANA.len()],
        };
        let mut order = Reader(ORDER);
        table.read_letters(&mut order);
        table.read_several(&mut order.stream());
        for kind in [Kind::Mark, Kind::Last, Kind::Ignored] {
            table.read_weights(&mut order.stream(), kind);
        }
        for (place, kana) in VOWEL_KANA.into_iter().enumerate() {
            table.vowels[place] = table.entry(kana).value;
        }
        table
    }

    fn read_letters(&mut self, order: &mut Reader) {
        let (mut runs, mut steps, mut variants) = (order.stream(), order.stream(), order.stream());
        let mut listed = Vec::new();
        let mut code = 0;
        let mut last = LastLetter {
            entry: Entry {
                kind: Kind::Letter,
                ..UNLISTED
            },
            lead: 0,
            place: 0,
        };

        while !runs.0.is_empty() {
            let run = runs.number();
            let change = run & (CHANGE_COUNT - 1);
            let step = steps.step(0);
            for _ in 0..=run >> CHANGE_COUNT.trailing_zeros() {
                code = step.wrapping_add(code);
                last.change(change, code, &mut variants);
                self.set(code, last.entry);
                listed.push(code);
            }
        }
        self.add_capitals(&listed);
    }

    /// The generator leaves out a capital that weighs what its small letter weighs.
    fn add_capitals(&mut self, listed: &[u32]) {
        for character in listed.iter().filter_map(|&code| char::from_u32(code)) {
            let mut capitals = character.to_uppercase();
            let (Some(capital), None) = (capitals.next(), capitals.next()) else {
                continue;
            };
            // The micro sign shares the capital of the letter mu, which isn't its own.
            let is_own = capital.to_lowercase().eq([character]);
            if is_own && self.entry(capital).kind == Kind::Unlisted {
                self.set(u32::from(capital), self.entry(character));
            }
        }
    }

    fn read_several(&mut self, stream: &mut Reader) {
        let (mut code, mut letter) = (0, 0);
        while !stream.0.is_empty() {
            code = stream.step(code);
            let entry = Entry {
                value: u32_from_usize(self.several.len()),
                accent: stream.small(),
                form: stream.small(),
                kind: Kind::Several,
            };
            self.set(code, entry);
            for _ in 0..stream.number() {
                letter = stream.step(letter);
                self.several.extend(char::from_u32(letter).map(Some));
            }
            self.several.push(None);
        }
    }

    fn read_weights(&mut self, stream: &mut Reader, kind: Kind) {
        let (mut code, mut value) = (0, 0);
        while !stream.0.is_empty() {
            code = stream.step(code);
            value = stream.step(value);
            let accent = u16::try_from(value).unwrap_or_default();
            let form = if kind == Kind::Last {
                u8::try_from(value).unwrap_or(u8::MAX)
            } else {
                0
            };
            self.set(
                code,
                Entry {
                    value,
                    accent,
                    form,
                    kind,
                },
            );
        }
    }

    fn set(&mut self, code: u32, entry: Entry) {
        let Some(page) = self.pages.get_mut(usize_from_u32(code >> PAGE_BITS)) else {
            return;
        };
        if *page == EMPTY_PAGE {
            *page = u32_from_usize(self.entries.len() >> PAGE_BITS);
            self.entries
                .resize(self.entries.len() + PAGE_SIZE, UNLISTED);
        }
        let slot = (usize_from_u32(*page) << PAGE_BITS) + (usize_from_u32(code) & (PAGE_SIZE - 1));
        self.entries[slot] = entry;
    }

    #[inline]
    pub(super) fn entry(&self, character: char) -> Entry {
        let code = usize_from_u32(u32::from(character));
        let Some(&page) = self.pages.get(code >> PAGE_BITS) else {
            return UNLISTED;
        };
        self.entries[(usize_from_u32(page) << PAGE_BITS) + (code & (PAGE_SIZE - 1))]
    }

    /// The letters a [`Kind::Several`] entry reads as, up to the first `None`.
    pub(super) fn several(&self, entry: Entry) -> &[Option<char>] {
        &self.several[usize_from_u32(entry.value)..]
    }

    /// The first weight of the vowel a kana ends with, numbered from 1.
    pub(super) fn vowel(&self, number: u8) -> Option<u32> {
        self.vowels
            .get(usize::from(number).checked_sub(1)?)
            .copied()
    }
}

/// The first weight of a character the table doesn't list.
pub(super) fn weight_by_code(character: char) -> u32 {
    let code = u32::from(character);
    match character {
        '\u{AC00}'..='\u{D7A3}' => weight(LEAD_HANGUL, (code - FIRST_SYLLABLE) * 2 + 1),
        // Right before the syllables that start with it.
        '\u{1100}'..='\u{1112}' => weight(
            LEAD_HANGUL,
            (code - FIRST_INITIAL) * SYLLABLES_PER_INITIAL * 2,
        ),
        '\u{1160}'..='\u{11FF}' => weight(LEAD_HANGUL, HANGUL_VOWELS_AND_FINALS + code),
        '\u{4E00}'..='\u{9FFF}' => weight(LEAD_IDEOGRAPH, code),
        '\u{3400}'..='\u{4DBF}' => weight(LEAD_IDEOGRAPH_EXTENSION, code),
        '々' | '〱'..='〵' | '〻' | 'ー' | 'ｰ' | 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ' => {
            weight(LEAD_REPEATING_SIGN, code)
        }
        _ => weight(LEAD_BY_CODE, small_letter(character)),
    }
}

/// Capitals of the scripts the table leaves out stay equal to their small letters.
fn small_letter(character: char) -> u32 {
    let mut letters = character.to_lowercase();
    match (letters.next(), letters.next()) {
        (Some(letter), None) => u32::from(letter),
        _ => u32::from(character),
    }
}

pub(super) const LOWEST_WEIGHT: u32 = weight(LEAD_LOWEST, 0);

#[expect(
    clippy::as_conversions,
    reason = "the shift leaves the eight bits of the lead"
)]
pub(super) const fn lead_of(first: u32) -> u8 {
    (first >> LEAD_BITS) as u8
}
