//! Reads references such as `$B4`, `Data!C$1` and `$B$2:$B$5` for the tests of
//! this crate, which can't use the engine's parser. The name of a sheet is its id.

use sheetwrite_base::CellPos;
use sheetwrite_base::Row;

use super::FormulaReference;
use super::FormulaReferences;
use super::FormulaSheetNames;
use super::ReferenceEnd;
use super::ReferenceLines;
use crate::ids::SheetId;
use crate::sheet_name::SheetName;

pub(crate) struct A1Text;

impl FormulaReferences for A1Text {
    fn with_references(
        &self,
        formula: &str,
        replace: &mut dyn FnMut(FormulaReference) -> Option<FormulaReference>,
    ) -> String {
        let mut out = String::new();
        let mut rest = formula;
        while !rest.is_empty() {
            let word_end = rest
                .find(|character: char| !is_of_reference(character))
                .unwrap_or(rest.len());
            let (word, after_word) = rest.split_at(word_end.max(1));

            match read(word).filter(|_| !after_word.starts_with('(')) {
                Some(reference) => match replace(reference.clone()) {
                    Some(after) if after == reference => out.push_str(word),
                    Some(after) => out.push_str(&written(&after)),
                    None => out.push_str("#REF!"),
                },
                None => out.push_str(word),
            }

            rest = after_word;
        }

        out
    }

    fn sorted_formula(&self, formula: &str, from: Row, to: Row) -> String {
        let in_row = |row| CellPos { row, ..CellPos::A1 };
        self.with_references(formula, &mut |reference| {
            Some(reference.from_cell(in_row(from)).seen_from(in_row(to)))
        })
    }
}

impl FormulaSheetNames for A1Text {
    fn with_renamed_sheet(&self, formula: &str, earlier: &SheetName, name: &SheetName) -> String {
        let [before, after] = [earlier, name].map(|own| format!("{}!", own.as_str()));
        formula.replace(&before, &after)
    }

    fn without_sheet(&self, formula: &str, name: &SheetName) -> String {
        self.with_references(formula, &mut |reference| {
            let names_it = |own: &SheetId| own.as_str() == name.as_str();
            let is_gone = reference.sheet_id.as_ref().is_some_and(names_it);
            (!is_gone).then_some(reference)
        })
    }
}

const fn is_of_reference(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '$' | '!' | ':')
}

fn read(word: &str) -> Option<FormulaReference> {
    let (sheet, cells) = word
        .split_once('!')
        .map_or((None, word), |(sheet, cells)| (Some(sheet), cells));
    let (first, last) = cells.split_once(':').unwrap_or((cells, cells));
    let (first_column, first_row) = read_cell(first)?;
    let (last_column, last_row) = read_cell(last)?;

    Some(FormulaReference {
        sheet_id: match sheet {
            Some(name) => Some(SheetId::new(name)?),
            None => None,
        },
        rows: ReferenceLines {
            first: first_row,
            last: last_row,
        },
        columns: ReferenceLines {
            first: first_column,
            last: last_column,
        },
    })
}

fn read_cell(text: &str) -> Option<(ReferenceEnd, ReferenceEnd)> {
    let (column_is_relative, cell) = without_dollar(text);
    let letter_count = cell.bytes().take_while(u8::is_ascii_uppercase).count();
    let (letters, row_text) = cell.split_at(letter_count);
    let (row_is_relative, digits) = without_dollar(row_text);
    let row: u32 = digits.parse().ok()?;
    let column = letters
        .bytes()
        .fold(0, |count, letter| count * 26 + u32::from(letter - b'A') + 1);

    Some((
        ReferenceEnd {
            line: column.checked_sub(1)?,
            is_relative: column_is_relative,
        },
        ReferenceEnd {
            line: row.checked_sub(1)?,
            is_relative: row_is_relative,
        },
    ))
}

fn without_dollar(text: &str) -> (bool, &str) {
    text.strip_prefix('$')
        .map_or((true, text), |rest| (false, rest))
}

fn written(reference: &FormulaReference) -> String {
    let dollar = |end: ReferenceEnd| if end.is_relative { "" } else { "$" };
    let cell = |column: ReferenceEnd, row: ReferenceEnd| {
        let letters = column_letters(column.line);
        format!("{}{letters}{}{}", dollar(column), dollar(row), row.line + 1)
    };

    let first = cell(reference.columns.first, reference.rows.first);
    let last = cell(reference.columns.last, reference.rows.last);
    let cells = if first == last {
        first
    } else {
        format!("{first}:{last}")
    };

    match &reference.sheet_id {
        Some(sheet_id) => format!("{}!{cells}", sheet_id.as_str()),
        None => cells,
    }
}

fn column_letters(column: u32) -> String {
    let mut letters = String::new();
    let mut left = column + 1;
    while left > 0 {
        left -= 1;
        let letter = char::from_digit(left % 26 + 10, 36).unwrap();
        letters.insert(0, letter.to_ascii_uppercase());
        left /= 26;
    }

    letters
}
