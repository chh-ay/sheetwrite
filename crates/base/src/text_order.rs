//! Excel's order of texts, found from what Excel answers. Letters decide first,
//! then accents, then form (wide, raised, circled) and for kana size, repeating
//! signs, script and width; hyphens, apostrophes and control characters decide
//! last. Two texts are equal when all of these are.
//!
//! Characters the table doesn't list sort by code: emoji, rare scripts and
//! private use between the listed letters and Hangul, then the ideographs.
//! Where Excel contradicts itself (several heavy marks on one letter), the
//! marks add up, which keeps every sort consistent.

mod ascii;
mod table;

use std::cmp::Ordering;
use std::str::Chars;

use crate::number_conversion::usize_from_u32;
use ascii::ASCII_WEIGHTS;
use ascii::LAST_ASCII_WEIGHT;
use table::lead_of;
use table::weight_by_code;
use table::Kind;
use table::Table;
use table::LEAD_HANGUL;
use table::LEAD_IDEOGRAPH;
use table::LEAD_IDEOGRAPH_EXTENSION;
use table::LEAD_LOWEST;
use table::LOWEST_WEIGHT;
use table::VOICED_MARK;

/// Below every weight, so a text sorts before any longer one it starts.
const LEVEL_END: u8 = 0;
/// An accent from here on takes three bytes.
const LONG_ACCENT: u32 = 0xFE;

/// What a kana's form byte holds instead of a form.
const KANA_FLAG: u8 = 0x80;
const KANA_VOWEL_SHIFT: u8 = 3;
const KANA_VOWEL_MASK: u8 = 0b111;
const KANA_LARGE: u8 = 0b100;
const KANA_HIRAGANA: u8 = 0b10;
const KANA_WIDE: u8 = 0b1;

const REPEATS_KANA: u8 = 1;
const REPEATS_VOWEL: u8 = 2;

/// Compares two texts as Excel's sorts and `<` do; equal means `=` is TRUE.
#[must_use]
pub fn compare_texts(left: &str, right: &str) -> Ordering {
    let mut left_letters = AsciiLetters::new(left);
    let mut right_letters = AsciiLetters::new(right);
    loop {
        let (Some(left_weight), Some(right_weight)) = (left_letters.next(), right_letters.next())
        else {
            return compare_beyond_ascii(left, right);
        };
        if left_weight != right_weight {
            return left_weight.cmp(&right_weight);
        }
        if left_weight == LEVEL_END {
            break;
        }
    }

    if left_letters.has_last || right_letters.has_last {
        compare_ties(left, right)
    } else {
        Ordering::Equal
    }
}

/// Appends bytes to `key` whose plain order is [`compare_texts`]'s order, and
/// which are the same for equal texts. Keys never need a separator to compare,
/// only their own ends.
pub fn push_text_key(text: &str, key: &mut Vec<u8>) {
    if text.is_ascii() {
        let mut has_last = false;
        for byte in text.bytes() {
            let weight = ASCII_WEIGHTS[usize::from(byte)];
            if weight == LEVEL_END {
                has_last = true;
            } else {
                key.push(weight);
            }
        }
        if has_last {
            push_ties(text, key);
        }
        return;
    }

    let mut letters = Letters::new(text);
    let mut is_plain = true;
    for letter in letters.by_ref() {
        is_plain &= letter.accent == 0 && letter.form == 0;
        let lead = lead_of(letter.first);
        if lead <= LAST_ASCII_WEIGHT && lead & 1 == 0 {
            key.push(lead);
        } else {
            key.extend_from_slice(&letter.first.to_be_bytes());
        }
    }
    if !is_plain || letters.has_more_than_letters {
        push_ties(text, key);
    }
}

/// The first weights of a text while it stays within ASCII.
struct AsciiLetters<'text> {
    bytes: &'text [u8],
    /// Whether a character that counts last was passed over.
    has_last: bool,
}

impl<'text> AsciiLetters<'text> {
    const fn new(text: &'text str) -> Self {
        Self {
            bytes: text.as_bytes(),
            has_last: false,
        }
    }

    /// The next letter's weight, [`LEVEL_END`] at the end, `None` at a
    /// character outside ASCII.
    #[inline]
    fn next(&mut self) -> Option<u8> {
        while let Some((&byte, rest)) = self.bytes.split_first() {
            let weight = *ASCII_WEIGHTS.get(usize::from(byte))?;
            self.bytes = rest;
            if weight != LEVEL_END {
                return Some(weight);
            }
            self.has_last = true;
        }
        Some(LEVEL_END)
    }
}

