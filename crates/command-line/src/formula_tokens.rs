//! What a formula says before anyone calculates it: the cells, functions and names in its text.

use sheetwrite_base::a1_notation::AreaEnd;
use sheetwrite_base::number_conversion::u32_from_usize;
use sheetwrite_base::Area;

/// The text of each token. The engine's own lexer cuts the formula, so both agree on it.
#[derive(Debug)]
pub(crate) struct FormulaTokens<'a>(Vec<&'a str>);

#[derive(Debug, PartialEq)]
pub(crate) struct WrittenReference<'a> {
    /// As the formula spells it, with its quotes. `None` for the formula's own sheet.
    pub(crate) sheet_name: Option<&'a str>,
    pub(crate) area: Area,
}

#[derive(Debug, PartialEq)]
pub(crate) struct FirstArgument<'a> {
    /// `None` when it is something else than a text.
    pub(crate) text: Option<&'a str>,
    pub(crate) has_another: bool,
}

#[derive(Debug)]
pub(crate) struct BareName<'a> {
    pub(crate) name: &'a str,
    /// The function it is an argument of, or a part of one.
    pub(crate) given_to: Option<&'a str>,
}

impl<'a> FormulaTokens<'a> {
    pub(crate) fn of(formula: &'a str) -> Self {
        let mut at = Utf16Position::default();
        let mut texts = Vec::new();
        // Each token is its kind, its start, its end and whether a space comes before it.
        for &[_, start_unit, end_unit, _] in
            sheetwrite_engine::formula_tokens(formula).as_chunks().0
        {
            let start = at.byte_of(formula, start_unit);
            let end = at.byte_of(formula, end_unit);
            texts.extend(formula.get(start..end));
        }

        Self(texts)
    }

    pub(crate) fn references(&self) -> Vec<WrittenReference<'a>> {
        let mut found = Vec::new();
        let mut sheet_name = None;
        let mut position = 0;

        while let Some(token) = self.at(position) {
            if self.at(position + 1) == Some("!") {
                sheet_name = Some(token);
                position += 2;
                continue;
            }

            let first = self.area_end(position);
            let has_second = self.at(position + 1) == Some(":");
            let second = has_second.then(|| self.area_end(position + 2)).flatten();
            let area = match (first, second) {
                (Some(corner), Some(opposite)) => corner.area_to(opposite),
                (Some(cell @ AreaEnd::Cell { .. }), None) => cell.area_to(cell),
                _ => None,
            };

            found.extend(area.map(|cells| WrittenReference {
                sheet_name,
                area: cells,
            }));
            sheet_name = None;
            position += if second.is_some() { 3 } else { 1 };
        }

