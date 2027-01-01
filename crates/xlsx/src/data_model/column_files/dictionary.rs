//! The distinct values of a column ([MS-XLDM] 2.3.2).

use std::rc::Rc;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_document::PackedValues;

use super::{HANDLE_BYTES, LONGS, NO_HASH_TABLE, PAGE_BEGIN, PAGE_END, REALS, TEXTS};
use crate::data_model::{text_from_utf16, Budget};
use crate::error::{ModelFault, Result};
use crate::fields::Fields;

/// Four numbers about a hash table that Excel never stores.
const HASH_TABLE_BYTES: usize = 16;

/// All characters of the page have the same upper byte.
const ONE_CHARACTER_SET: u32 = 0x000A_BA91;

const SYMBOL_COUNT: usize = 256;
/// A code has 1 to 15 bits.
const CODE_BITS_END: usize = 16;

/// So many `units` of a whole number are one.
pub(in crate::data_model) fn read_dictionary(
    file: &[u8],
    units: u32,
    budget: &mut Budget,
) -> Result<PackedValues> {
    let mut fields = Fields(file);
    let kind = fields.i32()?;
    fields.take(HASH_TABLE_BYTES)?;
    if fields.i64()? != NO_HASH_TABLE {
        return Err(ModelFault::Dictionary.into());
    }

    if kind == TEXTS {
        return read_texts(&mut fields, budget).map(|texts| PackedValues::Texts(texts.into()));
    }

    let count = fields.size()?;
    let size = fields.i32()?;
    budget.take(count, size_of::<i64>())?;
    match (kind, size) {
        (LONGS, 4) => read_all(count, || fields.i32().map(i64::from))
            .map(|numbers| PackedValues::Longs { numbers, units }),
        (LONGS, 8) => {
            read_all(count, || fields.i64()).map(|numbers| PackedValues::Longs { numbers, units })
        }
        (REALS, 8) => read_all(count, || {
            let number = f64::from_bits(fields.i64()?.cast_unsigned());
            let is_number = number.is_finite();
            is_number
                .then_some(number)
                .ok_or_else(|| ModelFault::Dictionary.into())
        })
        .map(PackedValues::Numbers),
        _ => Err(ModelFault::Dictionary.into()),
    }
}

fn read_all<T>(count: usize, mut read: impl FnMut() -> Result<T>) -> Result<Box<[T]>> {
    let mut values = Vec::new();
    values.try_reserve_exact(count)?;
    for _ in 0..count {
        values.push(read()?);
    }
    Ok(values.into())
}

/// Pages of texts, then a handle for each text with its place and page.
fn read_texts(fields: &mut Fields<'_>, budget: &mut Budget) -> Result<Vec<Rc<str>>> {
    let _count = fields.i64()?;
    let _is_compressed = fields.u8()?;
    let _longest = fields.i64()?;
    let page_count = fields.size()?;
    let mut pages = Vec::new();
    for _ in 0..page_count {
        pages.push(Page::read(fields)?);
    }

    let count = fields.size()?;
    if fields.i32()? != HANDLE_BYTES {
        return Err(ModelFault::Dictionary.into());
    }
    budget.take(count, size_of::<Rc<str>>())?;
    let mut handles = Vec::new();
    handles.try_reserve_exact(count)?;
    for _ in 0..count {
        let handle = Handle {
            offset: fields.u32()?,
            page: usize_from_u32(fields.u32()?),
        };
        if let Some(Page::Coded(page)) = pages.get_mut(handle.page) {
            page.starts.push(handle.offset);
        }
        handles.push(handle);
    }

    for page in &mut pages {
        if let Page::Coded(coded) = page {
            coded.starts.sort_unstable();
            coded.starts.dedup();
            coded.texts.resize(coded.starts.len(), None);
        }
    }

    let mut texts = Vec::new();
    texts.try_reserve_exact(count)?;
    for handle in handles {
        let page = pages.get_mut(handle.page).ok_or(ModelFault::Dictionary)?;
        texts.push(page.text(handle.offset, budget)?);
    }

    Ok(texts)
}

struct Handle {
    offset: u32,
    page: usize,
}

enum Page<'a> {
    Plain(PlainPage<'a>),
    Coded(Box<CodedPage<'a>>),
}

/// UTF-16 texts one after the other, each with a zero behind it. A handle has the place of the
/// first unit.
struct PlainPage<'a> {
    units: &'a [[u8; 2]],
}

/// Huffman-coded texts without a mark between them, so each ends where the next begins.
struct CodedPage<'a> {
    codes: Codes,
    /// The upper byte of all characters, if they share one.
    character_set: Option<u8>,
    bits: &'a [u8],
    bit_count: u32,
    /// The first bit of each text, in order.
    starts: Vec<u32>,
    /// Each text once it is asked for.
    texts: Vec<Option<Rc<str>>>,
}

impl<'a> Page<'a> {
    fn read(fields: &mut Fields<'a>) -> Result<Self> {
        let _mask = fields.i64()?;
        let _has_nulls = fields.u8()?;
        let _first_handle = fields.i64()?;
        let _count = fields.i64()?;
        let is_coded = fields.u8()? != 0;
        if fields.u32()? != PAGE_BEGIN {
            return Err(ModelFault::Dictionary.into());
        }

        let page = if is_coded {
            Self::Coded(Box::new(CodedPage::read(fields)?))
        } else {
            Self::Plain(PlainPage::read(fields)?)
        };
        if fields.u32()? != PAGE_END {
            return Err(ModelFault::Dictionary.into());
        }

        Ok(page)
    }

