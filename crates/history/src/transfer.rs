//! Reader for the bytes of `RangeSnapshot.exportMemoryState` from the document
//! engine. The layout is the engine's range transfer format: a tag, the block
//! size, run-length coded columns of source kinds, payloads and style IDs, a
//! block-local string table and the formula entries of the block.
//!
//! The reader decodes into buffers that the caller reuses, so a scan of many
//! windows allocates only when a window is larger than any before it.

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::CellError;

const RANGE_TAG: u32 = 0x3348_4d53;

/// High word of a payload that holds a block-local string ID.
const STRING_TAG_HIGH: u64 = 0xFFFC_0000;

/// Error slot of a formula entry without a source error.
const NO_ERROR: u32 = u32::MAX;

/// The rows and columns, as two `u32`s, that an array formula fills.
const AREA_BYTES: usize = 8;

/// A `[start, end)` byte range in a block's `text`.
pub(crate) type TextRange = (u32, u32);

/// One decoded block. Cells are column-major: cell `(row, column)` is at
/// `column * rows + row`, as the engine captures them.
#[derive(Debug, Default)]
pub(crate) struct Block {
    pub rows: usize,
    pub columns: usize,
    pub kinds: Vec<u8>,
    pub payloads: Vec<u64>,
    pub styles: Vec<u32>,
    /// UTF-8 bytes of the block's strings and formula sources, back to back.
    pub text: Vec<u8>,
    /// `[start, end)` byte ranges in `text`, one per block-local string ID.
    pub strings: Vec<TextRange>,
    /// Formula source per cell index, and an array formula's area behind it,
    /// as a `[start, end)` range in `text`;
    /// `(0, 0)` for cells without a formula entry.
    pub formulas: Vec<TextRange>,
}

impl Block {
    /// Text of a string payload, or `None` when the payload is not a string or
    /// its string ID is outside the table.
    pub(crate) fn string(&self, payload: u64) -> Option<&[u8]> {
        if payload >> 32 != STRING_TAG_HIGH {
            return None;
        }

        let id = u32::try_from(payload & u64::from(u32::MAX)).ok()?;
        let (start, end) = *self.strings.get(usize_from_u32(id))?;

        Some(&self.text[usize_from_u32(start)..usize_from_u32(end)])
    }

    /// Whether rows `row..row + rows` and columns `column..column + columns` lie inside
    /// the block.
    pub(crate) fn holds(&self, row: u32, column: u32, rows: u32, columns: u32) -> bool {
        let inside = |start: u32, count: u32, size: usize| {
            start
                .checked_add(count)
                .is_some_and(|end| usize_from_u32(end) <= size)
        };

        inside(row, rows, self.rows) && inside(column, columns, self.columns)
    }

    /// Formula source of a cell, with an array formula's area behind it; empty
    /// when the cell has no formula entry.
    pub(crate) fn formula(&self, cell: usize) -> &[u8] {
        let (start, end) = self.formulas[cell];

        &self.text[usize_from_u32(start)..usize_from_u32(end)]
    }
}

/// A transfer that does not match the engine's range layout.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct InvalidTransfer;

