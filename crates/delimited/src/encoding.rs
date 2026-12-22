//! Bytes to text, the same for any split of the bytes into chunks.

use crate::windows_1252;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16LittleEndian,
    Utf16BigEndian,
    Windows1252,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodingSource {
    Given,
    ByteOrderMark,

    /// ASCII, valid UTF-8, or UTF-16 that starts with two ASCII characters.
    Content,

    /// The first character past ASCII is not UTF-8.
    Guessed,
}

pub(crate) trait TextSink {
    type Stop;

    fn text(&mut self, text: &str) -> Result<(), Self::Stop>;

    fn invalid(&mut self) -> Result<(), Self::Stop>;
}

const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";
const UTF16_LITTLE_ENDIAN_MARK: &[u8] = b"\xFF\xFE";
const UTF16_BIG_ENDIAN_MARK: &[u8] = b"\xFE\xFF";
const HIGH_SURROGATES: std::ops::RangeInclusive<u16> = 0xD800..=0xDBFF;
const START_BYTES: usize = 4;

type Rest<'a, S> = Result<&'a [u8], <S as TextSink>::Stop>;

#[derive(Clone, Copy, Debug)]
enum Phase {
    Start,

    /// UTF-8 and Windows-1252 write ASCII alike, so either can still follow.
    Ascii,
    Decided(Encoding),
}

#[derive(Debug)]
pub(crate) struct Decoder {
    phase: Phase,
    given: Option<Encoding>,
    source: EncodingSource,
    held: Vec<u8>,

    /// Waits for its low surrogate.
    high_surrogate: Option<u16>,
    converted: String,
}

impl Decoder {
    pub(crate) const fn new(given: Option<Encoding>) -> Self {
        Self {
            phase: Phase::Start,
            given,
            source: EncodingSource::Content,
            held: Vec::new(),
            high_surrogate: None,
            converted: String::new(),
        }
    }

    /// ASCII counts as UTF-8.
    pub(crate) const fn encoding(&self) -> (Encoding, EncodingSource) {
        let encoding = match self.phase {
            Phase::Start | Phase::Ascii => Encoding::Utf8,
            Phase::Decided(encoding) => encoding,
        };

        (encoding, self.source)
    }

    pub(crate) fn push<S: TextSink>(&mut self, bytes: &[u8], sink: &mut S) -> Result<(), S::Stop> {
        if !matches!(self.phase, Phase::Start) {
            return self.decode(bytes, sink);
        }

        let missing = START_BYTES.saturating_sub(self.held.len()).min(bytes.len());
        let (start, rest) = bytes.split_at(missing);
        self.held.extend_from_slice(start);
        if self.held.len() < START_BYTES {
            return Ok(());
        }

        self.decode_start(sink)?;
        self.decode(rest, sink)
    }

    pub(crate) fn finish<S: TextSink>(&mut self, sink: &mut S) -> Result<(), S::Stop> {
        if matches!(self.phase, Phase::Start) {
            self.decode_start(sink)?;
        }

        let held = std::mem::take(&mut self.held);
        if held.is_empty() && self.high_surrogate.take().is_none() {
            return Ok(());
        }

        if matches!(self.phase, Phase::Ascii) {
            self.guess_windows_1252();
            return self.decode(&held, sink);
        }

        sink.invalid()
    }

    fn decode_start<S: TextSink>(&mut self, sink: &mut S) -> Result<(), S::Stop> {
        let bytes = std::mem::take(&mut self.held);
        let start = read_start(&bytes, self.given);
        self.source = start.source;
        self.phase = start.encoding.map_or(Phase::Ascii, Phase::Decided);
        self.decode(bytes.get(start.mark..).unwrap_or_default(), sink)
    }

    fn decode<S: TextSink>(&mut self, bytes: &[u8], sink: &mut S) -> Result<(), S::Stop> {
        match self.phase {
            Phase::Start | Phase::Ascii | Phase::Decided(Encoding::Utf8) => self.utf8(bytes, sink),
            Phase::Decided(Encoding::Utf16LittleEndian) => {
                self.utf16(bytes, u16::from_le_bytes, sink)
            }
            Phase::Decided(Encoding::Utf16BigEndian) => self.utf16(bytes, u16::from_be_bytes, sink),
            Phase::Decided(Encoding::Windows1252) => {
                windows_1252::decode(bytes, &mut self.converted);
                self.send_converted(sink)
            }
        }
    }

    const fn guess_windows_1252(&mut self) {
        self.phase = Phase::Decided(Encoding::Windows1252);
        self.source = EncodingSource::Guessed;
    }

    fn send_converted<S: TextSink>(&mut self, sink: &mut S) -> Result<(), S::Stop> {
        if self.converted.is_empty() {
            return Ok(());
        }

        let sent = sink.text(&self.converted);
        self.converted.clear();
        sent
    }

