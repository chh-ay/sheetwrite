//! Part names: paths inside the package, held decoded and without a leading slash. The archive, the
//! relationships and the content types all spell them percent-encoded.

use std::cmp::Ordering;
use std::fmt::Write;

use crate::error::{PackageFault, Result};

/// The part an archive entry or a relationship target names. Refuses what could leave the package
/// or mean different parts to different readers.
pub(crate) fn decode_part_name(encoded: &[u8]) -> Result<String> {
    let name = percent_decoded(encoded)?;
    check_part_name(&name)?;
    Ok(name)
}

pub(crate) fn resolve_part_name(source: &str, target: &str) -> Result<String> {
    let decoded = percent_decoded(target.as_bytes())?;
    if decoded.is_empty() || decoded.ends_with('/') || has_scheme(&decoded) {
        return Err(PackageFault::PartName.into());
    }

    let mut segments: Vec<&str> = match source.rsplit_once('/') {
        Some((folder, _file)) if !decoded.starts_with('/') => folder.split('/').collect(),
        Some(_) | None => Vec::new(),
    };

    for segment in decoded.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop().ok_or(PackageFault::PartName)?;
            }
            name => segments.push(name),
        }
    }

    let name = segments.join("/");
    check_part_name(&name)?;
    Ok(name)
}

pub(crate) fn check_part_name(name: &str) -> Result<()> {
    let has_unsafe_character = name.contains(['\\', '\0', '?', '#']);
    let has_unsafe_segment = name
        .split('/')
        .any(|segment| matches!(segment, "" | "." | ".."));
    if has_unsafe_character || has_unsafe_segment || has_scheme(name) {
        return Err(PackageFault::PartName.into());
    }

    Ok(())
}

pub(crate) fn encode_part_name(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~!$&'()*+,;=:@".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _infallible = write!(encoded, "%{byte:02X}");
        }
    }

    encoded
}

/// Orders part names as the format compares them: without regard to ASCII case.
pub(crate) fn compare_part_names(one: &str, other: &str) -> Ordering {
    let one_folded = one.bytes().map(|byte| byte.to_ascii_lowercase());
    one_folded.cmp(other.bytes().map(|byte| byte.to_ascii_lowercase()))
}

fn percent_decoded(encoded: &[u8]) -> Result<String> {
    let mut decoded = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.iter().copied();

    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes
                .next()
                .and_then(hex_digit)
                .ok_or(PackageFault::PartName)?;
            let low = bytes
                .next()
                .and_then(hex_digit)
                .ok_or(PackageFault::PartName)?;
            decoded.push(high << 4 | low);
        } else {
            decoded.push(byte);
        }
    }

    Ok(String::from_utf8(decoded).map_err(|_error| PackageFault::PartName)?)
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

fn has_scheme(name: &str) -> bool {
    let Some((scheme, _rest)) = name.split_once(':') else {
        return false;
    };

    scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+.-".contains(character))
}
