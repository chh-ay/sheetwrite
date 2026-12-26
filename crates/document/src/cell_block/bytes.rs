//! The bytes of a block, which servers and browsers keep: tag, version, size, then each
//! part the block holds. A list is written in runs, so an entry that repeats is there
//! once. Numbers have 8 bytes for each cell, and what is only an index has 4.
//!
//! In a block from outside, the styles are places in the list of its edit. In a range of an
//! open workbook they are numbers of that workbook, and nobody may keep those bytes.

use sheetwrite_base::number_conversion::{div_floor, u32_from_usize, u32_halves, usize_from_u32};
use sheetwrite_base::CellKind;

use super::texts::Texts;
use super::{BlockData, BlockKind, BlockSize, CellBlock, CellOffset, Content, FormulaCell, Stored};

const TAG: u32 = u32::from_le_bytes(*b"SWCB");
/// Raise it with every change to the layout or its meaning. Each version that a release
/// has written stays readable.
const VERSION: u32 = 1;

const PARTS_CONTENT: u8 = 1;
const PARTS_STYLES: u8 = 2;
const PARTS_BOTH: u8 = 3;

/// The lowest bit of a run's header; without it, one entry follows, which repeats.
const RUN_HAS_ENTRIES: u32 = 1;
const RUN_HEADER_BYTES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    OtherFormat,
    OtherVersion(u32),
    Damaged,
    /// It holds what no cell can hold, such as an infinite number.
    InvalidCell(CellOffset),
    TooLarge,
}

trait Entry: Copy + PartialEq {
    const BYTES: usize;
    /// A run that repeats must save more than its entry and two headers, its own and the
    /// next one's.
    const REPEATS_MIN: usize = div_floor(2 * RUN_HEADER_BYTES, Self::BYTES) + 2;

    fn write(entries: &[Self], out: &mut Vec<u8>);
    /// `None` for bytes that are no entry.
    fn append(bytes: &[u8], entries: &mut Vec<Self>) -> Option<()>;
}

impl Entry for BlockKind {
    const BYTES: usize = 1;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend(entries.iter().map(|kind| kind.byte()));
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) -> Option<()> {
        for &byte in bytes {
            entries.push(Self::from_byte(byte)?);
        }

        Some(())
    }
}

impl Entry for u32 {
    const BYTES: usize = 4;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend(entries.iter().flat_map(|entry| entry.to_le_bytes()));
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) -> Option<()> {
        let words = bytes.as_chunks::<4>().0;
        entries.extend(words.iter().map(|word| Self::from_le_bytes(*word)));

        Some(())
    }
}

impl Entry for u64 {
    const BYTES: usize = 8;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend(entries.iter().flat_map(|entry| entry.to_le_bytes()));
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) -> Option<()> {
        let words = bytes.as_chunks::<8>().0;
        entries.extend(words.iter().map(|word| Self::from_le_bytes(*word)));

        Some(())
    }
}

impl CellBlock {
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        write_u32(&mut out, TAG);
        write_u32(&mut out, VERSION);
        write_u32(&mut out, self.size.rows.get());
        write_u32(&mut out, self.size.columns.get());

        match &self.data {
            BlockData::Content(content) => {
                out.push(PARTS_CONTENT);
                write_content(&mut out, content);
            }
            BlockData::Styles(styles) => {
                out.push(PARTS_STYLES);
                write_runs(&mut out, styles);
            }
            BlockData::Both(content, styles) => {
                out.push(PARTS_BOTH);
                write_content(&mut out, content);
                write_runs(&mut out, styles);
            }
        }

        out
    }

    /// A few bytes can describe a huge blank block, hence `cells_max`.
    pub fn from_bytes(bytes: &[u8], cells_max: u32) -> Result<Self, ReadError> {
        let mut input = Input { rest: bytes };
        if input.u32() != Ok(TAG) {
            return Err(ReadError::OtherFormat);
        }

        let version = input.u32()?;
        if version != VERSION {
            return Err(ReadError::OtherVersion(version));
        }

        let size = input.size()?;
        let cell_count = size
            .cell_count()
            .filter(|&count| count <= cells_max)
            .map(usize_from_u32)
            .ok_or(ReadError::TooLarge)?;
        let data = match input.u8()? {
            PARTS_CONTENT => BlockData::Content(input.content(size, cell_count)?),
            PARTS_STYLES => BlockData::Styles(input.runs(cell_count)?),
            PARTS_BOTH => {
                BlockData::Both(input.content(size, cell_count)?, input.runs(cell_count)?)
            }
            _ => return Err(ReadError::Damaged),
        };

        if input.rest.is_empty() {
            Ok(Self { size, data })
        } else {
            Err(ReadError::Damaged)
        }
    }
}

