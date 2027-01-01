use std::ops::Range;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::windows_1252;

use crate::sha512::sha512;
use crate::sheet_protection::{DamagedPassword, PasswordCheck, PasswordHash};

/// A typed password on its way to an answer. A file can ask for millions of
/// rounds, so the caller takes them in steps, and drops the attempt to stop.
///
/// It keeps a hash instead of the password, and has no `Debug`, so that
/// neither gets into a log.
pub struct PasswordAttempt {
    hash: Vec<u8>,
    expected: Vec<u8>,
    rounds_left: Range<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordStep {
    Unfinished,
    Right,
    Wrong,
}

/// Why no password can be checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordCheckFault {
    UnsupportedAlgorithm,
    /// Without a salt, or with a hash of another length than the algorithm's.
    Damaged,
}

impl PasswordCheck {
    pub fn attempt(&self, password: &str) -> Result<PasswordAttempt, PasswordCheckFault> {
        match self {
            Self::Hash(stored) => attempt_salted(stored, password),
            Self::LegacyHash(stored) => Ok(PasswordAttempt {
                hash: legacy_hash(password).to_be_bytes().to_vec(),
                expected: stored.get().to_be_bytes().to_vec(),
                rounds_left: 0..0,
            }),
            Self::Damaged(stored) => Err(fault_of(stored)),
        }
    }
}

impl PasswordAttempt {
    /// Does up to `round_count` more rounds. After the last one, every call
    /// gives the same answer.
    pub fn advance(&mut self, round_count: u32) -> PasswordStep {
        let rounds = self.rounds_left.by_ref();
        for round in rounds.take(usize_from_u32(round_count)) {
            let mut bytes = [0; HASH_BYTES + 4];
            bytes[..HASH_BYTES].copy_from_slice(&self.hash);
            bytes[HASH_BYTES..].copy_from_slice(&round.to_le_bytes());
            self.hash.copy_from_slice(&sha512(&bytes));
        }

        if self.rounds_left.start < self.rounds_left.end {
            PasswordStep::Unfinished
        } else if self.hash == self.expected {
            PasswordStep::Right
        } else {
            PasswordStep::Wrong
        }
    }
}

const HASH_BYTES: usize = 64;
const KNOWN_ALGORITHM: &str = "SHA-512";

/// What looks damaged can be how another algorithm is written.
fn fault_of(stored: &DamagedPassword) -> PasswordCheckFault {
    match &stored.algorithm {
        Some(name) if name.as_str() != KNOWN_ALGORITHM => PasswordCheckFault::UnsupportedAlgorithm,
        _ => PasswordCheckFault::Damaged,
    }
}

fn attempt_salted(
    stored: &PasswordHash,
    password: &str,
) -> Result<PasswordAttempt, PasswordCheckFault> {
    if stored.algorithm.as_str() != KNOWN_ALGORITHM {
        return Err(PasswordCheckFault::UnsupportedAlgorithm);
    }

    let mut salted = stored.salt.bytes();
    let expected = stored.hash.bytes();
    if salted.is_empty() || expected.len() != HASH_BYTES {
        return Err(PasswordCheckFault::Damaged);
    }

    salted.extend(password.encode_utf16().flat_map(u16::to_le_bytes));

    Ok(PasswordAttempt {
        hash: sha512(&salted).to_vec(),
        expected,
        rounds_left: 0..stored.round_count.get(),
    })
}

fn legacy_hash(password: &str) -> u16 {
    let bytes: Vec<u8> = password.encode_utf16().map(legacy_byte).collect();

    let mut hash = 0;
    let mut length: u16 = 0;
    for byte in bytes.into_iter().rev() {
        hash = rotated_15_bits(hash) ^ u16::from(byte);
        length = length.wrapping_add(1);
    }

    rotated_15_bits(hash) ^ length ^ 0xCE4B
}

/// Excel turns every UTF-16 unit that Windows-1252 doesn't have into a `?`, so
/// an emoji counts as two.
fn legacy_byte(unit: u16) -> u8 {
    let character = char::from_u32(u32::from(unit));
    character.and_then(windows_1252::byte_of).unwrap_or(b'?')
}

const fn rotated_15_bits(hash: u16) -> u16 {
    (hash << 1 | hash >> 14) & 0x7FFF
}

#[cfg(test)]
mod tests;
