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

use crate::number_conversion::u32_from_usize;
use crate::number_conversion::usize_from_u32;
use ascii::ASCII_LAST_RANKS;
use ascii::ASCII_WEIGHTS;
use ascii::LAST_ASCII_WEIGHT;
use table::lead_of;
use table::weight_by_code;
use table::Entry;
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
/// The ends of the letters and of the six levels in front of the characters
/// that count last.
const LEVELS_BEFORE_LAST: usize = 2 + FORM_LEVEL_WEIGHTS.len();
/// The last place where [`push_accented_key`] takes a letter outside ASCII.
const LAST_SHORT_PLACE: usize = 63;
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
    let same_start = same_start(left.as_bytes(), right.as_bytes());
    let mut left_letters = AsciiLetters::new(&left.as_bytes()[same_start..]);
    let mut right_letters = AsciiLetters::new(&right.as_bytes()[same_start..]);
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

/// Whether `=` is TRUE for the two texts, as with [`compare_texts`] but without their order.
#[must_use]
pub fn equal_texts(left: &str, right: &str) -> bool {
    let (mut left_bytes, mut right_bytes) = (left.bytes(), right.bytes());
    loop {
        match (left_bytes.next(), right_bytes.next()) {
            (None, None) => return true,
            (Some(one), Some(other)) if one == other => {}
            (Some(one), Some(other))
                if one.is_ascii_alphanumeric() && other.is_ascii_alphanumeric() =>
            {
                // The first letters or digits that differ decide, whatever comes after them.
                if !one.eq_ignore_ascii_case(&other) {
                    return false;
                }
            }
            (Some(one), None) | (None, Some(one)) if one.is_ascii_alphanumeric() => return false,
            _ => return compare_texts(left, right).is_eq(),
        }
    }
}

/// How many bytes both texts start with. What stands there weighs the same in
/// both, so the letters after it decide.
fn same_start(left: &[u8], right: &[u8]) -> usize {
    let pairs = left.iter().zip(right);
    pairs.take_while(|(one, other)| one == other).count()
}

/// Appends bytes to `key` whose plain order is [`compare_texts`]'s order, and
/// which are the same for equal texts. Keys never need a separator to compare,
/// only their own ends.
pub fn push_text_key(text: &str, key: &mut Vec<u8>) {
    if text.is_ascii() {
        let letters_start = key.len();
        let weights = text.bytes().map(|byte| ASCII_WEIGHTS[usize::from(byte)]);
        key.extend(weights.filter(|&weight| weight != LEVEL_END));
        if key.len() - letters_start < text.len() {
            key.extend_from_slice(&[LEVEL_END; LEVELS_BEFORE_LAST]);
            for last in ascii_last_characters(text) {
                last.push(key);
            }
        }
        return;
    }
    if push_accented_key(text, key) {
        return;
    }

    let weights = Weights::of(text);
    for letter in &weights.letters {
        push_first_weight(letter.first, key);
    }
    weights.push_ties(key);
}

fn push_first_weight(first: u32, key: &mut Vec<u8>) {
    let [lead, high, middle, low] = first.to_be_bytes();
    if lead > LAST_ASCII_WEIGHT + 1 {
        key.extend_from_slice(&[lead, high, middle, low]);
    } else if lead & 1 == 1 {
        // The table lists far fewer letters than two bytes can number.
        key.extend_from_slice(&[lead, middle, low]);
    } else {
        key.push(lead);
    }
}

/// Writes the key of a text in one pass when only letters and their accents
/// count in it, as in most texts of European languages. Otherwise leaves `key`
/// as it was and answers false.
fn push_accented_key(text: &str, key: &mut Vec<u8>) -> bool {
    let start = key.len();
    let table = Table::get();
    // The level of accents: the marks in front of the first letter, then each
    // letter's accent, one higher than its weight.
    let mut accents = [1; LAST_SHORT_PLACE + 1];
    let mut accents_end = 0;

    for (place, character) in (1..).zip(text.chars()) {
        let ascii_weight = ASCII_WEIGHTS.get(usize_from_u32(character.into()));
        if let Some(&weight) = ascii_weight.filter(|&&weight| weight != LEVEL_END) {
            key.push(weight);
            continue;
        }

        let entry = table.entry(character);
        let is_letter = entry.kind == Kind::Letter && entry.form == 0;
        let accent = u8::try_from(entry.accent).unwrap_or(u8::MAX);
        if !is_letter || u32::from(accent) >= LONG_ACCENT || place > LAST_SHORT_PLACE {
            key.truncate(start);
            return false;
        }

        push_first_weight(entry.value, key);
        if accent != 0 {
            accents[place] = accent + 1;
            accents_end = place + 1;
        }
    }

    if accents_end > 0 {
        key.push(LEVEL_END);
        key.extend_from_slice(&accents[..accents_end]);
    }
    true
}

