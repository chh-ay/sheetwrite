use sheetwrite_base::number_conversion::usize_from_u32;

use crate::error::{ModelFault, Result};
use sheetwrite_zip::Fields;

const FLAG_COUNT: u32 = 32;
const LENGTH_MIN: usize = 3;
/// The longest length that fits a match, its half byte and its byte. A longer one follows.
const SHORT_LENGTH_MAX: u16 = 7;
const HALF_BYTE_LENGTH_MAX: u8 = 15;
const BYTE_LENGTH_MAX: u8 = 255;

/// Appends the `size` bytes that `packed` stands for: plain LZ77, [MS-XCA] 2.4.4.
pub(in crate::data_model) fn decompress(
    packed: &[u8],
    size: usize,
    output: &mut Vec<u8>,
) -> Result<()> {
    let start = output.len();
    let end = start + size;
    let mut input = Fields(packed);
    let mut flags = 0;
    let mut flags_left = 0;
    let mut half_byte = None;

    while output.len() < end {
        if flags_left == 0 {
            flags = input.u32()?;
            flags_left = FLAG_COUNT;
        }
        flags_left -= 1;
        if (flags >> flags_left) & 1 == 0 {
            output.push(input.u8()?);
            continue;
        }

        let found = input.u16()?;
        let distance = usize::from(found >> 3) + 1;
        let length = match_length(found & SHORT_LENGTH_MAX, &mut input, &mut half_byte)?;
        let from = output
            .len()
            .checked_sub(distance)
            .filter(|from| *from >= start && length <= end - output.len())
            .ok_or(ModelFault::Compression)?;
        // A match can reach into the bytes it writes, so they are copied one by one.
        for index in from..from + length {
            output.push(output[index]);
        }
    }

    Ok(())
}

/// Two matches share a byte for their longer lengths: the first has its lower half and leaves the
/// rest in `half_byte`.
fn match_length(short: u16, input: &mut Fields<'_>, half_byte: &mut Option<u8>) -> Result<usize> {
    let short_length = usize::from(short);
    if short < SHORT_LENGTH_MAX {
        return Ok(short_length + LENGTH_MIN);
    }

    let half = if let Some(byte) = half_byte.take() {
        byte >> 4
    } else {
        let byte = input.u8()?;
        *half_byte = Some(byte);
        byte & HALF_BYTE_LENGTH_MAX
    };
    if half < HALF_BYTE_LENGTH_MAX {
        return Ok(short_length + usize::from(half) + LENGTH_MIN);
    }

    let before = short_length + usize::from(half);
    let byte = input.u8()?;
    if byte < BYTE_LENGTH_MAX {
        return Ok(before + usize::from(byte) + LENGTH_MIN);
    }

    // The long form counts from 0, what the shorter ones hold included.
    let long = match input.u16()? {
        0 => input.u32()?,
        long => u32::from(long),
    };
    let long_length = usize_from_u32(long);
    (long_length >= before)
        .then(|| long_length.checked_add(LENGTH_MIN))
        .flatten()
        .ok_or_else(|| ModelFault::Compression.into())
}
