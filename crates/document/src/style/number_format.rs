mod accepted;
mod date_parts;
mod tokens;

pub use self::accepted::is_malformed;
pub use self::date_parts::is_second_fraction;
pub use self::date_parts::meridiem_len;
pub use self::date_parts::run_len;
pub use self::date_parts::DatePart;
pub use self::date_parts::DateParts;
pub use self::date_parts::DateUnit;
pub use self::date_parts::NumberForm;
pub use self::date_parts::SECONDS_PER_HOUR;
pub use self::date_parts::SECONDS_PER_MINUTE;
pub use self::tokens::parse_section;
pub use self::tokens::starts_with_general;
pub use self::tokens::Section;
pub use self::tokens::Token;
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
            Self::Code(code) => NumberForm::of_code(code.as_str()) == NumberForm::Date,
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

impl BuiltInFormat {
    /// The one that shows a value most like `code` does. An amount loses its currency, because
    /// Excel's own formats take the one of the computer.
    #[must_use]
    pub fn similar_to(code: &str) -> Self {
        let lower = code.to_ascii_lowercase();
        let has = |wanted: fn(&DateUnit) -> bool| {
            DateParts::of(lower.as_bytes()).any(|part| wanted(&part.unit))
        };

        Self(match NumberForm::of_code(code) {
            NumberForm::Decimal => 4,
            NumberForm::Percent => 10,
            NumberForm::Date if has(|unit| matches!(unit, DateUnit::Hour)) => 22,
            NumberForm::Date => 14,
            NumberForm::Time if has(|unit| matches!(unit, DateUnit::Elapsed(_))) => 46,
            NumberForm::Time => 21,
        })
    }
}

#[cfg(test)]
mod tests;
