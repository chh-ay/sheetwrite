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
