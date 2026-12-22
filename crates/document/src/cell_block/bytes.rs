//! The layout: tag, version, size, then each part the block holds. A list with
//! one entry per cell is written in runs, so blank stretches cost 4 bytes.

use sheetwrite_base::cell_kind::KIND_EMPTY;
use sheetwrite_base::number_conversion::{div_floor, u32_from_usize, usize_from_u32};

use super::texts::Texts;
use super::{BlockParts, BlockSize, CellBlock, Content, FormulaCell, Shape, Stored};

const TAG: u32 = u32::from_le_bytes(*b"SWCB");
/// Raise it with every change to the layout or its meaning.
const VERSION: u32 = 1;

const PARTS_CONTENT: u8 = 1;
const PARTS_STYLES: u8 = 2;
const PARTS_BOTH: u8 = 3;

/// The lowest bit of a run's header; without it, the run is all zeros.
const RUN_HAS_ENTRIES: u32 = 1;
const RUN_HEADER_BYTES: usize = 4;
const CHECKED_TOGETHER: usize = 64;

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
    fn append(bytes: &[u8], entries: &mut Vec<Self>);
}

impl Entry for u8 {
    const ZERO: Self = 0;
    const BYTES: usize = 1;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend_from_slice(entries);
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) {
        entries.extend_from_slice(bytes);
    }
}

impl Entry for u32 {
    const ZERO: Self = 0;
    const BYTES: usize = 4;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend(entries.iter().flat_map(|entry| entry.to_le_bytes()));
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) {
        let words = bytes.as_chunks::<4>().0;
        entries.extend(words.iter().map(|word| Self::from_le_bytes(*word)));
    }
}

impl Entry for u64 {
    const ZERO: Self = 0;
    const BYTES: usize = 8;

    fn write(entries: &[Self], out: &mut Vec<u8>) {
        out.extend(entries.iter().flat_map(|entry| entry.to_le_bytes()));
    }

    fn append(bytes: &[u8], entries: &mut Vec<Self>) {
        let words = bytes.as_chunks::<8>().0;
        entries.extend(words.iter().map(|word| Self::from_le_bytes(*word)));
    }
}

impl CellBlock {
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let (Some(size), Some(parts)) = (self.size(), self.parts()) else {
            return out;
        };

        write_u32(&mut out, TAG);
        write_u32(&mut out, VERSION);
        write_u32(&mut out, size.rows.get());
        write_u32(&mut out, size.columns.get());
        out.push(match parts {
            BlockParts::Content => PARTS_CONTENT,
            BlockParts::Styles => PARTS_STYLES,
            BlockParts::ContentAndStyles => PARTS_BOTH,
        });

        if parts.has_content() {
            write_content(&mut out, self.content());
        }
        if parts.has_styles() {
            write_runs(&mut out, self.styles());
        }

        out
    }

    /// Reuses the block's buffers. After an error the block is empty.
    ///
    /// A few bytes can describe a huge blank block, hence `cells_max`.
    pub fn read_into(&mut self, bytes: &[u8], cells_max: u32) -> Result<(), ReadError> {
        let (content, styles) = self.clear_for_reading();
        match read_parts(bytes, cells_max, content, styles) {
            Ok(shape) => {
                self.set_shape(shape);
                Ok(())
            }
            Err(error) => {
                self.clear_for_reading();
                Err(error)
            }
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
        out.push(saved.kind);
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

    fn runs<T: Entry>(
        &mut self,
        entry_count: usize,
        entries: &mut Vec<T>,
    ) -> Result<(), ReadError> {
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
                T::append(self.take(byte_count)?, entries);
            }
        }

        Ok(())
    }

    fn texts(&mut self, texts: &mut Texts) -> Result<(), ReadError> {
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
        let ends = self.take(end_bytes)?.as_chunks::<4>().0;
        if !texts.replace_if_valid(joined, ends.iter().map(|end| u32::from_le_bytes(*end))) {
            return Err(ReadError::Damaged);
        }

        Ok(())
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
                    kind: self.u8()?,
                    payload: self.u64()?,
                })
            } else {
                None
            },
        })
    }
}

fn read_parts(
    bytes: &[u8],
    cells_max: u32,
    content: &mut Content,
    styles: &mut Vec<u32>,
) -> Result<Shape, ReadError> {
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
        .ok_or(ReadError::TooLarge)?;
    let parts = match input.u8()? {
        PARTS_CONTENT => BlockParts::Content,
        PARTS_STYLES => BlockParts::Styles,
        PARTS_BOTH => BlockParts::ContentAndStyles,
        _ => return Err(ReadError::Damaged),
    };

    if parts.has_content() {
        read_content(&mut input, usize_from_u32(cell_count), content)?;
    }
    if parts.has_styles() {
        input.runs(usize_from_u32(cell_count), styles)?;
    }
    if !input.rest.is_empty() {
        return Err(ReadError::Damaged);
    }

    Ok(Shape { size, parts })
}

fn read_content(
    input: &mut Input<'_>,
    cell_count: usize,
    content: &mut Content,
) -> Result<(), ReadError> {
    input.runs(cell_count, &mut content.kinds)?;
    input.runs(cell_count, &mut content.payloads)?;
    input.texts(&mut content.texts)?;

    // The list grows as formulas are read, so a false count reserves nothing.
    for _ in 0..input.u32()? {
        let formula = input.formula()?;
        let is_valid = content.texts.contains(u64::from(formula.text))
            && formula
                .saved
                .is_none_or(|saved| content.is_valid_value(saved));
        if !is_valid {
            return Err(ReadError::Damaged);
        }
        content.formulas.push(formula);
    }

    let mut chunks = content
        .kinds
        .chunks(CHECKED_TOGETHER)
        .zip(content.payloads.chunks(CHECKED_TOGETHER));
    if chunks.all(|(kinds, payloads)| are_valid_cells(content, kinds, payloads)) {
        Ok(())
    } else {
        Err(ReadError::Damaged)
    }
}

/// Most cells of most blocks are blank, so those are checked together.
fn are_valid_cells(content: &Content, kinds: &[u8], payloads: &[u64]) -> bool {
    let bits = payloads.iter().fold(0, |bits, payload| bits | payload);
    let is_blank = bits == 0 && kinds.iter().all(|&kind| kind == KIND_EMPTY);

    is_blank
        || kinds
            .iter()
            .zip(payloads)
            .all(|(&kind, &payload)| content.is_valid(Stored { kind, payload }))
}

#[cfg(test)]
mod tests;
