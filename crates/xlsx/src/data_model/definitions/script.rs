//! The script of a data model. Each measure is a statement `CREATE MEASURE 'Table'[Name]=…;`.

use super::{leave_out, FormulaDefinition, LeftOut, LeftOuts};

/// They stand in every script.
const USUAL: [&str; 3] = [
    "CALCULATE",
    "CREATE MEMBER CURRENTCUBE.Measures.[__",
    "ALTER CUBE CURRENTCUBE UPDATE DIMENSION Measures",
];

pub(super) fn read_script(
    script: &str,
    measures: &mut Vec<FormulaDefinition>,
    left_out: &mut LeftOuts,
) {
    let mut rest = after_space(script);
    while !rest.is_empty() {
        let end = statement_end(rest);
        let statement = rest[..end].trim();
        rest = after_space(rest[end..].trim_start_matches(';'));

        match statement.strip_prefix("CREATE MEASURE") {
            Some(definition) => match read_measure(definition.trim_start()) {
                Some(Defined::ByPerson(measure)) => measures.push(measure),
                Some(Defined::ByPivot) => {}
                None => leave_out(left_out, unread(statement)),
            },
            None if USUAL.iter().any(|usual| statement.starts_with(usual)) => {}
            None => leave_out(left_out, unread(statement)),
        }
    }
}

fn unread(statement: &str) -> LeftOut {
    let words: Vec<&str> = statement.split_whitespace().take(2).collect();
    LeftOut::Statement(words.join(" "))
}

enum Defined {
    ByPerson(FormulaDefinition),
    /// `[Model].'Table'[Sum of Amount]`, for a value field.
    ByPivot,
}

fn read_measure(definition: &str) -> Option<Defined> {
    if definition.starts_with("[Model].") {
        return Some(Defined::ByPivot);
    }

    let (table, after_table) = if definition.starts_with('\'') {
        enclosed(definition, '\'')?
    } else {
        let end = definition.find('[')?;
        (definition[..end].to_owned(), &definition[end..])
    };
    let (name, after_name) = enclosed(after_table, ']')?;
    let formula = after_name.trim_start().strip_prefix('=')?.trim();
    (!formula.is_empty()).then(|| {
        Defined::ByPerson(FormulaDefinition {
            table,
            name,
            formula: formula.to_owned(),
        })
    })
}

/// Takes a name with the quote or bracket around it, which is doubled inside, and gives what comes
/// after it.
fn enclosed(text: &str, close: char) -> Option<(String, &str)> {
    let mut name = String::new();
    let mut letters = text.char_indices().skip(1).peekable();
    while let Some((at, letter)) = letters.next() {
        if letter != close {
            name.push(letter);
        } else if letters.next_if(|(_, next)| *next == close).is_some() {
            name.push(close);
        } else {
            return Some((name, &text[at + 1..]));
        }
    }
    None
}

/// The place of the `;` that ends a statement, and not one in a text, a name or a comment.
fn statement_end(script: &str) -> usize {
    let mut at = 0;
    while let Some(letter) = script[at..].chars().next() {
        let rest = &script[at..];
        at += match letter {
            ';' => return at,
            '"' | '\'' => enclosed_length(rest, letter),
            '[' => enclosed_length(rest, ']'),
            _ => comment_length(rest).unwrap_or_else(|| letter.len_utf8()),
        };
    }
    script.len()
}

fn enclosed_length(text: &str, close: char) -> usize {
    enclosed(text, close).map_or(text.len(), |(_, after)| text.len() - after.len())
}

fn comment_length(text: &str) -> Option<usize> {
    if text.starts_with("--") || text.starts_with("//") {
        Some(text.find('\n').unwrap_or(text.len()))
    } else if text.starts_with("/*") {
        Some(text.find("*/").map_or(text.len(), |at| at + 2))
    } else {
        None
    }
}

fn after_space(script: &str) -> &str {
    let mut rest = script.trim_start();
    while let Some(length) = comment_length(rest) {
        rest = rest[length..].trim_start();
    }
    rest
}