/// A length or offset that does not fit the `u32` of a text range.
impl From<std::num::TryFromIntError> for InvalidTransfer {
    fn from(_overflow: std::num::TryFromIntError) -> Self {
        Self
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], InvalidTransfer> {
        let end = self.at.checked_add(count).ok_or(InvalidTransfer)?;
        let slice = self.bytes.get(self.at..end).ok_or(InvalidTransfer)?;
        self.at = end;

        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, InvalidTransfer> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, InvalidTransfer> {
        let bytes = self.take(4)?;

        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn count(&mut self) -> Result<usize, InvalidTransfer> {
        let count = usize_from_u32(self.u32()?);
        if count > self.bytes.len() - self.at {
            return Err(InvalidTransfer);
        }

        Ok(count)
    }

    /// Decode one run-length coded byte array and append it to `out`. The
    /// array starts with its length. Each run is a `u32`: the high 31 bits
    /// hold the byte count. When the low bit is set, the bytes follow; when it
    /// is clear, the run is zero bytes, which are not stored.
    fn runs(&mut self, out: &mut Vec<u8>) -> Result<(), InvalidTransfer> {
        let length = usize_from_u32(self.u32()?);
        let start = out.len();
        out.resize(start.checked_add(length).ok_or(InvalidTransfer)?, 0);

        let mut offset = 0;
        while offset < length {
            let run = self.u32()?;
            let count = usize_from_u32(run >> 1);
            if count == 0 || count > length - offset {
                return Err(InvalidTransfer);
            }

            if run & 1 != 0 {
                let bytes = self.take(count)?;
                out[start + offset..start + offset + count].copy_from_slice(bytes);
            }

            offset += count;
        }

        Ok(())
    }

    /// Append one UTF-8 text to `text` and return its byte range.
    fn text(&mut self, text: &mut Vec<u8>) -> Result<TextRange, InvalidTransfer> {
        let first = text.len();
        self.runs(text)?;

        if std::str::from_utf8(&text[first..]).is_err() {
            return Err(InvalidTransfer);
        }

        Ok((u32::try_from(first)?, u32::try_from(text.len())?))
    }

    fn skip_words(&mut self, count: usize) -> Result<(), InvalidTransfer> {
        self.take(count.checked_mul(4).ok_or(InvalidTransfer)?)?;

        Ok(())
    }
}

/// Decode `bytes` into `block`, reusing its buffers.
pub(crate) fn read_block(bytes: &[u8], block: &mut Block) -> Result<(), InvalidTransfer> {
    let mut input = Reader { bytes, at: 0 };
    if input.u32()? != RANGE_TAG {
        return Err(InvalidTransfer);
    }

    block.rows = usize_from_u32(input.u32()?);
    block.columns = usize_from_u32(input.u32()?);
    let cells = block
        .rows
        .checked_mul(block.columns)
        .ok_or(InvalidTransfer)?;

    block.kinds.clear();
    input.runs(&mut block.kinds)?;

    block.payloads.clear();
    block.styles.clear();
    block.text.clear();

    // The `text` buffer is scratch for both word arrays. It is cleared and put
    // back before the strings are read into it.
    let mut words = std::mem::take(&mut block.text);
    input.runs(&mut words)?;
    block.payloads.extend(
        words
            .as_chunks::<8>()
            .0
            .iter()
            .map(|chunk| u64::from_le_bytes(*chunk)),
    );
    let payload_bytes = words.len();

    words.clear();
    input.runs(&mut words)?;
    block.styles.extend(
        words
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| u32::from_le_bytes(*chunk)),
    );
    let style_bytes = words.len();

    words.clear();
    block.text = words;

    if block.kinds.len() != cells || payload_bytes != cells * 8 || style_bytes != cells * 4 {
        return Err(InvalidTransfer);
    }

    block.strings.clear();
    for _ in 0..input.count()? {
        let range = input.text(&mut block.text)?;
        block.strings.push(range);
    }

    // Skip the string table epoch: the diff does not use it.
    input.u32()?;

    block.formulas.clear();
    block.formulas.resize(cells, (0, 0));

    for _ in 0..input.count()? {
        let row = usize_from_u32(input.u32()?);
        let column = usize_from_u32(input.u32()?);
        if row >= block.rows || column >= block.columns {
            return Err(InvalidTransfer);
        }

        let (start, _) = input.text(&mut block.text)?;
        // The rows and columns that an array formula fills belong to what is compared.
        if input.u8()? != 0 {
            block.text.extend_from_slice(input.take(AREA_BYTES)?);
        }
        block.formulas[column * block.rows + row] = (start, u32::try_from(block.text.len())?);

        skip_formula_tail(&mut input)?;
    }

    if input.at != bytes.len() {
        return Err(InvalidTransfer);
    }

    Ok(())
}

/// Skip the fields after a formula source: compile state and read set. The
/// diff compares sources only.
fn skip_formula_tail(input: &mut Reader<'_>) -> Result<(), InvalidTransfer> {
    // Compiled flag, error slot, volatile, spill references and array flags.
    input.u8()?;
    let error = input.u32()?;
    if error != NO_ERROR && CellError::from_stored(u64::from(error)).is_none() {
        return Err(InvalidTransfer);
    }
    input.take(3)?;

    let cells = input.count()?;
    input.skip_words(cells.checked_mul(3).ok_or(InvalidTransfer)?)?;

    let ranges = input.count()?;
    input.skip_words(ranges.checked_mul(5).ok_or(InvalidTransfer)?)?;

    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sheetwrite_base::number_conversion::u32_from_usize;
    use sheetwrite_base::{KIND_EMPTY, KIND_FORMULA, KIND_STRING};

    /// Writer for the engine layout, used to build test blocks.
    #[derive(Default)]
    pub(crate) struct Writer(pub(crate) Vec<u8>);

    impl Writer {
        pub(crate) fn u32(&mut self, value: u32) {
            self.0.extend_from_slice(&value.to_le_bytes());
        }

        pub(crate) fn runs(&mut self, value: &[u8]) {
            self.u32(u32_from_usize(value.len()));
            if !value.is_empty() {
                self.u32(u32_from_usize(value.len()) << 1 | 1);
                self.0.extend_from_slice(value);
            }
        }
    }

    /// One test cell: its kind and value. `block_bytes` takes styles separately.
    #[derive(Clone)]
    pub(crate) enum Cell {
        Empty,
        Number(f64),
        Text(&'static str),
        Formula(&'static str),
        /// An array formula and the rows and columns it fills.
        ArrayFormula(&'static str, u32, u32),
    }

    /// Engine bytes of a block given row-major `cells` and `styles`.
    pub(crate) fn block_bytes(
        rows: usize,
        columns: usize,
        cells: &[Cell],
        styles: &[u32],
    ) -> Vec<u8> {
        let mut kinds = vec![0u8; rows * columns];
        let mut payloads = vec![0u64; rows * columns];
        let mut style_ids = vec![0u32; rows * columns];
        let mut strings: Vec<&str> = Vec::new();

        // `cells` and `styles` are row-major; the engine's columns are column-major.
        let cell_count = rows * columns;
        for (input, cell) in cells.iter().enumerate().take(cell_count) {
            let at = (input % columns) * rows + input.div_euclid(columns);
            style_ids[at] = styles.get(input).copied().unwrap_or_default();
            (kinds[at], payloads[at]) = match *cell {
                Cell::Empty => (0, 0),
                Cell::Number(value) => (1, value.to_bits()),
                Cell::Text(text) => (KIND_STRING, text_payload(&mut strings, text)),
                Cell::Formula(_) | Cell::ArrayFormula(..) => (KIND_FORMULA, 0),
            };
        }
        let formulas: Vec<_> = cells
            .iter()
            .take(cell_count)
            .enumerate()
            .filter_map(|(input, cell)| {
                let (source, area) = match *cell {
                    Cell::Formula(source) => (source, None),
                    Cell::ArrayFormula(source, rows, columns) => (source, Some((rows, columns))),
                    Cell::Empty | Cell::Number(_) | Cell::Text(_) => return None,
                };

                Some((
                    u32_from_usize(input.div_euclid(columns)),
                    u32_from_usize(input % columns),
                    source,
                    area,
                ))
            })
            .collect();

        let mut out = Writer::default();
        out.u32(RANGE_TAG);
        out.u32(u32_from_usize(rows));
        out.u32(u32_from_usize(columns));
        out.runs(&kinds);
        out.runs(
            &payloads
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        out.runs(
            &style_ids
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        out.u32(u32_from_usize(strings.len()));
        for text in &strings {
            out.runs(text.as_bytes());
        }
        out.u32(7);
        out.u32(u32_from_usize(formulas.len()));
        for (row, column, source, area) in formulas {
            out.u32(row);
            out.u32(column);
            out.runs(source.as_bytes());
            out.0.push(u8::from(area.is_some()));
            if let Some((rows, columns)) = area {
                out.u32(rows);
                out.u32(columns);
            }
            out.0.push(1);
            out.u32(NO_ERROR);
            out.0.extend_from_slice(&[0, 0, 0]);
            out.u32(1);
            out.0.extend_from_slice(&[0; 12]);
            out.u32(0);
        }

        out.0
    }

    /// The payload of `text`: its id in `strings`, which it joins when new.
    fn text_payload(strings: &mut Vec<&'static str>, text: &'static str) -> u64 {
        let id = strings
            .iter()
            .position(|known| *known == text)
            .unwrap_or_else(|| {
                strings.push(text);
                strings.len() - 1
            });
        STRING_TAG_HIGH << 32 | u64::from(u32_from_usize(id))
    }

    #[test]
    fn reads_values_strings_styles_and_formula_sources() {
        let bytes = block_bytes(
            2,
            2,
            &[
                Cell::Number(1.5),
                Cell::Text("north"),
                Cell::Formula("=A1*2"),
                Cell::Empty,
            ],
            &[0, 3, 0, 0],
        );

        let mut block = Block::default();
        read_block(&bytes, &mut block).unwrap();

        assert_eq!((block.rows, block.columns), (2, 2));
        assert_eq!(block.kinds, vec![1, KIND_FORMULA, KIND_STRING, KIND_EMPTY]);
        assert_eq!(f64::from_bits(block.payloads[0]), 1.5);
        assert_eq!(block.string(block.payloads[2]), Some(&b"north"[..]));
        assert_eq!(block.styles[2], 3);
        assert_eq!(block.formula(1), b"=A1*2");
        assert_eq!(block.formula(0), b"");
    }

    #[test]
    fn rejects_a_truncated_or_mislabelled_transfer() {
        let bytes = block_bytes(1, 1, &[Cell::Number(2.0)], &[]);
        let mut block = Block::default();

        assert_eq!(
            read_block(&bytes[..bytes.len() - 1], &mut block),
            Err(InvalidTransfer)
        );

        let mut wrong = bytes.clone();
        wrong[0] ^= 1;
        assert_eq!(read_block(&wrong, &mut block), Err(InvalidTransfer));
    }
}