struct AsciiLetters<'text> {
    bytes: &'text [u8],
    has_last: bool,
}

impl<'text> AsciiLetters<'text> {
    const fn new(bytes: &'text [u8]) -> Self {
        Self {
            bytes,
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
    first_weights(left)
        .cmp(first_weights(right))
        .then_with(|| compare_ties(left, right))
}

fn first_weights(text: &str) -> impl Iterator<Item = u32> + '_ {
    Parts::new(text).filter_map(|part| match part {
        Part::Letter(letter) => Some(letter.first),
        Part::Mark(_) | Part::Last(_) => None,
    })
}

fn compare_ties(left: &str, right: &str) -> Ordering {
    if left.is_ascii() && right.is_ascii() {
        return ascii_last_characters(left).cmp(ascii_last_characters(right));
    }
    let (mut left_key, mut right_key) = (Vec::new(), Vec::new());
    Weights::of(left).push_ties(&mut left_key);
    Weights::of(right).push_ties(&mut right_key);
    left_key.cmp(&right_key)
}

/// A character that counts last. A later place sorts first, then a lower rank.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct LastCharacter {
    place: u32,
    rank: u8,
}

impl LastCharacter {
    fn behind(letter_count: usize, rank: u8) -> Self {
        Self {
            place: u32::MAX - u32_from_usize(letter_count),
            rank,
        }
    }

    fn push(&self, key: &mut Vec<u8>) {
        key.extend_from_slice(&self.place.to_be_bytes());
        key.push(self.rank);
    }
}

fn ascii_last_characters(text: &str) -> impl Iterator<Item = LastCharacter> + '_ {
    let mut letter_count = 0;
    text.bytes().filter_map(move |byte| {
        let rank = ASCII_LAST_RANKS[usize::from(byte)];
        if rank == 0 {
            letter_count += 1;
            None
        } else {
            Some(LastCharacter::behind(letter_count, rank))
        }
    })
}

#[derive(Default)]
struct Weights {
    accent_in_front: u32,
    letters: Vec<Letter>,
    last: Vec<LastCharacter>,
    is_empty: bool,
}

impl Weights {
    fn of(text: &str) -> Self {
        let mut weights = Self {
            letters: Vec::with_capacity(text.len()),
            is_empty: text.is_empty(),
            ..Self::default()
        };
        for part in Parts::new(text) {
            match part {
                Part::Letter(letter) => weights.letters.push(letter),
                Part::Mark(accent) => match weights.letters.last_mut() {
                    Some(letter) => letter.accent += accent,
                    None => weights.accent_in_front += accent,
                },
                Part::Last(rank) => {
                    let place = LastCharacter::behind(weights.letters.len(), rank);
                    weights.last.push(place);
                }
            }
        }
        weights
    }

    /// Appends what decides between texts with the same letters, one level
    /// after the other. Weights go in one higher, so that [`LEVEL_END`] is
    /// lower. Zeros at the end of a level and of the key are left out.
    fn push_ties(&self, key: &mut Vec<u8>) {
        let is_plain = |letter: &Letter| letter.accent == 0 && letter.has_plain_form();
        if self.accent_in_front == 0
            && self.last.is_empty()
            && !self.letters.is_empty()
            && self.letters.iter().all(is_plain)
        {
            return;
        }

        let start = key.len();
        key.push(LEVEL_END);
        let accents = self.letters.iter().map(|letter| letter.accent);
        push_level(key, std::iter::once(self.accent_in_front).chain(accents));
        if self.letters.iter().all(|letter| letter.has_plain_form()) {
            key.extend_from_slice(&[LEVEL_END; FORM_LEVEL_WEIGHTS.len()]);
        } else {
            for level in FORM_LEVEL_WEIGHTS {
                push_level(key, self.letters.iter().map(|letter| level(letter).into()));
            }
        }
        for last in &self.last {
            last.push(key);
        }

        while key.len() > start && key.last() == Some(&LEVEL_END) {
            key.pop();
        }
        // Only an empty text comes before one of ignored characters alone.
        if key.len() == start && self.letters.is_empty() && !self.is_empty {
            key.push(LEVEL_END);
        }
    }
}

