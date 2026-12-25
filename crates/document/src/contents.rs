//! Bytes that a workbook holds and never changes: images, and what it keeps from a file without
//! reading it. They are in no undo and in no list of objects, which only name them.

use std::rc::Rc;

use crate::record::{write_string, Input, Record};
use crate::sha256::sha256;

/// The SHA-256 of the bytes, written as `sha256-` and 64 hex digits. Equal
/// bytes are held once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentId([u8; 32]);

impl ContentId {
    const PREFIX: &str = "sha256-";

    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(sha256(bytes))
    }

    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let digits = text.strip_prefix(Self::PREFIX)?.as_bytes();
        let mut digest = [0; 32];
        if digits.len() != digest.len() * 2 {
            return None;
        }

        for (byte, [high, low]) in digest.iter_mut().zip(digits.as_chunks().0) {
            *byte = hex_value(*high)? << 4 | hex_value(*low)?;
        }

        Some(Self(digest))
    }

    #[must_use]
    pub fn to_text(self) -> String {
        let mut text = String::from(Self::PREFIX);
        for byte in self.0 {
            let digits = [byte >> 4, byte & 0xf];
            text.extend(digits.map(|digit| char::from_digit(digit.into(), 16).unwrap_or_default()));
        }

        text
    }
}

const fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

impl Record for ContentId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::from_text(&text), || Self([0; 32]))
    }

    fn write(&self, out: &mut String) {
        write_string(out, &self.to_text());
    }
}

/// A file is unpacked straight into this form, so that large bytes are never there twice.
pub type SharedBytes = Rc<[u8]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentRefusal {
    /// The bytes were damaged on the way, or belong to another id.
    WrongId,
    TooManyBytes,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    /// In the order of their ids.
    held: Vec<(ContentId, SharedBytes)>,
    byte_count: usize,
}

impl Contents {
    /// `Limits` of the file reader unpacks no more than that from one file.
    pub const BYTES_MAX: usize = 512 * 1024 * 1024;

    #[must_use]
    pub fn get(&self, id: ContentId) -> Option<&SharedBytes> {
        let place = self.place_of(id).ok()?;
        self.held.get(place).map(|(_, bytes)| bytes)
    }

    /// Where the bytes are, or where they would go.
    fn place_of(&self, id: ContentId) -> Result<usize, usize> {
        self.held.binary_search_by_key(&id, |(held, _)| *held)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ContentId, &SharedBytes)> {
        self.held.iter().map(|(id, bytes)| (*id, bytes))
    }

    pub fn add(&mut self, bytes: SharedBytes) -> Result<ContentId, ContentRefusal> {
        let id = ContentId::of(&bytes);
        self.hold(id, bytes).map(|()| id)
    }

    /// For bytes that came with their id.
    pub fn add_as(&mut self, id: ContentId, bytes: SharedBytes) -> Result<(), ContentRefusal> {
        if ContentId::of(&bytes) == id {
            self.hold(id, bytes)
        } else {
            Err(ContentRefusal::WrongId)
        }
    }

    fn hold(&mut self, id: ContentId, bytes: SharedBytes) -> Result<(), ContentRefusal> {
        let Err(place) = self.place_of(id) else {
            return Ok(());
        };

        let byte_count = self.byte_count + bytes.len();
        if byte_count > Self::BYTES_MAX {
            return Err(ContentRefusal::TooManyBytes);
        }

        self.byte_count = byte_count;
        self.held.insert(place, (id, bytes));
        Ok(())
    }

    pub fn keep_only(&mut self, is_named: impl Fn(ContentId) -> bool) {
        self.held.retain(|(id, _)| is_named(*id));
        self.byte_count = self.held.iter().map(|(_, bytes)| bytes.len()).sum();
    }
}
