//! The script of a data model. Each measure is a statement `CREATE MEASURE 'Table'[Name]=…;`.

pub(in crate::data_model) mod change;

use std::ops::Range;

use super::{leave_out, FormulaDefinition, LeftOut, LeftOuts};

const CREATE_MEASURE: &str = "CREATE MEASURE";
const CREATE_KPI: &str = "CREATE KPI";
/// Stands before the table of a measure that a pivot made for a value field, as in
/// `[Model].'Table'[Sum of Amount]`.
pub(super) const MODEL: &str = "[Model].";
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
    let mut helpers = Vec::new();
    for place in statements(script) {
        let statement = &script[place];
        match statement.strip_prefix(CREATE_MEASURE) {
            Some(definition) => match read_measure(definition.trim_start()) {
                Some(Defined::ByPerson(measure)) => measures.push(measure),
                Some(Defined::ByPivot(_)) => {}
                None => leave_out(left_out, unread(statement)),
            },
            None if USUAL.iter().any(|usual| statement.starts_with(usual)) => {}
            None => {
                if statement.starts_with(CREATE_KPI) {
                    helpers.extend(helpers_of_kpi(statement));
                }
                leave_out(left_out, unread(statement));
            }
        }
    }

    let (own, others): (Vec<_>, Vec<_>) = std::mem::take(measures)
        .into_iter()
        .partition(|measure| helpers.contains(&measure.name));
    let is_used = |measure: &FormulaDefinition| {
        let name = dax_column(&measure.name);
        others.iter().any(|one| one.formula.contains(&name))
    };
    let used: Vec<_> = own.into_iter().filter(is_used).collect();
    measures.extend(others);
    measures.extend(used);
}

/// The hidden measures that Excel makes for a KPI, such as `_Total Goal` in `CREATE KPI
/// CURRENTCUBE.[Total] AS Measures.[Total], GOAL = Measures.[_Total Goal]`.
fn helpers_of_kpi(statement: &str) -> Vec<String> {
    let named = statement.split("Measures.").skip(1);
    named
        .filter_map(|rest| rest.starts_with("[_").then(|| enclosed(rest, ']'))?)
        .map(|(name, _)| name)
        .collect()
}

fn unread(statement: &str) -> LeftOut {
    let words: Vec<&str> = statement.split_whitespace().take(2).collect();
    LeftOut::Statement(words.join(" "))
}

enum Defined {
    ByPerson(FormulaDefinition),
    /// The name that Excel gave it.
    ByPivot(String),
}

/// `table` is as [`dax_table`] writes it.
pub(super) fn create_measure(table: &str, name: &str, formula: &str) -> String {
    format!("{};\n", measure_statement(table, name, formula))
}

fn measure_statement(table: &str, name: &str, formula: &str) -> String {
    format!("{CREATE_MEASURE} {table}{}={formula}", dax_column(name))
}

/// `'It''s'`
pub(super) fn dax_table(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}

/// `[a]]b]`, for a column or a measure.
pub(super) fn dax_column(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

fn read_measure(definition: &str) -> Option<Defined> {
    if let Some(of_model) = definition.strip_prefix(MODEL) {
        return read_named(of_model).map(|(measure, _)| Defined::ByPivot(measure.name));
    }

    let (measure, after_name) = read_named(definition)?;
    let formula = after_name.trim_start().strip_prefix('=')?.trim();
    (!formula.is_empty()).then(|| {
        Defined::ByPerson(FormulaDefinition {
            formula: formula.to_owned(),
            ..measure
        })
    })
}

/// The table and the name of a measure, and what comes after them.
fn read_named(definition: &str) -> Option<(FormulaDefinition, &str)> {
    let (table, after_table) = if definition.starts_with('\'') {
        enclosed(definition, '\'')?
    } else {
        let end = definition.find('[')?;
        (definition[..end].to_owned(), &definition[end..])
    };
    let (name, after_name) = enclosed(after_table, ']')?;
    let measure = FormulaDefinition {
        table,
        name,
        formula: String::new(),
    };
    Some((measure, after_name))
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

/// The places of all statements, without comments before them and the `;` behind them.
fn statements(script: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = after_space(script[at..].trim_start_matches(';'));
        if rest.is_empty() {
            return None;
        }

        let start = script.len() - rest.len();
        let end = start + statement_end(rest);
        at = end;
        Some(start..start + script[start..end].trim_end().len())
    })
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