        found
    }

    /// The names of the functions it calls, with a name for each call. `local_names` are those
    /// that the formula itself gives a value.
    pub(crate) fn calls<'t>(
        &'t self,
        local_names: &'t [String],
    ) -> impl Iterator<Item = &'a str> + 't {
        let positions = 0..self.0.len();
        positions
            .filter(|position| self.is_name(*position) && self.at(position + 1) == Some("("))
            .filter(|position| !self.is_variable(*position, local_names))
            .filter_map(|position| self.at(position))
    }

    /// The sheets it names, spelled as in the formula, without the `Data` of a linked `[1]Data!A1`.
    pub(crate) fn sheet_names(&self) -> impl Iterator<Item = &'a str> + '_ {
        let is_linked = |position: usize| {
            let before = position.checked_sub(1).and_then(|index| self.at(index));
            before.is_some_and(|token| token.starts_with('['))
        };
        let positions = 0..self.0.len();
        positions
            .filter(|position| self.at(position + 1) == Some("!"))
            .filter(move |position| !is_linked(*position))
            .filter_map(|position| self.at(position))
    }

    /// The linked workbooks it names inside quotes, `[1]` for `'[1]My data'!A1`. Without quotes
    /// they are names of their own.
    pub(crate) fn quoted_workbooks(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.0.iter().filter_map(|token| {
            let sheet = token.strip_prefix('\'')?;
            let start = sheet.find('[')?;
            let end = sheet.find(']')?;
            sheet.get(start..=end)
        })
    }

    /// The first argument of each call of `function`.
    pub(crate) fn texts_given_to<'f>(
        &'f self,
        function: &'f str,
    ) -> impl Iterator<Item = FirstArgument<'a>> + 'f {
        let positions = 0..self.0.len();
        positions
            .filter(|position| {
                let name = self.at(*position);
                name.is_some_and(|written| written.eq_ignore_ascii_case(function))
                    && self.at(position + 1) == Some("(")
            })
            .map(|position| {
                let after = self.at(position + 3);
                let is_whole = matches!(after, Some("," | ")"));
                let argument = self.at(position + 2).filter(|_| is_whole);
                let text = argument.and_then(|written| written.strip_prefix('"'));
                FirstArgument {
                    text: text.and_then(|written| written.strip_suffix('"')),
                    has_another: after == Some(","),
                }
            })
    }

    /// The names that aren't cells, calls or sheets, nor `local_names`, which the formula itself
    /// gives a value.
    pub(crate) fn bare_names<'t>(
        &'t self,
        local_names: &'t [String],
    ) -> impl Iterator<Item = BareName<'a>> + 't {
        let positions = 0..self.0.len();
        positions
            .filter(|position| self.is_name(*position) && !self.is_reference(*position))
            .filter(|position| !matches!(self.at(position + 1), Some("(" | "!")))
            .filter(|position| !self.is_column_of_table(*position))
            .filter(|position| !self.is_optional_parameter(*position))
            .filter(|position| !self.is_variable(*position, local_names))
            .filter_map(|position| {
                Some(BareName {
                    name: self.at(position)?,
                    given_to: self.function_around(position),
                })
            })
            .filter(|BareName { name, .. }| {
                !name.eq_ignore_ascii_case("TRUE") && !name.eq_ignore_ascii_case("FALSE")
            })
    }

    /// The function whose brackets are the nearest around the token.
    fn function_around(&self, position: usize) -> Option<&'a str> {
        let mut closed_count = 0_usize;
        for before in (1..position).rev() {
            match self.at(before) {
                Some(")") => closed_count += 1,
                Some("(") if closed_count == 0 => {
                    return self.is_name(before - 1).then(|| self.at(before - 1))?;
                }
                Some("(") => closed_count -= 1,
                _ => {}
            }
        }

        None
    }

    /// A name behind a sheet, or before the column of a table, never means a variable.
    fn is_variable(&self, position: usize, local_names: &[String]) -> bool {
        let before = position.checked_sub(1).and_then(|index| self.at(index));
        if before == Some("!") || self.is_column_of_table(position + 1) {
            return false;
        }

        let is_name_here = |local: &String| {
            let written = self.at(position);
            written.is_some_and(|name| sheetwrite_base::same_local_name(name, local))
        };
        local_names.iter().any(is_name_here)
    }

    /// Whether `[b]` of `LAMBDA(a,[b],a)` stands there, which declares `b` and uses nothing.
    fn is_optional_parameter(&self, position: usize) -> bool {
        let is_bracket = self
            .at(position)
            .is_some_and(|token| token.starts_with('['));
        is_bracket
            && self.at(position + 1) == Some(",")
            && self
                .function_around(position)
                .is_some_and(|function| function.eq_ignore_ascii_case("LAMBDA"))
    }

    fn at(&self, position: usize) -> Option<&'a str> {
        self.0.get(position).copied()
    }

    fn is_name(&self, position: usize) -> bool {
        let first = self.at(position).and_then(|token| token.chars().next());
        first.is_some_and(|character| {
            character.is_alphabetic() || matches!(character, '_' | '\\' | '[')
        })
    }

    /// Whether `[Price]` of `Sales[Price]` stands there. The table before it is the name.
    fn is_column_of_table(&self, position: usize) -> bool {
        let is_bracket = self
            .at(position)
            .is_some_and(|token| token.starts_with('['));
        is_bracket
            && position
                .checked_sub(1)
                .is_some_and(|before| self.is_name(before))
    }

    /// Whether a cell, or a line beside a `:` as in `A:A`, stands there.
    fn is_reference(&self, position: usize) -> bool {
        match self.area_end(position) {
            Some(AreaEnd::Cell { .. }) => true,
            Some(AreaEnd::Column { .. } | AreaEnd::Row { .. }) => {
                let before = position.checked_sub(1).and_then(|index| self.at(index));
                before == Some(":") || self.at(position + 1) == Some(":")
            }
            None => false,
        }
    }

    fn area_end(&self, position: usize) -> Option<AreaEnd> {
        let is_call = self.at(position + 1) == Some("(");
        let end = self.at(position).and_then(AreaEnd::read);
        end.filter(|_| !is_call)
    }
}

/// The engine counts UTF-16 units, as JavaScript does.
#[derive(Default)]
struct Utf16Position {
    byte: usize,
    unit: u32,
}

impl Utf16Position {
    /// The byte of `unit`, which must not lie before the last one asked for.
    fn byte_of(&mut self, text: &str, unit: u32) -> usize {
        let rest = text.get(self.byte..).unwrap_or_default();
        for character in rest.chars() {
            if self.unit >= unit {
                break;
            }

            self.unit += u32_from_usize(character.len_utf16());
            self.byte += character.len_utf8();
        }

        self.byte
    }
}

#[cfg(test)]
mod tests;
