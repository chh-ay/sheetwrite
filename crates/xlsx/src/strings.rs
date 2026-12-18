//! The shared strings table: every string of the workbook's text cells, once.
//! All strings live in one buffer with one offset each, so a table of a
//! million strings is two allocations, and a cell holds only an index.

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::error::{FormatFault, Limit, Result};
use crate::io::{Input, Output};
use crate::limits::Limits;
use crate::problem::{report, Problem, ProblemCode};
use crate::schema::{MAIN_NAMESPACE, MAIN_NAMESPACES, XML_DECLARATION};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name};
use crate::xml::text::{decode_escapes, decode_text, push_escaped, push_utf8};
use crate::zip::writer::ZipWriter;

/// Strings addressed by index, in one buffer.
#[derive(Debug, Default)]
pub struct SharedStrings {
    text: String,
    /// Where each string ends in `text`; it starts where the one before ends.
    ends: Vec<u32>,
    problems: Vec<Problem>,
}

/// The element a table reader is inside.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Document,
    Table,
    Item,
    ItemText,
    Run,
    RunText,
}

/// Where the start tag of `element` leads from `place`; `None` for an
/// element the table reader does not read.
const fn opened(place: Place, element: &[u8]) -> Option<Place> {
    match (place, element) {
        (Place::Document, b"sst") => Some(Place::Table),
        (Place::Table, b"si") => Some(Place::Item),
        (Place::Item, b"t") => Some(Place::ItemText),
        (Place::Item, b"r") => Some(Place::Run),
        (Place::Run, b"t") => Some(Place::RunText),
        _ => None,
    }
}

/// Where the end tag of the element at `place` leads back to.
const fn closed(place: Place) -> Place {
    match place {
        Place::ItemText | Place::Run => Place::Item,
        Place::RunText => Place::Run,
        Place::Item => Place::Table,
        Place::Table | Place::Document => Place::Document,
    }
}

impl SharedStrings {
    /// The string at `index`, as a cell's [`crate::Value::SharedString`] names it.
    #[must_use]
    pub fn get(&self, index: u32) -> Option<&str> {
        let position = usize_from_u32(index);
        let end = usize_from_u32(*self.ends.get(position)?);
        let start = match position.checked_sub(1) {
            Some(before) => usize_from_u32(self.ends[before]),
            None => 0,
        };
        self.text.get(start..end)
    }

    /// The number of strings.
    #[must_use]
    pub fn count(&self) -> u32 {
        u32_from_usize(self.ends.len())
    }

    /// Every string back to back, in index order: with [`Self::ends`], the
    /// whole table in two buffers, for a host that copies it out at once.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where each string ends in [`Self::text`], in bytes; it starts where the one before ends.
    #[must_use]
    pub fn ends(&self) -> &[u32] {
        &self.ends
    }

    /// Adds `text` as the next string and returns its index.
    pub fn push(&mut self, text: &str) -> u32 {
        self.text.push_str(text);
        self.seal()
    }

    /// The problems found while reading: what was read but not kept as the file had it.
    pub fn take_problems(&mut self) -> Vec<Problem> {
        std::mem::take(&mut self.problems)
    }

    /// Ends the string whose text was appended to the buffer; returns its index.
    fn seal(&mut self) -> u32 {
        let index = self.count();
        self.ends.push(u32_from_usize(self.text.len()));
        index
    }

    /// Reads the table `input` holds; `part` names it in errors. Rich text
    /// runs are joined and phonetic guides left out, each reported once.
    pub fn read<I: Input>(input: I, part: &str, limits: &Limits) -> Result<Self> {
        let mut xml = XmlReader::new(input, part, limits);
        let mut strings = Self::default();
        strings
            .read_items(&mut xml, limits.shared_strings_max)
            .map_err(|error| xml.locate(error))?;
        Ok(strings)
    }

    fn read_items<I: Input>(&mut self, xml: &mut XmlReader<I>, count_max: u32) -> Result<()> {
        let mut place = Place::Document;
        let mut text_start = 0;
        let (mut rich, mut phonetic) = (false, false);
        loop {
            match xml.next()? {
                Token::Start { name } => {
                    let qualified = xml.bytes(name);
                    let element = local_name(qualified);
                    let root = place != Place::Document
                        || declares_namespace(qualified, xml.attributes(), MAIN_NAMESPACES);
                    phonetic |= place == Place::Item && matches!(element, b"rPh" | b"phoneticPr");
                    match opened(place, element).filter(|_| root) {
                        Some(inside) => place = inside,
                        None if place == Place::Document => return Err(FormatFault::Root.into()),
                        None => xml.skip_element()?,
                    }
                    rich |= place == Place::Run;
                    text_start = self.text.len();
                }
                Token::End => {
                    self.close(place, text_start, count_max)?;
                    place = closed(place);
                }
                Token::Text(span) if matches!(place, Place::ItemText | Place::RunText) => {
                    decode_text(xml.bytes(span), &mut self.text)?;
                }
                Token::Literal(span) if matches!(place, Place::ItemText | Place::RunText) => {
                    push_utf8(xml.bytes(span), &mut self.text)?;
                }
                Token::Text(_) | Token::Literal(_) => {}
                Token::Finish => break,
            }
        }
        if rich {
            report(&mut self.problems, ProblemCode::RichTextFlattened, None);
        }
        if phonetic {
            report(&mut self.problems, ProblemCode::PhoneticTextDropped, None);
        }
        Ok(())
    }

