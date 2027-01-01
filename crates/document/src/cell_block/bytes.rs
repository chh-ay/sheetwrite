//! The bytes of a block, which servers and browsers keep. In this order: tag, version, rows,
//! columns and which parts follow. Then the content: kinds, numbers, indexes, formulas, the
//! areas of those entered with Ctrl+Shift+Enter, saved results and texts. Then the styles.
//!
//! A list is written in runs, so an entry that repeats is there once. A number has 8 bytes,
//! and what is only an index has 4. Nothing takes memory before its count has a limit, hence
//! the texts behind everything that can name one.

use std::collections::BTreeMap;

use sheetwrite_base::number_conversion::{u32_from_usize, u32_halves, usize_from_u32};
use sheetwrite_base::CellKind;

use super::texts::Texts;
use super::{
    BlockData, BlockKind, BlockSize, CellBlock, Content, FilledResults, FormulaCell, Stored,
};

const TAG: u32 = u32::from_le_bytes(*b"SWCB");
/// Raise it with every new kind, error slot or part, and with every change to the layout or
/// its meaning. Otherwise an older reader calls a good block damaged. Each version that a
/// release has written stays readable. An edit with a block of a higher version has a higher
/// `format`, too.
const VERSION: u32 = 1;

const PARTS_CONTENT: u8 = 1;
const PARTS_STYLES: u8 = 2;
const PARTS_BOTH: u8 = 3;

const NO_RESULT: u8 = 0;
/// Also when the formula fills more cells whose results weren't saved.
const OWN_RESULT: u8 = 1;
const ALL_RESULTS: u8 = 2;