fn write_u32(out: &mut Vec<u8>, number: u32) {
    out.extend_from_slice(&number.to_le_bytes());
}

fn write_count(out: &mut Vec<u8>, count: usize) {
    write_u32(out, u32_from_usize(count));
}

/// What the payload of a cell is in the bytes.
enum Payload {
    None,
    Number,
    Index,
}

const fn payload_of(kind: BlockKind) -> Payload {
    match kind {
        BlockKind::NotLoaded | BlockKind::Loaded(CellKind::Empty) => Payload::None,
        BlockKind::Loaded(CellKind::Number) => Payload::Number,
        BlockKind::Loaded(
            CellKind::Bool | CellKind::String | CellKind::Error | CellKind::Formula,
        ) => Payload::Index,
    }
}

fn write_content(out: &mut Vec<u8>, content: &Content) {
    let mut numbers = Vec::new();
    let mut indexes = Vec::new();
    for (&kind, &payload) in content.kinds.iter().zip(&content.payloads) {
        match payload_of(kind) {
            Payload::None => {}
            Payload::Number => numbers.push(payload),
            Payload::Index => indexes.push(u32_halves(payload).1),
        }
    }
    write_runs(out, &content.kinds);
    write_runs(out, &numbers);
    write_runs(out, &indexes);

    write_count(out, content.texts.joined().len());
    out.extend_from_slice(content.texts.joined().as_bytes());
    write_count(out, content.texts.ends().len());
    write_runs(out, &content.texts.lengths());

    let formula_texts: Vec<u32> = content.formulas.iter().map(|own| own.text).collect();
    write_count(out, formula_texts.len());
    write_runs(out, &formula_texts);
    write_formula_states(out, &content.formulas);
}

/// Saved results and held spills, for the formulas that have any.
fn write_formula_states(out: &mut Vec<u8>, formulas: &[FormulaCell]) {
    let with_state: Vec<_> = (0..)
        .zip(formulas)
        .filter(|(_, own)| own.held_spill.is_some() || own.saved.is_some())
        .collect();

    write_count(out, with_state.len());
    for (index, formula) in with_state {
        write_u32(out, index);
        out.push(u8::from(formula.held_spill.is_some()));
        if let Some(size) = formula.held_spill {
            write_u32(out, size.rows.get());
            write_u32(out, size.columns.get());
        }
        out.push(u8::from(formula.saved.is_some()));
        if let Some(saved) = formula.saved {
            out.push(saved.kind.byte());
            out.extend_from_slice(&saved.payload.to_le_bytes());
        }
    }
}

fn write_runs<T: Entry>(out: &mut Vec<u8>, entries: &[T]) {
    let mut unwritten_from = 0;
    let mut position = 0;
    for equal in entries.chunk_by(PartialEq::eq) {
        if equal.len() >= T::REPEATS_MIN || equal.len() == entries.len() {
            write_entries(out, &entries[unwritten_from..position]);
            write_u32(out, u32_from_usize(equal.len()) << 1);
            T::write(&equal[..1], out);
            unwritten_from = position + equal.len();
        }
        position += equal.len();
    }

    write_entries(out, &entries[unwritten_from..]);
}

fn write_entries<T: Entry>(out: &mut Vec<u8>, entries: &[T]) {
    if !entries.is_empty() {
        write_u32(out, (u32_from_usize(entries.len()) << 1) | RUN_HAS_ENTRIES);
        T::write(entries, out);
    }
}

struct Input<'a> {
    rest: &'a [u8],
}

