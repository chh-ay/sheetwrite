use sheetwrite_base::format_code::{DateParts, DateUnit, NumberForm};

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
        self.shown_code()
            .is_some_and(|code| NumberForm::of_code(code) == NumberForm::Date)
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

    #[cfg(test)]
    fn typescript(types: &mut crate::record::TypeScript) -> String {
        types.union("NumberFormat", |own| {
            vec![
                format!("{{ readonly builtIn: {} }}", BuiltInFormat::typescript(own)),
                format!("{{ readonly code: {} }}", FormatCode::typescript(own)),
            ]
        })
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

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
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
