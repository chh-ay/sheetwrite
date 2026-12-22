//! The layout: tag, version, size, then each part the block holds. A list with
//! one entry per cell is written in runs, so blank stretches cost 4 bytes.

use sheetwrite_base::number_conversion::{div_floor, u32_from_usize, usize_from_u32};

use super::texts::Texts;
use super::{BlockData, BlockKind, BlockSize, CellBlock, Content, FormulaCell, Stored};

const TAG: u32 = u32::from_le_bytes(*b"SWCB");
/// Raise it with every change to the layout or its meaning.
const VERSION: u32 = 1;

const PARTS_CONTENT: u8 = 1;
const PARTS_STYLES: u8 = 2;
const PARTS_BOTH: u8 = 3;

/// The lowest bit of a run's header; without it, the run is all zeros.
const RUN_HAS_ENTRIES: u32 = 1;
const RUN_HEADER_BYTES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    OtherFormat,
    OtherVersion(u32),
    Damaged,
    TooLarge,
}

trait Entry: Copy + PartialEq {
    const ZERO: Self;
    const BYTES: usize;
    /// A run of zeros must save more than two headers, its own and the next's.
    const ZEROS_MIN: usize = div_floor(2 * RUN_HEADER_BYTES, Self::BYTES) + 1;

    fn write(entries: &[Self], out: &mut Vec<u8>);
    /// `None` for bytes that are no entry.
    fn append(bytes: &[u8], entries: &mut Vec<Self>) -> Option<()>;
}

impl Entry for BlockKind {
    const ZERO: Self = Self::BLANK;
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
    const ZERO: Self = 0;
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
    const ZERO: Self = 0;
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
            PARTS_CONTENT => BlockData::Content(input.content(cell_count)?),
            PARTS_STYLES => BlockData::Styles(input.runs(cell_count)?),
            PARTS_BOTH => BlockData::Both(input.content(cell_count)?, input.runs(cell_count)?),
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

fn write_content(out: &mut Vec<u8>, content: &Content) {
    write_runs(out, &content.kinds);
    write_runs(out, &content.payloads);

    write_count(out, content.texts.joined().len());
    out.extend_from_slice(content.texts.joined().as_bytes());
    write_count(out, content.texts.ends().len());
    u32::write(content.texts.ends(), out);

    write_count(out, content.formulas.len());
    for formula in &content.formulas {
        write_formula(out, formula);
    }
}

fn write_formula(out: &mut Vec<u8>, formula: &FormulaCell) {
    write_u32(out, formula.text);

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

fn write_runs<T: Entry>(out: &mut Vec<u8>, entries: &[T]) {
    let mut rest = entries;
    while !rest.is_empty() {
        let zero_count = rest.iter().take_while(|&&entry| entry == T::ZERO).count();
        let is_zero_run = zero_count >= T::ZEROS_MIN || zero_count == rest.len();
        let run_count = if is_zero_run {
            zero_count
        } else {
            count_before_long_zero_run(rest)
        };

        let (run, following) = rest.split_at(run_count);
        let header = u32_from_usize(run_count) << 1;
        if is_zero_run {
            write_u32(out, header);
        } else {
            write_u32(out, header | RUN_HAS_ENTRIES);
            T::write(run, out);
        }
        rest = following;
    }
}

fn count_before_long_zero_run<T: Entry>(entries: &[T]) -> usize {
    let mut zero_count = 0;
    for (position, &entry) in entries.iter().enumerate() {
        zero_count = if entry == T::ZERO { zero_count + 1 } else { 0 };
        if zero_count == T::ZEROS_MIN {
            return position + 1 - zero_count;
        }
    }

    entries.len()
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
                entries.resize(entries.len() + run_count, T::ZERO);
            } else {
                let byte_count = run_count.checked_mul(T::BYTES).ok_or(ReadError::Damaged)?;
                T::append(self.take(byte_count)?, &mut entries).ok_or(ReadError::Damaged)?;
            }
        }

        Ok(entries)
    }

    fn texts(&mut self) -> Result<Texts, ReadError> {
        let byte_count = self.u32()?;
        if byte_count > Texts::BYTES_MAX {
            return Err(ReadError::Damaged);
        }
        let joined = std::str::from_utf8(self.take(usize_from_u32(byte_count))?)
            .ok()
            .ok_or(ReadError::Damaged)?;

        let end_bytes = usize_from_u32(self.u32()?)
            .checked_mul(u32::BYTES)
            .ok_or(ReadError::Damaged)?;
        let mut ends = Vec::new();
        u32::append(self.take(end_bytes)?, &mut ends).ok_or(ReadError::Damaged)?;
        Texts::from_joined(joined, ends).ok_or(ReadError::Damaged)
    }

    fn content(&mut self, cell_count: usize) -> Result<Content, ReadError> {
        let mut content = Content {
            kinds: self.runs(cell_count)?,
            payloads: self.runs(cell_count)?,
            texts: self.texts()?,
            formulas: Vec::new(),
        };

        // The list grows as formulas are read, so a false count reserves nothing.
        for _ in 0..self.u32()? {
            let formula = self.formula()?;
            if !content.is_valid_formula(&formula) {
                return Err(ReadError::Damaged);
            }
            content.formulas.push(formula);
        }

        let mut cells = content.kinds.iter().zip(&content.payloads);
        if cells.all(|(&kind, &payload)| content.decode(Stored { kind, payload }).is_some()) {
            Ok(content)
        } else {
            Err(ReadError::Damaged)
        }
    }

    fn formula(&mut self) -> Result<FormulaCell, ReadError> {
        Ok(FormulaCell {
            text: self.u32()?,
            held_spill: if self.flag()? {
                Some(self.size()?)
            } else {
                None
            },
            saved: if self.flag()? {
                Some(Stored {
                    kind: BlockKind::from_byte(self.u8()?).ok_or(ReadError::Damaged)?,
                    payload: self.u64()?,
                })
            } else {
                None
            },
        })
    }
}

#[cfg(test)]
mod tests;