    /// Ends the element at `place`: a text's escapes are decoded, an item becomes a string.
    fn close(&mut self, place: Place, text_start: usize, count_max: u32) -> Result<()> {
        if matches!(place, Place::ItemText | Place::RunText) {
            decode_escapes(&mut self.text, text_start);
        }
        if place == Place::Item {
            if self.count() >= count_max {
                return Err(Limit::SharedStrings.into());
            }
            self.seal();
        }
        Ok(())
    }

    /// Writes the table as the entry `zip` has open.
    pub(crate) fn write<O: Output>(&self, zip: &mut ZipWriter<O>) -> Result<()> {
        let mut xml = Vec::new();
        xml.extend_from_slice(XML_DECLARATION.as_bytes());
        xml.extend_from_slice(b"<sst xmlns=\"");
        xml.extend_from_slice(MAIN_NAMESPACE.as_bytes());
        xml.extend_from_slice(b"\">");
        for index in 0..self.count() {
            xml.extend_from_slice(b"<si><t xml:space=\"preserve\">");
            push_escaped(&mut xml, self.get(index).unwrap_or_default());
            xml.extend_from_slice(b"</t></si>");
            if xml.len() >= FLUSH_BYTES {
                zip.write(&xml)?;
                xml.clear();
            }
        }
        xml.extend_from_slice(b"</sst>");
        zip.write(&xml)
    }
}

/// The XML buffer goes to the deflater once it holds this much.
const FLUSH_BYTES: usize = 64 * 1024;
/// Slots per string the index keeps at least: the load factor stays under one half.
const SLOTS_PER_STRING: usize = 2;
const SLOT_COUNT_MIN: usize = 1024;
/// The multiplier of the Fx hash, which spreads the bits of each word mixed in.
const HASH_MULTIPLIER: u64 = 0x517c_c1b7_2722_0a95;
/// The multiplier of the finishing step, the first of `MurmurHash3`'s.
const FINISH_MULTIPLIER: u64 = 0xff51_afd7_ed55_8ccd;

/// A [`SharedStrings`] under construction that gives equal strings one
/// index: what a writer shares text through when its source has no table.
#[derive(Debug, Default)]
pub struct StringTable {
    strings: SharedStrings,
    /// Open addressing over string indexes plus one; 0 marks an empty slot.
    slots: Vec<u32>,
}

impl StringTable {
    /// The index of `text` in the table, adding it when it is new.
    pub fn intern(&mut self, text: &str) -> u32 {
        if self.slots.len() < (self.strings.ends.len() + 1) * SLOTS_PER_STRING {
            self.grow();
        }
        let mut slot = slot_of(text, self.slots.len());
        loop {
            let Some(index) = self.slots[slot].checked_sub(1) else {
                let index = self.strings.push(text);
                self.slots[slot] = index + 1;
                return index;
            };
            if self.strings.get(index) == Some(text) {
                return index;
            }
            slot = (slot + 1) & (self.slots.len() - 1);
        }
    }

    /// The table, to write once every cell has its index.
    #[must_use]
    pub const fn strings(&self) -> &SharedStrings {
        &self.strings
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        let slot_count = (self.slots.len() * 2).max(SLOT_COUNT_MIN);
        self.slots.clear();
        self.slots.resize(slot_count, 0);
        for index in 0..self.strings.count() {
            let mut slot = slot_of(self.strings.get(index).unwrap_or_default(), slot_count);
            while self.slots[slot] != 0 {
                slot = (slot + 1) & (slot_count - 1);
            }
            self.slots[slot] = index + 1;
        }
    }
}

/// The first slot to try for `text` in a table of `slot_count` slots, a power of two.
fn slot_of(text: &str, slot_count: usize) -> usize {
    let mut hash = 0_u64;
    let (words, remainder) = text.as_bytes().as_chunks::<8>();
    for word in words {
        hash = (hash.rotate_left(5) ^ u64::from_le_bytes(*word)).wrapping_mul(HASH_MULTIPLIER);
    }
    for byte in remainder {
        hash = (hash.rotate_left(5) ^ u64::from(*byte)).wrapping_mul(HASH_MULTIPLIER);
    }
    // Without this step, texts that differ only in their last bytes, such as
    // `row-000001` and `row-000002`, crowd together: the 100,987 texts of the
    // 1,000,000-cell workbook took 70 probes each, and take 0.75 with it.
    hash = (hash ^ hash >> 33).wrapping_mul(FINISH_MULTIPLIER);
    hash ^= hash >> 33;
    let folded = u32::try_from(hash >> 32).unwrap_or(0);
    usize_from_u32(folded) & (slot_count - 1)
}