/// The lowest bit of a run's header; without it, one entry follows, which repeats.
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
    const BYTES: usize;
    /// A run that repeats must save more than its entry and two headers, its own and the
    /// next one's.
    const REPEATS_MIN: usize = 2 * RUN_HEADER_BYTES / Self::BYTES + 2;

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
        write_size(&mut out, self.size);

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

    /// A few bytes can describe a huge blank block, hence `cells_max`. Cells that formulas
    /// fill count too, also where they are outside the block.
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
        let count = size.cell_count().ok_or(ReadError::TooLarge)?;
        let filled_max = cells_max.checked_sub(count).ok_or(ReadError::TooLarge)?;
        let cell_count = usize_from_u32(count);
        let data = match input.u8()? {
            PARTS_CONTENT => BlockData::Content(input.content(cell_count, filled_max)?),
            PARTS_STYLES => BlockData::Styles(input.runs(cell_count)?),
            PARTS_BOTH => {
                let content = input.content(cell_count, filled_max)?;
                BlockData::Both(content, input.runs(cell_count)?)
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

fn write_size(out: &mut Vec<u8>, size: BlockSize) {
    write_u32(out, size.rows.get());
    write_u32(out, size.columns.get());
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
    write_cells(out, &content.kinds, &content.payloads);

    let formula_texts: Vec<u32> = content.formulas.iter().map(|own| own.text).collect();
    write_count(out, formula_texts.len());
    write_runs(out, &formula_texts);
    write_array_areas(out, &content.formulas);
    write_results(out, content);

    write_count(out, content.texts.joined().len());
    out.extend_from_slice(content.texts.joined().as_bytes());
    write_count(out, content.texts.ends().len());
    write_runs(out, &content.texts.lengths());
}

fn write_cells(out: &mut Vec<u8>, kinds: &[BlockKind], payloads: &[u64]) {
    write_runs(out, kinds);
    let (number_count, index_count) = payload_counts(kinds);
    if number_count == kinds.len() {
        write_runs(out, payloads);
        return;
    }

    let mut numbers = Vec::with_capacity(number_count);
    let mut indexes = Vec::with_capacity(index_count);
    for (&kind, &payload) in kinds.iter().zip(payloads) {
        match payload_of(kind) {
            Payload::None => {}
            Payload::Number => numbers.push(payload),
            Payload::Index => indexes.push(u32_halves(payload).1),
        }
    }

    write_runs(out, &numbers);
    write_runs(out, &indexes);
}

/// How many of the cells have a number, and how many an index.
fn payload_counts(kinds: &[BlockKind]) -> (usize, usize) {
    let (mut number_count, mut index_count) = (0, 0);
    for &kind in kinds {
        match payload_of(kind) {
            Payload::None => {}
            Payload::Number => number_count += 1,
            Payload::Index => index_count += 1,
        }
    }
    (number_count, index_count)
}

fn write_array_areas(out: &mut Vec<u8>, formulas: &[FormulaCell]) {
    let (mut indexes, mut rows, mut columns) = (Vec::new(), Vec::new(), Vec::new());
    for (index, formula) in (0_u32..).zip(formulas) {
        if let Some(area) = formula.array_area {
            indexes.push(index);
            rows.push(area.rows.get());
            columns.push(area.columns.get());
        }
    }

    write_count(out, indexes.len());
    write_runs(out, &indexes);
    write_runs(out, &rows);
    write_runs(out, &columns);
}

/// Saved results and held spills, for the formulas that have any.
fn write_results(out: &mut Vec<u8>, content: &Content) {
    let with_any: Vec<_> = (0_u32..)
        .zip(&content.formulas)
        .filter(|(_, own)| own.held_spill.is_some() || own.saved.is_some())
        .collect();

    write_count(out, with_any.len());
    for (index, formula) in with_any {
        write_u32(out, index);
        out.push(u8::from(formula.held_spill.is_some()));
        if let Some(size) = formula.held_spill {
            write_size(out, size);
        }

        if let Some(filled) = content.filled.get(&index) {
            out.push(ALL_RESULTS);
            write_cells(out, &filled.kinds, &filled.payloads);
        } else if let Some(saved) = formula.saved {
            out.push(OWN_RESULT);
            write_cells(out, &[saved.kind], &[saved.payload]);
        } else {
            out.push(NO_RESULT);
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
        let mut entries = with_room(entry_count)?;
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

    /// No text is looked up before all of them are read, at the end.
    fn content(&mut self, cell_count: usize, filled_max: u32) -> Result<Content, ReadError> {
        let FilledResults { kinds, payloads } = self.cells(cell_count)?;
        let formula_count = self.count(cell_count)?;
        let formula_texts: Vec<u32> = self.runs(formula_count)?;
        let only_text = |text| FormulaCell {
            text,
            array_area: None,
            held_spill: None,
            saved: None,
        };
        let mut content = Content {
            kinds,
            payloads,
            texts: Texts::default(),
            formulas: formula_texts.into_iter().map(only_text).collect(),
            filled: BTreeMap::new(),
        };
        self.array_areas(&mut content.formulas)?;
        self.results(&mut content, filled_max)?;
        content.texts = self.texts(named_texts_max(&content))?;

        if can_hold(&content) {
            Ok(content)
        } else {
            Err(ReadError::Damaged)
        }
    }

    fn cells(&mut self, cell_count: usize) -> Result<FilledResults, ReadError> {
        let kinds: Vec<BlockKind> = self.runs(cell_count)?;
        let (number_count, index_count) = payload_counts(&kinds);
        let numbers: Vec<u64> = self.runs(number_count)?;
        let indexes: Vec<u32> = self.runs(index_count)?;
        if number_count == cell_count {
            return Ok(FilledResults {
                kinds,
                payloads: numbers,
            });
        }

        let mut payloads = with_room(cell_count)?;
        let mut next_number = numbers.into_iter();
        let mut next_index = indexes.into_iter();
        for &kind in &kinds {
            payloads.push(match payload_of(kind) {
                Payload::None => 0,
                Payload::Number => next_number.next().ok_or(ReadError::Damaged)?,
                Payload::Index => next_index.next().ok_or(ReadError::Damaged)?.into(),
            });
        }

        Ok(FilledResults { kinds, payloads })
    }

    fn array_areas(&mut self, formulas: &mut [FormulaCell]) -> Result<(), ReadError> {
        let count = self.count(formulas.len())?;
        let indexes: Vec<u32> = self.runs(count)?;
        let rows: Vec<u32> = self.runs(count)?;
        let columns: Vec<u32> = self.runs(count)?;
        if !indexes.is_sorted_by(|one, next| one < next) {
            return Err(ReadError::Damaged);
        }

        for (index, (rows, columns)) in indexes.into_iter().zip(rows.into_iter().zip(columns)) {
            let formula = formulas.get_mut(usize_from_u32(index));
            let area = BlockSize::new(rows, columns).ok_or(ReadError::Damaged)?;
            formula.ok_or(ReadError::Damaged)?.array_area = Some(area);
        }
        Ok(())
    }

    fn results(&mut self, content: &mut Content, filled_max: u32) -> Result<(), ReadError> {
        let mut filled_left = filled_max;
        let mut index_min = 0;
        for _ in 0..self.count(content.formulas.len())? {
            let index = self.u32()?;
            if index < index_min {
                return Err(ReadError::Damaged);
            }
            self.results_of(index, content, &mut filled_left)?;
            index_min = index + 1;
        }
        Ok(())
    }

    fn results_of(
        &mut self,
        index: u32,
        content: &mut Content,
        filled_left: &mut u32,
    ) -> Result<(), ReadError> {
        let formula = content
            .formulas
            .get_mut(usize_from_u32(index))
            .ok_or(ReadError::Damaged)?;
        if self.flag()? {
            formula.held_spill = Some(self.size()?);
        }
        if formula.held_spill.is_some() && formula.array_area.is_some() {
            return Err(ReadError::Damaged);
        }

        match self.u8()? {
            NO_RESULT => {}
            OWN_RESULT => formula.saved = self.cells(1)?.iter().next(),
            ALL_RESULTS => {
                let count = formula.filled_count().ok_or(ReadError::Damaged)?;
                *filled_left = filled_left.checked_sub(count).ok_or(ReadError::TooLarge)?;
                let filled = self.cells(usize_from_u32(count))?;
                formula.saved = filled.iter().next();
                content.filled.insert(index, filled);
            }
            _ => return Err(ReadError::Damaged),
        }
        Ok(())
    }

    fn texts(&mut self, count_max: usize) -> Result<Texts, ReadError> {
        let byte_count = self.u32()?;
        if byte_count > Texts::BYTES_MAX {
            return Err(ReadError::Damaged);
        }

        let joined = std::str::from_utf8(self.take(usize_from_u32(byte_count))?)
            .map_err(|_| ReadError::Damaged)?;
        let text_count = self.count(count_max)?;
        let lengths = self.runs(text_count)?;

        Texts::from_joined(joined, lengths).ok_or(ReadError::Damaged)
    }
}

fn with_room<T>(count: usize) -> Result<Vec<T>, ReadError> {
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(count)
        .map_err(|_| ReadError::TooLarge)?;
    Ok(entries)
}

/// Whether cells can hold everything in it.
fn can_hold(content: &Content) -> bool {
    let mut formulas = content.formulas.iter();
    let mut filled = content.filled.values().flat_map(FilledResults::iter);
    formulas.all(|own| content.is_valid_formula(own))
        && filled.all(|result| content.is_result(result))
        && content.can_decode_every_cell()
        && content.has_one_cell_for_each_formula()
}

/// Each text belongs to a cell, a formula or a saved result.
fn named_texts_max(content: &Content) -> usize {
    let is_text = |kind: &&BlockKind| **kind == BlockKind::Loaded(CellKind::String);
    let own_results = content.formulas.iter().filter_map(|own| own.saved);
    let own_kinds: Vec<BlockKind> = own_results.map(|saved: Stored| saved.kind).collect();
    let filled = content.filled.values().flat_map(|own| &own.kinds);

    let in_cells = content.kinds.iter().filter(is_text).count();
    let in_results = own_kinds.iter().chain(filled).filter(is_text).count();
    in_cells + content.formulas.len() + in_results
}

#[cfg(test)]
mod tests;