type LevelWeight = fn(&Letter) -> u8;

const FORM_LEVEL_WEIGHTS: [LevelWeight; 5] = [
    |letter| if letter.is_kana() { 0 } else { letter.form },
    |letter| letter.kana(KANA_LARGE),
    |letter| letter.repeats,
    |letter| letter.kana(KANA_HIRAGANA),
    |letter| letter.kana(KANA_WIDE),
];

fn push_level(key: &mut Vec<u8>, weights: impl Iterator<Item = u32>) {
    let mut end = key.len();
    for weight in weights {
        let [low, ..] = (weight.min(LONG_ACCENT) + 1).to_le_bytes();
        key.push(low);
        if weight >= LONG_ACCENT {
            let long = u16::try_from(weight).unwrap_or(u16::MAX);
            key.extend_from_slice(&long.to_be_bytes());
        }
        if weight != 0 {
            end = key.len();
        }
    }
    key.truncate(end);
    key.push(LEVEL_END);
}

#[derive(Clone, Copy)]
struct Letter {
    first: u32,
    accent: u32,
    form: u8,
    repeats: u8,
}

impl Letter {
    const fn has_plain_form(self) -> bool {
        self.form == 0 && self.repeats == 0
    }

    const fn is_kana(self) -> bool {
        self.form & KANA_FLAG != 0
    }

    fn kana(self, property: u8) -> u8 {
        u8::from(self.is_kana() && self.form & property != 0)
    }
}

/// What a character adds to a text's weight; an ignored one adds nothing.
enum Part {
    Letter(Letter),
    /// An accent for the letter before it.
    Mark(u32),
    Last(u8),
}

struct Parts<'text> {
    table: &'static Table,
    characters: Chars<'text>,
    several: &'static [Option<char>],
    previous: Option<Letter>,
}

impl<'text> Parts<'text> {
    fn new(text: &'text str) -> Self {
        Self {
            table: Table::get(),
            characters: text.chars(),
            several: &[],
            previous: None,
        }
    }

    fn listed(character: char, entry: Entry) -> Letter {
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

    const fn mark(&mut self, accent: u32) -> Part {
        if let Some(previous) = &mut self.previous {
            previous.accent += accent;
        }
        Part::Mark(accent)
    }

    fn next_of_several(&mut self) -> Option<Letter> {
        let (&character, rest) = self.several.split_first()?;
        let Some(letter) = character else {
            self.several = &[];
            return None;
        };
        self.several = rest;
        Some(Self::listed(letter, self.table.entry(letter)))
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

impl Iterator for Parts<'_> {
    type Item = Part;

    fn next(&mut self) -> Option<Part> {
        if let Some(letter) = self.next_of_several() {
            return Some(Part::Letter(letter));
        }

        loop {
            let character = self.characters.next()?;
            let entry = self.table.entry(character);
            let letter = match entry.kind {
                Kind::Ignored => continue,
                Kind::Last => return Some(Part::Last(entry.form)),
                Kind::Mark => return Some(self.mark(entry.accent.into())),
                Kind::Several => {
                    self.several = self.table.several(entry);
                    self.previous = None;
                    let mut first = self.next_of_several()?;
                    first.accent += u32::from(entry.accent);
                    first.form = first.form.max(entry.form);
                    return Some(Part::Letter(first));
                }
                Kind::Letter => Self::listed(character, entry),
                Kind::Unlisted => self
                    .repeated(character)
                    .unwrap_or_else(|| Self::listed(character, entry)),
            };
            self.previous = Some(letter);
            return Some(Part::Letter(letter));
        }
    }
}
