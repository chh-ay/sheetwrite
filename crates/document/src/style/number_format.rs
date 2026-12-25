mod accepted;
mod date_parts;
mod tokens;

pub use self::accepted::is_malformed;
pub use self::date_parts::{
    is_second_fraction, meridiem_len, run_len, DatePart, DateParts, DateUnit, NumberForm,
    SECONDS_PER_HOUR, SECONDS_PER_MINUTE,
};
pub use self::tokens::{parse_section, starts_with_general, Section, Token};
use crate::record::{whole_number, write_string, Fields, Input, ObjectWriter, Record};
use crate::text_rules::is_within;

const CODE_UNITS_MAX: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumberFormat {
    /// Kept as a number, because the code of some depends on the user's
    /// language: 14 is `m/d/yyyy` in one country and `dd.mm.yyyy` in another.
    BuiltIn(BuiltInFormat),
    Code(FormatCode),
}

impl NumberFormat {
    /// Whether it shows a day, month or year.
    #[must_use]
    pub fn shows_date(&self) -> bool {
        match self {
            // 14 to 17 and 22 are dates everywhere, the others in East Asian versions of Excel. The
            // numbers between them are times.
            Self::BuiltIn(number) => {
                matches!(number.get(), 14..=17 | 22 | 27..=31 | 36 | 50..=54 | 57 | 58)
            }
            Self::Code(code) => {
                let kind = FormatKind::of(code.as_str());
                matches!(kind, FormatKind::Date | FormatKind::DateAndTime)
            }
        }
    }
}

impl Record for NumberFormat {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["builtIn", "code"]);
        let built_in: Option<BuiltInFormat> = fields.field("builtIn");
        let code: Option<FormatCode> = fields.field("code");

        let format = match (built_in, code) {
            (Some(number), None) => Some(Self::BuiltIn(number)),
            (None, Some(text)) => Some(Self::Code(text)),
            _ => None,
        };

        input.checked(format, || Self::BuiltIn(BuiltInFormat::GENERAL))
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::BuiltIn(format) => object.field("builtIn", format),
            Self::Code(code) => object.field("code", code),
        }

        object.close();
    }
}

whole_number! {
    BuiltInFormat(u8), 0..=163
}

impl BuiltInFormat {
    pub const GENERAL: Self = Self(0);
}

/// A format code such as `0.00%`. It isn't parsed here. It can hold a line
/// break, so it isn't a `ShortText`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatCode(Box<str>);

impl FormatCode {
    #[must_use]
    pub fn new(code: &str) -> Option<Self> {
        let is_valid = !code.is_empty() && is_within(code, CODE_UNITS_MAX);
        is_valid.then(|| Self(Box::from(code)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for FormatCode {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let code = input.string();
        input.checked(Self::new(&code), || Self(Box::from("General")))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

pub const MAX_SECTIONS: usize = 4;

/// The bytes of a format code outside quotes and escapes, with their places. Every mark of a code
/// is ASCII, so no part of a longer character passes for one.
pub fn code_bytes(code: &[u8]) -> impl Iterator<Item = (usize, u8)> + '_ {
    let mut quoted = false;
    let mut escaped = false;
    code.iter().copied().enumerate().filter(move |&(_, byte)| {
        let is_code = !quoted && !escaped && byte != b'"';
        match byte {
            _ if escaped => escaped = false,
            b'"' => quoted = !quoted,
            b'\\' => escaped = !quoted,
            _ => {}
        }
        is_code
    })
}

/// Splits at the `;` outside quotes and escapes; sections past the fourth are ignored. An array,
/// not a `Vec`, because TEXT splits its code for every value it formats.
#[must_use]
pub fn sections(code: &str) -> ([&str; MAX_SECTIONS], usize) {
    let mut parts = [""; MAX_SECTIONS];
    let mut count = 0;
    let mut start = 0;
    for (index, _) in code_bytes(code.as_bytes()).filter(|&(_, byte)| byte == b';') {
        parts[count] = &code[start..index];
        count += 1;
        if count == MAX_SECTIONS {
            return (parts, count);
        }
        start = index + 1;
    }
    parts[count] = &code[start..];
    (parts, count + 1)
}

/// `e` is the year, `b` the Buddhist one and `g` the era.
const fn is_date_letter(ch: char) -> bool {
    matches!(
        ch,
        'd' | 'D' | 'm' | 'M' | 'y' | 'Y' | 'h' | 'H' | 's' | 'S' | 'e' | 'b' | 'g' | 'G'
    )
}

/// What a format code makes of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatKind {
    General,
    WholeNumber,
    Decimal,
    Percent,
    Date,
    Time,
    /// Hours, minutes or seconds that go on past a day, such as `[h]:mm`.
    ElapsedTime,
    DateAndTime,
    Text,
}

impl FormatKind {
    /// `m` means minutes beside hours or seconds.
    #[must_use]
    pub fn of(code: &str) -> Self {
        let mut letters = code.chars();
        let (mut has_day, mut has_month, mut has_time, mut is_elapsed) =
            (false, false, false, false);
        let (mut has_digit, mut has_decimals, mut has_percent, mut has_text) =
            (false, false, false, false);
        let mut before = None;

        while let Some(letter) = letters.next() {
            match letter.to_ascii_lowercase() {
                'y' | 'd' => has_day = true,
                'm' => has_month = true,
                'h' | 's' => has_time = true,
                '%' => has_percent = true,
                '@' => has_text = true,
                '0' | '#' | '?' => {
                    has_digit = true;
                    has_decimals |= before == Some('.');
                }
                // The next character is shown, or as wide as a gap.
                '\\' | '_' | '*' => _ = letters.next(),
                '"' => _ = letters.by_ref().find(|end| *end == '"'),
                // A color, a currency, a condition, or elapsed time such as `[h]`.
                '[' => is_elapsed |= is_elapsed_time(letters.by_ref()),
                _ => {}
            }
            before = Some(letter);
        }

        let shows_time = has_time || is_elapsed;
        if has_day || has_month && !shows_time {
            return if shows_time {
                Self::DateAndTime
            } else {
                Self::Date
            };
        }

        if is_elapsed {
            Self::ElapsedTime
        } else if has_time {
            Self::Time
        } else if has_percent {
            Self::Percent
        } else if has_decimals {
            Self::Decimal
        } else if has_digit {
            Self::WholeNumber
        } else if has_text {
            Self::Text
        } else {
            Self::General
        }
    }

    /// The format that every Excel has for it.
    #[must_use]
    pub const fn built_in(self) -> BuiltInFormat {
        BuiltInFormat(match self {
            Self::General => 0,
            Self::WholeNumber => 3,
            Self::Decimal => 4,
            Self::Percent => 10,
            Self::Date => 14,
            Self::Time => 21,
            Self::DateAndTime => 22,
            Self::ElapsedTime => 46,
            Self::Text => 49,
        })
    }
}

/// Takes a bracket up to its end. Only elapsed time has one of `h`, `m` or `s` and nothing else.
fn is_elapsed_time(letters: &mut impl Iterator<Item = char>) -> bool {
    let inside: String = letters.take_while(|end| *end != ']').collect();
    let lower = inside.to_ascii_lowercase();
    !lower.is_empty()
        && lower
            .chars()
            .all(|letter| matches!(letter, 'h' | 'm' | 's'))
}

#[cfg(test)]
mod tests;
