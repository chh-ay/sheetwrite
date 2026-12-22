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

    /// The names of the functions it calls, with a name for each call. A variable of `LET` may be
    /// called too, but is no function of its own.
    pub(crate) fn calls(&self) -> impl Iterator<Item = &'a str> + '_ {
        let variables = self.variables();
        let positions = 0..self.0.len();
        positions
            .filter(|position| self.is_name(*position) && self.at(position + 1) == Some("("))
            .filter_map(move |position| {
                let name = self.at(position)?;
                let is_variable = variables.iter().any(|known| known.is_meant(name, position));
                (!is_variable).then_some(name)
            })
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

    /// The names that aren't cells, calls, sheets or variables of `LET` and `LAMBDA`.
    pub(crate) fn bare_names(&self) -> impl Iterator<Item = BareName<'a>> + '_ {
        let variables = self.variables();
        let positions = 0..self.0.len();
        positions
            .filter(|position| self.is_name(*position) && !self.is_reference(*position))
            .filter(|position| !matches!(self.at(position + 1), Some("(" | "!")))
            .filter(|position| !self.is_column_of_table(*position))
            .filter_map(move |position| {
                let name = self.at(position)?;
                let is_variable = variables.iter().any(|known| known.is_meant(name, position));
                (!is_variable).then(|| BareName {
                    name,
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

    fn variables(&self) -> Vec<Variable<'a>> {
        let mut variables: Vec<Variable<'a>> = Vec::new();
        let mut open: Vec<OpenBracket> = Vec::new();

        for (position, token) in self.0.iter().enumerate() {
            match *token {
                "(" => {
                    let function = position.checked_sub(1).and_then(|before| self.at(before));
                    let declaring = Declaring::of(function);
                    open.push(OpenBracket::of(declaring, variables.len()));
                }
                "{" => open.push(OpenBracket::of(Declaring::Nothing, variables.len())),
                ")" | "}" => {
                    let closed = open
                        .pop()
                        .map_or(variables.len(), |bracket| bracket.first_variable);
                    let ended = variables.iter_mut().skip(closed);
                    ended.for_each(|variable| variable.end = variable.end.min(position));
                }
                "," => open
                    .iter_mut()
                    .rev()
                    .take(1)
                    .for_each(OpenBracket::pass_comma),
                name if self.is_whole_argument(position)
                    && open.last().is_some_and(OpenBracket::declares_here) =>
                {
                    variables.push(Variable {
                        name,
                        start: position,
                        end: self.0.len(),
                    });
                }
                _ => {}
            }
        }

        variables
    }

    /// Whether the token is an argument by itself, with another one after it.
    fn is_whole_argument(&self, position: usize) -> bool {
        let before = position.checked_sub(1).and_then(|index| self.at(index));
        matches!(before, Some("(" | ",")) && self.at(position + 1) == Some(",")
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

/// A name that `LET` or `LAMBDA` declares, and the tokens between which it is known.
#[derive(Debug)]
struct Variable<'a> {
    name: &'a str,
    start: usize,
    end: usize,
}

impl Variable<'_> {
    fn is_meant(&self, name: &str, position: usize) -> bool {
        (self.start..self.end).contains(&position)
            && self.name.to_lowercase() == name.to_lowercase()
    }
}

#[derive(Debug)]
struct OpenBracket {
    declaring: Declaring,
    comma_count: u32,
    /// How many variables there were before it.
    first_variable: usize,
}

impl OpenBracket {
    const fn of(declaring: Declaring, first_variable: usize) -> Self {
        Self {
            declaring,
            comma_count: 0,
            first_variable,
        }
    }

    const fn pass_comma(&mut self) {
        self.comma_count += 1;
    }

    const fn declares_here(&self) -> bool {
        match self.declaring {
            Declaring::EveryOther => self.comma_count.is_multiple_of(2),
            Declaring::Every => true,
            Declaring::Nothing => false,
        }
    }
}

/// Which arguments of a call can be the names of variables, all but the last.
#[derive(Clone, Copy, Debug)]
enum Declaring {
    Nothing,
    /// `LET(name, value, name, value, result)`
    EveryOther,
    /// `LAMBDA(name, name, result)`
    Every,
}

impl Declaring {
    const fn of(function: Option<&str>) -> Self {
        match function {
            Some(name) if name.eq_ignore_ascii_case("LET") => Self::EveryOther,
            Some(name) if name.eq_ignore_ascii_case("LAMBDA") => Self::Every,
            Some(_) | None => Self::Nothing,
        }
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
