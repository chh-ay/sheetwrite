use sheetwrite_base::{sheet_name_key, SheetNameKey};

use crate::record::{write_string, Input, Record};
use crate::text_rules::is_within;

/// A name that Excel accepts for a sheet. Two names are the same sheet's when
/// their keys are equal: Excel ignores case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetName {
    text: Box<str>,
    key: SheetNameKey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetNameFault {
    Blank,
    TooLong,
    /// It would look like the quotes around a name in a formula.
    ApostropheAtAnEnd,
    ForbiddenCharacter,
}

impl SheetName {
    pub const UNITS_MAX: usize = 31;

    pub fn new(name: &str) -> Result<Self, SheetNameFault> {
        if name.trim().is_empty() {
            return Err(SheetNameFault::Blank);
        }

        if !is_within(name, Self::UNITS_MAX) {
            return Err(SheetNameFault::TooLong);
        }

        if name.starts_with('\'') || name.ends_with('\'') {
            return Err(SheetNameFault::ApostropheAtAnEnd);
        }

        if name.contains(is_forbidden) {
            return Err(SheetNameFault::ForbiddenCharacter);
        }

        Ok(Self::kept(name))
    }

    /// A name as the file has it, even one that Excel wouldn't take. Only an edit has
    /// to keep to [`Self::new`], so that no old file is refused.
    #[must_use]
    pub fn kept(name: &str) -> Self {
        Self {
            text: Box::from(name),
            key: sheet_name_key(name),
        }
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.text
    }

    /// What [`sheet_name_key`] gives for the name.
    #[must_use]
    pub const fn key(&self) -> &SheetNameKey {
        &self.key
    }
}

const fn is_forbidden(character: char) -> bool {
    matches!(
        character,
        '\\' | '/' | '?' | '*' | '[' | ']' | ':' | '\0'..='\u{1f}'
    )
}

impl Record for SheetName {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let name = input.string();
        input.checked(Self::new(&name).ok(), || Self {
            text: Box::default(),
            key: sheet_name_key(""),
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "string".to_owned()
    }
}

#[cfg(test)]
mod tests;