    #[expect(
        clippy::map_err_ignore,
        reason = "where the text would lie says nothing"
    )]
    fn text(&mut self, offset: u32, budget: &mut Budget) -> Result<Rc<str>> {
        let read = match self {
            Self::Plain(page) => page.text_at(usize_from_u32(offset)),
            Self::Coded(page) => {
                let found = page.starts.binary_search(&offset);
                let index = found.map_err(|_| ModelFault::Dictionary)?;
                if page.texts[index].is_none() {
                    page.texts[index] = page.decode(index);
                }
                page.texts[index].clone()
            }
        };
        let text = read.ok_or(ModelFault::Dictionary)?;
        // Also for a text that is there already, because a new file has it once for each handle.
        budget.take(text.len(), size_of::<u8>())?;
        Ok(text)
    }
}

impl<'a> PlainPage<'a> {
    fn read(fields: &mut Fields<'a>) -> Result<Self> {
        let _room_left = fields.i64()?;
        let used_units = fields.size()?;
        let page_bytes = fields.size()?;
        let page = fields.take(page_bytes)?.as_chunks().0;
        let units = page.get(..used_units).ok_or(ModelFault::Dictionary)?;
        Ok(Self { units })
    }

    fn text_at(&self, offset: usize) -> Option<Rc<str>> {
        let rest = self.units.get(offset..)?;
        let end = rest.iter().position(|unit| *unit == [0, 0])?;
        Some(text_from_utf16(rest[..end].iter().copied()).into())
    }
}

impl<'a> CodedPage<'a> {
    fn read(fields: &mut Fields<'a>) -> Result<Self> {
        let bit_count = fields.u32()?;
        let has_one_set = fields.u32()? == ONE_CHARACTER_SET;
        let page_bytes = fields.size()?;
        let character_set = has_one_set.then(|| fields.u8()).transpose()?;
        let _decode_bits = fields.u32()?;
        let codes = Codes::read(fields)?;
        let _bytes = fields.i64()?;
        let bits = fields.take(page_bytes)?;
        Ok(Self {
            codes,
            character_set,
            bits,
            bit_count,
            starts: Vec::new(),
            texts: Vec::new(),
        })
    }

    fn decode(&self, index: usize) -> Option<Rc<str>> {
        let start = *self.starts.get(index)?;
        let next = self.starts.get(index + 1);
        let end = next.copied().unwrap_or(self.bit_count);
        let bytes = self.codes.decode(self.bits, start..end)?;
        let text = match self.character_set {
            Some(upper) => text_from_utf16(bytes.iter().map(|lower| [*lower, upper])),
            None => text_from_utf16(bytes.as_chunks().0.iter().copied()),
        };
        Some(text.into())
    }
}

/// Canonical Huffman codes ([MS-XLDM] 2.7.4): those of one length follow each other in the order
/// of their symbols, and the shorter ones come first.
struct Codes {
    /// By code, so by length and then by symbol.
    symbols: Vec<u8>,
    lengths: [CodeLength; CODE_BITS_END],
}

#[derive(Clone, Copy, Default)]
struct CodeLength {
    first_code: usize,
    first_symbol: usize,
    count: usize,
}

impl Codes {
    /// The length of the code of each symbol, two to a byte; 0 for one that doesn't occur.
    fn read(fields: &mut Fields<'_>) -> Result<Self> {
        let pairs = fields.take(SYMBOL_COUNT >> 1)?.iter();
        let bits: Vec<usize> = pairs
            .flat_map(|pair| [usize::from(pair & 15), usize::from(pair >> 4)])
            .collect();

        let mut symbols = Vec::with_capacity(SYMBOL_COUNT);
        let mut lengths = [CodeLength::default(); CODE_BITS_END];
        let mut next_code = 0;
        for (length, entry) in lengths.iter_mut().enumerate().skip(1) {
            let first_symbol = symbols.len();
            symbols.extend((0..=u8::MAX).filter(|symbol| bits[usize::from(*symbol)] == length));
            next_code <<= 1;
            *entry = CodeLength {
                first_code: next_code,
                first_symbol,
                count: symbols.len() - first_symbol,
            };
            next_code += entry.count;
        }

        Ok(Self { symbols, lengths })
    }

    fn decode(&self, bytes: &[u8], bits: std::ops::Range<u32>) -> Option<Vec<u8>> {
        let mut decoded = Vec::new();
        let mut code = 0;
        let mut lengths = self.lengths.iter().skip(1);
        for position in bits {
            // The two bytes of each pair are swapped.
            let byte = bytes.get(usize_from_u32(position >> 3) ^ 1)?;
            code = (code << 1) | usize::from((byte >> (7 - (position & 7))) & 1);
            let length = lengths.next()?;
            let place = code.checked_sub(length.first_code)?;
            if place < length.count {
                decoded.push(*self.symbols.get(length.first_symbol + place)?);
                code = 0;
                lengths = self.lengths.iter().skip(1);
            }
        }

        Some(decoded)
    }
}
