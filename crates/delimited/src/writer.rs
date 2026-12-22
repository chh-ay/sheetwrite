//! Records to a file's bytes. A field is quoted only when the reader would
//! otherwise read it as something else.

use crate::encoding::Encoding;
use crate::problem::{Occurrences, Place};
use crate::scanner::{CARRIAGE_RETURN, LINE_FEED, QUOTE};
use crate::windows_1252;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    CarriageReturnLineFeed,
    LineFeed,
}

/// Whether a file starts with its encoding's byte order mark.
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
    /// Windows-1252 has no mark and ignores this.
    pub mark: ByteOrderMark,
}

/// When a field gets quotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quotes {
    /// The field has a delimiter, a quote or a line break, or starts the file
    /// with text that a reader takes as an instruction.
    WhereNeeded,
    /// To mark the field as text, or as an empty text and not a blank.
    Always,
}

const MARK: char = '\u{FEFF}';
/// What Excel writes for a character its encoding lacks.
const MISSING_CHARACTER: u8 = b'?';

#[derive(Debug)]
pub struct Writer {
    options: WriteOptions,
    /// The text since the last [`Writer::take`].
    text: String,
    place: Place,
    /// The fields whose characters the encoding lacks.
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

    /// Writes the next field of the record.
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

    /// Writes the next field of the record as a blank: nothing between its delimiters.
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

    /// UTF-8 bytes of text written and not taken.
    #[must_use]
    pub const fn pending_bytes(&self) -> usize {
        self.text.len()
    }

    /// The bytes written since the last call.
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

    /// The fields that lost a character to the encoding, which `?` replaced.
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

/// Whether a file that starts with `text` would lose it: a byte order mark is
/// skipped, and Excel takes `sep=;` as naming the delimiter.
fn starts_an_instruction(text: &str) -> bool {
    const SEPARATOR: &str = "sep=";

    text.starts_with(MARK)
        || text
            .get(..SEPARATOR.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(SEPARATOR))
}