#[cold]
#[inline(never)]
fn compare_beyond_ascii(left: &str, right: &str) -> Ordering {
    let left_letters = Letters::new(left).map(|letter| letter.first);
    let right_letters = Letters::new(right).map(|letter| letter.first);
    left_letters
        .cmp(right_letters)
        .then_with(|| compare_ties(left, right))
}

fn compare_ties(left: &str, right: &str) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    let (mut left_key, mut right_key) = (Vec::new(), Vec::new());
    push_ties(left, &mut left_key);
    push_ties(right, &mut right_key);
    left_key.cmp(&right_key)
}

/// Everything that decides between texts with the same letters, one level
/// after the other. Weights go in one higher, so that [`LEVEL_END`] is lower,
/// and what is zero up to the end of a level or of the key is left out.
fn push_ties(text: &str, key: &mut Vec<u8>) {
    let start = key.len();
    key.push(LEVEL_END);
    let mut end = start;
    let letters = || Letters::new(text);

    push_level(key, &mut end, accents(text));
    push_level(
        key,
        &mut end,
        letters().map(|letter| {
            if letter.is_kana() {
                0
            } else {
                letter.form.into()
            }
        }),
    );
    push_level(
        key,
        &mut end,
        letters().map(|letter| letter.kana(KANA_LARGE)),
    );
    push_level(key, &mut end, letters().map(|letter| letter.repeats.into()));
    push_level(
        key,
        &mut end,
        letters().map(|letter| letter.kana(KANA_HIRAGANA)),
    );
    push_level(
        key,
        &mut end,
        letters().map(|letter| letter.kana(KANA_WIDE)),
    );
    push_last_characters(text, key, &mut end);

    // Only an empty text comes before one of ignored characters alone.
    if end == start && !text.is_empty() && letters().next().is_none() {
        end = start + 1;
    }
    key.truncate(end);
}

/// `end` moves behind the last weight that isn't zero.
fn push_level(key: &mut Vec<u8>, end: &mut usize, weights: impl Iterator<Item = u32>) {
    let level_start = key.len();
    let mut level_end = level_start;
    for weight in weights {
        let [low, ..] = (weight.min(LONG_ACCENT) + 1).to_le_bytes();
        key.push(low);
        if weight >= LONG_ACCENT {
            let long = u16::try_from(weight).unwrap_or(u16::MAX);
            key.extend_from_slice(&long.to_be_bytes());
        }
        if weight != 0 {
            level_end = key.len();
        }
    }
    key.truncate(level_end);
    if level_end > level_start {
        *end = level_end;
    }
    key.push(LEVEL_END);
}

/// Marks in front of the first letter, then every letter's own accents.
fn accents(text: &str) -> impl Iterator<Item = u32> + '_ {
    let in_front = marks_at_start(Table::get(), text.chars());
    std::iter::once(in_front).chain(Letters::new(text).map(|letter| letter.accent))
}

/// Each character that counts last: a later place sorts first, then its rank.
fn push_last_characters(text: &str, key: &mut Vec<u8>, end: &mut usize) {
    let table = Table::get();
    let mut places_left = u32::MAX;
    for character in text.chars() {
        let entry = table.entry(character);
        match entry.kind {
            Kind::Last => {
                key.extend_from_slice(&places_left.to_be_bytes());
                let [rank, ..] = entry.value.to_le_bytes();
                key.push(rank);
                *end = key.len();
            }
            Kind::Several => {
                let letters = table.several(entry).iter().take_while(|one| one.is_some());
                places_left = letters.fold(places_left, |left, _| left.saturating_sub(1));
            }
            Kind::Letter | Kind::Unlisted => places_left = places_left.saturating_sub(1),
            Kind::Mark | Kind::Ignored => {}
        }
    }
}

/// The sum of the marks before the next letter.
fn marks_at_start(table: &Table, characters: Chars<'_>) -> u32 {
    let mut sum = 0;
    for character in characters {
        let entry = table.entry(character);
        match entry.kind {
            Kind::Mark => sum += u32::from(entry.accent),
            Kind::Last | Kind::Ignored => {}
            Kind::Letter | Kind::Several | Kind::Unlisted => break,
        }
    }
    sum
}