    fn utf8<S: TextSink>(&mut self, bytes: &[u8], sink: &mut S) -> Result<(), S::Stop> {
        let mut rest = if self.held.is_empty() {
            bytes
        } else {
            self.complete_character(bytes, sink)?
        };

        while !rest.is_empty() {
            let error = match std::str::from_utf8(rest) {
                Ok(text) => return self.send_utf8(text, sink),
                Err(error) => error,
            };

            let (valid, after) = rest.split_at(error.valid_up_to());
            self.send_utf8(std::str::from_utf8(valid).unwrap_or_default(), sink)?;
            let Some(invalid) = error.error_len() else {
                self.held.extend_from_slice(after);
                return Ok(());
            };

            if matches!(self.phase, Phase::Ascii) {
                self.guess_windows_1252();
                return self.decode(after, sink);
            }

            sink.invalid()?;
            rest = after.get(invalid..).unwrap_or_default();
        }

        Ok(())
    }

    fn send_utf8<S: TextSink>(&mut self, text: &str, sink: &mut S) -> Result<(), S::Stop> {
        if text.is_empty() {
            return Ok(());
        }

        if matches!(self.phase, Phase::Ascii) && !text.is_ascii() {
            self.phase = Phase::Decided(Encoding::Utf8);
        }

        sink.text(text)
    }

    /// Completes the character that the last chunk cut and gives the bytes after it.
    fn complete_character<'a, S: TextSink>(
        &mut self,
        bytes: &'a [u8],
        sink: &mut S,
    ) -> Rest<'a, S> {
        let cut = self.held.len();
        for (taken, &byte) in (1..).zip(bytes) {
            self.held.push(byte);
            let error = match std::str::from_utf8(&self.held) {
                Ok(_) => {
                    let character = std::mem::take(&mut self.held);
                    self.send_utf8(std::str::from_utf8(&character).unwrap_or_default(), sink)?;
                    return Ok(bytes.get(taken..).unwrap_or_default());
                }
                Err(error) => error,
            };

            let Some(invalid) = error.error_len() else {
                continue;
            };

            let mut start = std::mem::take(&mut self.held);
            if matches!(self.phase, Phase::Ascii) {
                self.guess_windows_1252();
                start.truncate(cut);
                self.decode(&start, sink)?;
                self.decode(bytes, sink)?;
                return Ok(&[]);
            }

            sink.invalid()?;
            return Ok(bytes.get(invalid.saturating_sub(cut)..).unwrap_or_default());
        }

        Ok(&[])
    }

    fn utf16<S: TextSink>(
        &mut self,
        bytes: &[u8],
        unit_of: impl Fn([u8; 2]) -> u16,
        sink: &mut S,
    ) -> Result<(), S::Stop> {
        let mut rest = bytes;
        if let (&[first], Some((&second, after))) = (self.held.as_slice(), rest.split_first()) {
            self.held.clear();
            self.utf16_unit(unit_of([first, second]), sink)?;
            rest = after;
        }

        let (pairs, odd) = rest.as_chunks::<2>();
        for &pair in pairs {
            self.utf16_unit(unit_of(pair), sink)?;
        }

        self.held.extend_from_slice(odd);
        self.send_converted(sink)
    }

    fn utf16_unit<S: TextSink>(&mut self, unit: u16, sink: &mut S) -> Result<(), S::Stop> {
        if let Some(high) = self.high_surrogate.take() {
            if let Some(Ok(character)) = char::decode_utf16([high, unit]).next() {
                self.converted.push(character);
                return Ok(());
            }

            self.send_invalid(sink)?;
        }

        if HIGH_SURROGATES.contains(&unit) {
            self.high_surrogate = Some(unit);
            return Ok(());
        }

        let Some(character) = char::from_u32(u32::from(unit)) else {
            return self.send_invalid(sink);
        };

        self.converted.push(character);
        Ok(())
    }

    fn send_invalid<S: TextSink>(&mut self, sink: &mut S) -> Result<(), S::Stop> {
        self.send_converted(sink)?;
        sink.invalid()
    }
}

struct Start {
    encoding: Option<Encoding>,
    source: EncodingSource,
    mark: usize,
}

/// A mark wins over the encoding given, as in Excel.
fn read_start(start: &[u8], given: Option<Encoding>) -> Start {
    let marked = [
        (Encoding::Utf8, UTF8_MARK),
        (Encoding::Utf16LittleEndian, UTF16_LITTLE_ENDIAN_MARK),
        (Encoding::Utf16BigEndian, UTF16_BIG_ENDIAN_MARK),
    ]
    .into_iter()
    .find(|(_, mark)| start.starts_with(mark));

    if let Some((encoding, mark)) = marked {
        return Start {
            encoding: Some(encoding),
            source: EncodingSource::ByteOrderMark,
            mark: mark.len(),
        };
    }

    if given.is_some() {
        return Start {
            encoding: given,
            source: EncodingSource::Given,
            mark: 0,
        };
    }

    let unmarked = match start {
        [first, 0, second, 0] if *first != 0 && *second != 0 => Some(Encoding::Utf16LittleEndian),
        [0, first, 0, second] if *first != 0 && *second != 0 => Some(Encoding::Utf16BigEndian),
        _ => None,
    };

    Start {
        encoding: unmarked,
        source: EncodingSource::Content,
        mark: 0,
    }
}
