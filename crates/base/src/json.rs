//! A pull reader for JSON (RFC 8259): it builds no tree and borrows every
//! string that holds no escape from the input.

use std::borrow::Cow;
use std::num::{ParseFloatError, ParseIntError};
use std::str::Utf8Error;

const DEPTH_MAX: usize = 128;
const HEX_DIGITS: usize = 4;
const HEX_RADIX: u32 = 16;
const HIGH_SURROGATE_START: u32 = 0xd800;
const HIGH_SURROGATE_END: u32 = 0xdbff;
const LOW_SURROGATE_START: u32 = 0xdc00;
const LOW_SURROGATE_END: u32 = 0xdfff;
const SUPPLEMENTARY_START: u32 = 0x10000;
const SURROGATE_SHIFT: u32 = 10;
const CONTROL_CHARACTER_END: u8 = 0x1f;

/// The input is not JSON, or nests too deeply. It holds no part of the input,
/// which can be private.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JsonError;

impl From<Utf8Error> for JsonError {
    fn from(_: Utf8Error) -> Self {
        Self
    }
}

impl From<ParseFloatError> for JsonError {
    fn from(_: ParseFloatError) -> Self {
        Self
    }
}

impl From<ParseIntError> for JsonError {
    fn from(_: ParseIntError) -> Self {
        Self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonKind {
    Null,
    Bool,
    Number,
    String,
    Array,
    Object,
}

pub type NextKey<'a> = Option<Cow<'a, str>>;

#[derive(Clone, Debug)]
pub struct JsonReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    depth: usize,
    /// The innermost open array or object has given nothing yet, so its next
    /// item follows no comma.
    is_at_first_item: bool,
}

impl<'a> JsonReader<'a> {
    /// A byte order mark is an error: the caller skips it first.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            offset: 0,
            depth: 0,
            is_at_first_item: false,
        }
    }

    /// Fails when anything but white space follows the last value.
    pub fn end(&mut self) -> Result<(), JsonError> {
        self.skip_white_space();
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(JsonError)
        }
    }

    pub fn kind(&mut self) -> Result<JsonKind, JsonError> {
        self.skip_white_space();

        Ok(match self.peek().ok_or(JsonError)? {
            b'n' => JsonKind::Null,
            b't' | b'f' => JsonKind::Bool,
            b'"' => JsonKind::String,
            b'[' => JsonKind::Array,
            b'{' => JsonKind::Object,
            b'-' | b'0'..=b'9' => JsonKind::Number,
            _ => return Err(JsonError),
        })
    }

    pub fn null(&mut self) -> Result<(), JsonError> {
        self.skip_white_space();
        self.literal(b"null")
    }

    pub fn bool(&mut self) -> Result<bool, JsonError> {
        self.skip_white_space();
        if self.peek() == Some(b't') {
            self.literal(b"true")?;
            Ok(true)
        } else {
            self.literal(b"false")?;
            Ok(false)
        }
    }

    /// A number too large for `f64` reads as infinity.
    pub fn number(&mut self) -> Result<f64, JsonError> {
        self.number_text()?.parse().map_err(|_| JsonError)
    }

    /// Fails for a number written with a fraction or an exponent.
    pub fn u32(&mut self) -> Result<u32, JsonError> {
        self.number_text()?.parse().map_err(|_| JsonError)
    }

    fn number_text(&mut self) -> Result<&'a str, JsonError> {
        self.skip_white_space();
        let start = self.offset;
        if self.peek() == Some(b'-') {
            self.offset += 1;
        }

        match self.peek() {
            Some(b'0') => self.offset += 1,
            Some(b'1'..=b'9') => self.skip_digits(),
            _ => return Err(JsonError),
        }

        if self.peek() == Some(b'.') {
            self.offset += 1;
            self.require_digits()?;
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.offset += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.offset += 1;
            }

            self.require_digits()?;
        }

        self.text_from(start)
    }

    pub fn string(&mut self) -> Result<Cow<'a, str>, JsonError> {
        self.require(b'"')?;
        let mut start = self.offset;
        let mut decoded: Option<String> = None;

        loop {
            match self.peek().ok_or(JsonError)? {
                b'"' => {
                    let last = self.text_from(start)?;
                    self.offset += 1;
                    return Ok(match decoded {
                        Some(text) => Cow::Owned(text + last),
                        None => Cow::Borrowed(last),
                    });
                }
                b'\\' => {
                    let text = decoded.get_or_insert_default();
                    text.push_str(self.text_from(start)?);
                    self.offset += 1;
                    text.push(self.escape()?);
                    start = self.offset;
                }
                0..=CONTROL_CHARACTER_END => return Err(JsonError),
                _ => self.offset += 1,
            }
        }
    }

    /// Follow it with [`Self::next_element`] until that returns false.
    pub fn enter_array(&mut self) -> Result<(), JsonError> {
        self.enter(b'[')
    }

    pub fn next_element(&mut self) -> Result<bool, JsonError> {
        self.next_item(b']')
    }

    /// Follow it with [`Self::next_key`] until that returns `None`.
    pub fn enter_object(&mut self) -> Result<(), JsonError> {
        self.enter(b'{')
    }

    pub fn next_key(&mut self) -> Result<NextKey<'a>, JsonError> {
        if !self.next_item(b'}')? {
            return Ok(None);
        }

        let key = self.string()?;
        self.require(b':')?;

        Ok(Some(key))
    }

    /// The next value as the text has it.
    ///
    /// # Errors
    ///
    /// When there is no value.
    pub fn raw(&mut self) -> Result<&'a str, JsonError> {
        self.kind()?;
        let start = self.offset;
        self.skip()?;

        self.text_from(start)
    }

    pub fn skip(&mut self) -> Result<(), JsonError> {
        match self.kind()? {
            JsonKind::Null => self.null(),
            JsonKind::Bool => self.bool().map(|_| ()),
            JsonKind::Number => self.number().map(|_| ()),
            JsonKind::String => self.string().map(|_| ()),
            JsonKind::Array => {
                self.enter_array()?;
                while self.next_element()? {
                    self.skip()?;
                }

                Ok(())
            }
            JsonKind::Object => {
                self.enter_object()?;
                while self.next_key()?.is_some() {
                    self.skip()?;
                }

                Ok(())
            }
        }
    }

    fn enter(&mut self, open: u8) -> Result<(), JsonError> {
        if self.depth >= DEPTH_MAX {
            return Err(JsonError);
        }

        self.require(open)?;
        self.depth += 1;
        self.is_at_first_item = true;

        Ok(())
    }

    fn next_item(&mut self, close: u8) -> Result<bool, JsonError> {
        let is_first = std::mem::replace(&mut self.is_at_first_item, false);
        self.skip_white_space();
        if self.peek() == Some(close) {
            self.offset += 1;
            self.depth -= 1;
            return Ok(false);
        }

        if !is_first {
            self.require(b',')?;
        }

        Ok(true)
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.offset).copied()
    }

    fn skip_white_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
    }

    fn skip_digits(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.offset += 1;
        }
    }

    fn require_digits(&mut self) -> Result<(), JsonError> {
        let start = self.offset;
        self.skip_digits();
        if self.offset == start {
            Err(JsonError)
        } else {
            Ok(())
        }
    }

    fn require(&mut self, byte: u8) -> Result<(), JsonError> {
        self.skip_white_space();
        if self.peek() != Some(byte) {
            return Err(JsonError);
        }

        self.offset += 1;
        Ok(())
    }

    fn literal(&mut self, literal: &[u8]) -> Result<(), JsonError> {
        let rest = self.bytes.get(self.offset..).ok_or(JsonError)?;
        if !rest.starts_with(literal) {
            return Err(JsonError);
        }

        self.offset += literal.len();
        Ok(())
    }

    fn text_from(&self, start: usize) -> Result<&'a str, JsonError> {
        let bytes = self.bytes.get(start..self.offset).ok_or(JsonError)?;
        std::str::from_utf8(bytes).map_err(|_| JsonError)
    }

    fn escape(&mut self) -> Result<char, JsonError> {
        let escaped = self.peek().ok_or(JsonError)?;
        self.offset += 1;

        match escaped {
            b'"' => Ok('"'),
            b'\\' => Ok('\\'),
            b'/' => Ok('/'),
            b'b' => Ok('\u{0008}'),
            b'f' => Ok('\u{000c}'),
            b'n' => Ok('\n'),
            b'r' => Ok('\r'),
            b't' => Ok('\t'),
            b'u' => self.unicode_escape(),
            _ => Err(JsonError),
        }
    }

    /// Half of a surrogate pair alone is an error: no Rust text can hold it.
    fn unicode_escape(&mut self) -> Result<char, JsonError> {
        let first = self.hex_quad()?;
        if !(HIGH_SURROGATE_START..=HIGH_SURROGATE_END).contains(&first) {
            return char::from_u32(first).ok_or(JsonError);
        }

        self.literal(b"\\u")?;
        let second = self.hex_quad()?;
        if !(LOW_SURROGATE_START..=LOW_SURROGATE_END).contains(&second) {
            return Err(JsonError);
        }

        let high_bits = (first - HIGH_SURROGATE_START) << SURROGATE_SHIFT;
        char::from_u32(SUPPLEMENTARY_START + high_bits + second - LOW_SURROGATE_START)
            .ok_or(JsonError)
    }

    fn hex_quad(&mut self) -> Result<u32, JsonError> {
        let mut value = 0;
        for _ in 0..HEX_DIGITS {
            let digit = self
                .peek()
                .and_then(|byte| char::from(byte).to_digit(HEX_RADIX))
                .ok_or(JsonError)?;
            value = value * HEX_RADIX + digit;
            self.offset += 1;
        }

        Ok(value)
    }
}