#[derive(Clone, Copy)]
struct Letter {
    first: u32,
    accent: u32,
    /// The form, or for a kana [`KANA_FLAG`] and what it is.
    form: u8,
    repeats: u8,
}

impl Letter {
    const fn is_kana(self) -> bool {
        self.form & KANA_FLAG != 0
    }

    fn kana(self, property: u8) -> u32 {
        u32::from(self.is_kana() && self.form & property != 0)
    }
}

/// The letters of a text with their accents, read in one pass.
struct Letters<'text> {
    table: &'static Table,
    characters: Chars<'text>,
    /// What is left of a character that reads as several letters.
    several: &'static [Option<char>],
    previous: Option<Letter>,
    /// Whether the text holds marks, ignored characters or some that count last.
    has_more_than_letters: bool,
}

impl<'text> Letters<'text> {
    fn new(text: &'text str) -> Self {
        Self {
            table: Table::get(),
            characters: text.chars(),
            several: &[],
            previous: None,
            has_more_than_letters: false,
        }
    }

    fn listed(&self, character: char) -> Letter {
        let entry = self.table.entry(character);
        let first = if entry.kind == Kind::Letter {
            entry.value
        } else {
            weight_by_code(character)
        };
        Letter {
            first,
            accent: entry.accent.into(),
            form: entry.form,
            repeats: 0,
        }
    }

    /// The next letter of a character that reads as several.
    fn next_of_several(&mut self) -> Option<Letter> {
        let (&character, rest) = self.several.split_first()?;
        let mut letter = self.listed(character?);
        if matches!(rest.first(), None | Some(None)) {
            self.several = &[];
            letter.accent += marks_at_start(self.table, self.characters.clone());
        } else {
            self.several = rest;
        }
        Some(letter)
    }

    /// The repeating signs of Japanese and Chinese read as what stands before them.
    fn repeated(&self, character: char) -> Option<Letter> {
        let previous = self.previous?;
        let lead = lead_of(previous.first);
        let same = Letter {
            repeats: REPEATS_KANA,
            ..previous
        };
        match character {
            'ー' | 'ｰ' if previous.is_kana() => {
                let vowel = (previous.form >> KANA_VOWEL_SHIFT) & KANA_VOWEL_MASK;
                Some(Letter {
                    first: self.table.vowel(vowel)?,
                    accent: 0,
                    form: previous.form & !KANA_WIDE | u8::from(character == 'ー'),
                    repeats: REPEATS_VOWEL,
                })
            }
            'ゝ' | 'ヽ' if previous.is_kana() => Some(Letter { accent: 0, ..same }),
            'ゞ' | 'ヾ' if previous.is_kana() => Some(Letter {
                accent: self.table.entry(VOICED_MARK).accent.into(),
                ..same
            }),
            '々' if previous.is_kana() || lead == LEAD_HANGUL => Some(same),
            '々' if matches!(
                lead,
                LEAD_LOWEST | LEAD_IDEOGRAPH | LEAD_IDEOGRAPH_EXTENSION
            ) =>
            {
                Some(Letter {
                    first: LOWEST_WEIGHT,
                    accent: 0,
                    form: 0,
                    repeats: 0,
                })
            }
            _ => None,
        }
    }
}

impl Iterator for Letters<'_> {
    type Item = Letter;

    fn next(&mut self) -> Option<Letter> {
        if let Some(letter) = self.next_of_several() {
            return Some(letter);
        }
        loop {
            let character = self.characters.next()?;
            let entry = self.table.entry(character);
            let mut letter = match entry.kind {
                Kind::Mark | Kind::Last | Kind::Ignored => {
                    self.has_more_than_letters = true;
                    continue;
                }
                Kind::Several => {
                    self.several = self.table.several(entry);
                    self.previous = None;
                    let mut first = self.next_of_several()?;
                    first.accent += u32::from(entry.accent);
                    first.form = first.form.max(entry.form);
                    return Some(first);
                }
                Kind::Letter => self.listed(character),
                Kind::Unlisted => self
                    .repeated(character)
                    .unwrap_or_else(|| self.listed(character)),
            };
            letter.accent += marks_at_start(self.table, self.characters.clone());
            self.previous = Some(letter);
            return Some(letter);
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, None)
    }
}

const _: () = assert!(
    usize_from_u32(LONG_ACCENT) < u8::MAX as usize,
    "a long accent's first byte must stay a byte"
);