impl<'a> Input<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], ReadError> {
        let (taken, rest) = self
            .rest
            .split_at_checked(count)
            .ok_or(ReadError::Damaged)?;
        self.rest = rest;

        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ReadError> {
        let (taken, rest) = self
            .rest
            .split_first_chunk::<N>()
            .ok_or(ReadError::Damaged)?;
        self.rest = rest;

        Ok(*taken)
    }

    fn u8(&mut self) -> Result<u8, ReadError> {
        self.array::<1>().map(|[byte]| byte)
    }

    fn u32(&mut self) -> Result<u32, ReadError> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, ReadError> {
        self.array().map(u64::from_le_bytes)
    }

    fn flag(&mut self) -> Result<bool, ReadError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(ReadError::Damaged),
        }
    }

    fn size(&mut self) -> Result<BlockSize, ReadError> {
        let rows = self.u32()?;
        let columns = self.u32()?;

        BlockSize::new(rows, columns).ok_or(ReadError::Damaged)
    }

    fn runs<T: Entry>(&mut self, entry_count: usize) -> Result<Vec<T>, ReadError> {
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(entry_count)
            .ok()
            .ok_or(ReadError::TooLarge)?;

        while entries.len() < entry_count {
            let header = self.u32()?;
            let run_count = usize_from_u32(header >> 1);
            if run_count == 0 || run_count > entry_count - entries.len() {
                return Err(ReadError::Damaged);
            }

            if header & RUN_HAS_ENTRIES == 0 {
                T::append(self.take(T::BYTES)?, &mut entries).ok_or(ReadError::Damaged)?;
                let repeated = entries[entries.len() - 1];
                entries.resize(entries.len() + run_count - 1, repeated);
            } else {
                let byte_count = run_count.checked_mul(T::BYTES).ok_or(ReadError::Damaged)?;
                T::append(self.take(byte_count)?, &mut entries).ok_or(ReadError::Damaged)?;
            }
        }

        Ok(entries)
    }

    /// How many entries a list has that isn't one for each cell. A repeated entry takes a
    /// few bytes, so a false count could ask for any amount of memory.
    fn count(&mut self, count_max: usize) -> Result<usize, ReadError> {
        let count = usize_from_u32(self.u32()?);
        if count > count_max {
            return Err(ReadError::Damaged);
        }

        Ok(count)
    }

    fn content(&mut self, size: BlockSize, cell_count: usize) -> Result<Content, ReadError> {
        let kinds: Vec<BlockKind> = self.runs(cell_count)?;
        let payloads = self.payloads(&kinds)?;

        // Of a cell, or of its formula and its saved result.
        let texts = self.texts(2 * cell_count)?;
        let formula_count = self.count(cell_count)?;
        let formula_texts: Vec<u32> = self.runs(formula_count)?;
        let without_state = |text| FormulaCell {
            text,
            held_spill: None,
            saved: None,
        };
        let mut content = Content {
            kinds,
            payloads,
            texts,
            formulas: formula_texts.into_iter().map(without_state).collect(),
        };
        for _ in 0..self.count(formula_count)? {
            self.formula_state(&mut content.formulas)?;
        }

        if !content
            .formulas
            .iter()
            .all(|own| content.is_valid_formula(own))
        {
            return Err(ReadError::Damaged);
        }
        if let Some(position) = content.first_invalid_cell() {
            return Err(ReadError::InvalidCell(size.offset_of(position)));
        }

        Ok(content)
    }

    fn payloads(&mut self, kinds: &[BlockKind]) -> Result<Vec<u64>, ReadError> {
        let (mut number_count, mut index_count) = (0, 0);
        for &kind in kinds {
            match payload_of(kind) {
                Payload::None => {}
                Payload::Number => number_count += 1,
                Payload::Index => index_count += 1,
            }
        }

        let numbers: Vec<u64> = self.runs(number_count)?;
        let indexes: Vec<u32> = self.runs(index_count)?;
        if number_count == kinds.len() {
            return Ok(numbers);
        }

        let mut payloads = Vec::new();
        #[expect(clippy::map_err_ignore, reason = "it only says that memory is short")]
        payloads
            .try_reserve_exact(kinds.len())
            .map_err(|_| ReadError::TooLarge)?;
        let mut next_number = numbers.into_iter();
        let mut next_index = indexes.into_iter();
        for &kind in kinds {
            payloads.push(match payload_of(kind) {
                Payload::None => 0,
                Payload::Number => next_number.next().ok_or(ReadError::Damaged)?,
                Payload::Index => next_index.next().ok_or(ReadError::Damaged)?.into(),
            });
        }

        Ok(payloads)
    }

    fn texts(&mut self, count_max: usize) -> Result<Texts, ReadError> {
        let byte_count = self.u32()?;
        if byte_count > Texts::BYTES_MAX {
            return Err(ReadError::Damaged);
        }

        #[expect(clippy::map_err_ignore, reason = "where the text breaks helps nobody")]
        let joined = std::str::from_utf8(self.take(usize_from_u32(byte_count))?)
            .map_err(|_| ReadError::Damaged)?;
        let text_count = self.count(count_max)?;
        let lengths = self.runs(text_count)?;

        Texts::from_joined(joined, lengths).ok_or(ReadError::Damaged)
    }

    fn formula_state(&mut self, formulas: &mut [FormulaCell]) -> Result<(), ReadError> {
        let formula = formulas
            .get_mut(usize_from_u32(self.u32()?))
            .ok_or(ReadError::Damaged)?;
        if self.flag()? {
            formula.held_spill = Some(self.size()?);
        }
        if self.flag()? {
            formula.saved = Some(Stored {
                kind: BlockKind::from_byte(self.u8()?).ok_or(ReadError::Damaged)?,
                payload: self.u64()?,
            });
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests;
