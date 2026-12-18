//! The ZIP container of an OPC package: the record layouts both directions
//! share, and the rule for a safe part name. Only what XLSX files use is
//! here: stored and deflated entries, one disk, no ZIP64 and no encryption.

pub(crate) mod reader;
pub(crate) mod writer;

use crate::error::{Result, ZipFault};

pub(crate) const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
pub(crate) const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
pub(crate) const END_SIGNATURE: u32 = 0x0605_4b50;
pub(crate) const DESCRIPTOR_SIGNATURE: u32 = 0x0807_4b50;

/// Fixed bytes of a local file header, a central directory entry and the end record.
pub(crate) const LOCAL_HEADER_BYTES: usize = 30;
pub(crate) const CENTRAL_HEADER_BYTES: usize = 46;
pub(crate) const END_RECORD_BYTES: usize = 22;

pub(crate) const METHOD_STORED: u16 = 0;
pub(crate) const METHOD_DEFLATED: u16 = 8;
/// General-purpose flag bits: encrypted, sizes in a data descriptor, UTF-8 names.
pub(crate) const FLAG_ENCRYPTED: u16 = 1;
pub(crate) const FLAG_DESCRIPTOR: u16 = 1 << 3;
pub(crate) const FLAG_UTF8: u16 = 1 << 11;
/// A 32-bit or 16-bit field with this value has its real value in a ZIP64 record.
pub(crate) const ZIP64_U32: u32 = u32::MAX;
pub(crate) const ZIP64_U16: u16 = u16::MAX;

/// The little-endian `u16` at `offset` of a record.
pub(crate) fn u16_at(record: &[u8], offset: usize) -> Result<u16> {
    let bytes = record.get(offset..).and_then(|rest| rest.first_chunk());
    Ok(u16::from_le_bytes(*bytes.ok_or(ZipFault::Truncated)?))
}

/// The little-endian `u32` at `offset` of a record.
pub(crate) fn u32_at(record: &[u8], offset: usize) -> Result<u32> {
    let bytes = record.get(offset..).and_then(|rest| rest.first_chunk());
    Ok(u32::from_le_bytes(*bytes.ok_or(ZipFault::Truncated)?))
}

/// The part name an entry name or a relationship target spells, without a
/// leading slash and with percent escapes decoded. Fails for a name that
/// could leave the package or that two readers could resolve differently:
/// a backslash, an empty, `.` or `..` segment, a query, a fragment or a scheme.
pub(crate) fn part_name(raw: &[u8]) -> Result<String> {
    let name = String::from_utf8(percent_decoded(raw)?).map_err(|_error| ZipFault::Name)?;
    let unsafe_character = |character: char| matches!(character, '\\' | '\0' | '?' | '#');
    let unsafe_segment = |segment: &str| matches!(segment, "" | "." | "..");
    if name.contains(unsafe_character) || name.split('/').any(unsafe_segment) || has_scheme(&name) {
        return Err(ZipFault::Name.into());
    }
    Ok(name)
}

pub(crate) fn percent_decoded(raw: &[u8]) -> Result<Vec<u8>> {
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes.next().and_then(hex_digit).ok_or(ZipFault::Name)?;
            let low = bytes.next().and_then(hex_digit).ok_or(ZipFault::Name)?;
            decoded.push(high << 4 | low);
        } else {
            decoded.push(byte);
        }
    }
    Ok(decoded)
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// Whether `name` starts like a URI: letters, digits, `+`, `.` or `-`, then a colon.
fn has_scheme(name: &str) -> bool {
    let scheme_end = name
        .find(|character: char| !(character.is_ascii_alphanumeric() || "+.-".contains(character)));
    name.starts_with(|character: char| character.is_ascii_alphabetic())
        && scheme_end.is_some_and(|end| name[end..].starts_with(':'))
}
