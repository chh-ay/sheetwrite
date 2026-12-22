//! Records to a file's bytes.

use crate::dialect::separator_line;
use crate::encoding::Encoding;
use crate::problem::{Occurrences, Place};
use crate::scanner::{CARRIAGE_RETURN, LINE_FEED, QUOTE};
use crate::windows_1252;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    CarriageReturnLineFeed,
    LineFeed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrderMark {
    Written,
    Omitted,
}

#[derive(Clone, Copy, Debug)]
pub struct WriteOptions {
    /// An [`is_delimiter`](crate::is_delimiter) byte.
    pub delimiter: u8,
    pub line_end: LineEnd,
    pub encoding: Encoding,

    /// Windows-1252 has no mark.
    pub mark: ByteOrderMark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quotes {
    /// Without them the reader would take the text apart or as `sep=`.
    WhereNeeded,

    /// Marks the field as text.
    Always,
}

const MARK: char = '\u{FEFF}';

/// As Excel writes it.
const MISSING_CHARACTER: u8 = b'?';

#[derive(Debug)]
pub struct Writer {
    options: WriteOptions,
    text: String,
    place: Place,
    missing_characters: Occurrences,
}

impl Writer {
    #[must_use]
    pub fn new(options: WriteOptions) -> Self {
        let has_mark =
            options.mark == ByteOrderMark::Written && options.encoding != Encoding::Windows1252;
        Self {
            options,
            text: if has_mark {
                String::from(MARK)
            } else {
                String::new()
            },
            place: Place::default(),
            missing_characters: Occurrences::default(),
        }
    }

    pub fn field(&mut self, text: &str, quotes: Quotes) {
        self.blank();
        let has_quotes = quotes == Quotes::Always
            || text.bytes().any(|byte| {
                byte == self.options.delimiter
                    || matches!(byte, QUOTE | LINE_FEED | CARRIAGE_RETURN)
            })
            || (self.place == Place { row: 0, column: 1 } && starts_an_instruction(text));
        if self.options.encoding == Encoding::Windows1252 {
            self.note_missing_characters(text);
        }

        if !has_quotes {
            self.text.push_str(text);
            return;
        }

        self.text.push('"');
        for (index, part) in text.split('"').enumerate() {
            if index > 0 {
                self.text.push_str("\"\"");
            }

            self.text.push_str(part);
        }

        self.text.push('"');
    }

    /// A field with nothing between its delimiters.
    pub fn blank(&mut self) {
        if self.place.column > 0 {
            self.text.push(char::from(self.options.delimiter));
        }

        self.place.column += 1;
    }

    pub fn end_record(&mut self) {
        self.text.push_str(match self.options.line_end {
            LineEnd::CarriageReturnLineFeed => "\r\n",
            LineEnd::LineFeed => "\n",
        });

        self.place = Place {
            row: self.place.row + 1,
            column: 0,
        };
    }

    /// UTF-8 bytes that [`Writer::take`] has not returned.
    #[must_use]
    pub const fn pending_bytes(&self) -> usize {
        self.text.len()
    }

    pub fn take(&mut self) -> Vec<u8> {
        let text = std::mem::take(&mut self.text);
        match self.options.encoding {
            Encoding::Utf8 => text.into_bytes(),
            Encoding::Utf16LittleEndian => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            Encoding::Utf16BigEndian => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            Encoding::Windows1252 => text
                .chars()
                .map(|character| windows_1252::byte_of(character).unwrap_or(MISSING_CHARACTER))
                .collect(),
        }
    }

    /// Fields where `?` replaced a character.
    #[must_use]
    pub const fn missing_characters(&self) -> &Occurrences {
        &self.missing_characters
    }

    fn note_missing_characters(&mut self, text: &str) {
        if text
            .chars()
            .any(|character| windows_1252::byte_of(character).is_none())
        {
            self.missing_characters.add(Place {
                row: self.place.row,
                column: self.place.column - 1,
            });
        }
    }
}

/// The reader would skip `text` at the start of a file.
fn starts_an_instruction(text: &str) -> bool {
    text.starts_with(MARK) || separator_line(text).is_some()
}
