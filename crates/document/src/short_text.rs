use crate::record::{write_string, Input, Record};
use crate::text_rules::is_within;

/// A name, a label or another text on one line, at most as long as a name in
/// Excel.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShortText(Box<str>);

impl ShortText {
    pub const UNITS_MAX: usize = 255;

    /// `None` for a text that is empty, too long or holds a control character.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let is_valid = !text.is_empty()
            && !text.contains(char::is_control)
            && is_within(text, Self::UNITS_MAX);

        is_valid.then(|| Self(Box::from(text)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for ShortText {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::new(&text), || Self(Box::default()))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

/// A label or a permission as the file has it. Only an edit by a person has to keep
/// to the length of a [`ShortText`], so that no old file is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptText(Box<str>);

impl KeptText {
    /// `None` for an empty text.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(Box::from(text)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for KeptText {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let text = input.string();
        input.checked(Self::new(&text), || Self(Box::default()))
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}
