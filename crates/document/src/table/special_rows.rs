//! The header and the totals row of a table, shown and hidden.

#[cfg(test)]
mod tests;

use sheetwrite_base::{Area, CellPos, Row};

use super::{ColumnTotal, Table, TableColumn, TableColumns, TotalsFunction};
use crate::record::Choice;
use crate::short_text::ShortText;

impl Table {
    /// With a totals row right below its cells, which says itself what it shows.
    pub(crate) fn with_totals_row(&self) -> Option<Self> {
        let (first, last) = (self.area.first(), self.area.last());
        let shown = self.with_hidden_totals(self.columns.as_slice().iter().map(|_| None))?;

        Some(Self {
            area: Area::new(first, row_after(last)?),
            has_totals: true,
            had_totals: false,
            ..shown
        })
    }

    /// Without its last row, whose cells showed `totals`.
    pub(crate) fn without_totals_row(&self, totals: Vec<Option<ColumnTotal>>) -> Option<Self> {
        let (first, last) = (self.area.first(), self.area.last());
        let hidden = self.with_hidden_totals(totals.into_iter())?;

        Some(Self {
            area: Area::new(first, row_before(last)?),
            has_totals: false,
            had_totals: true,
            ..hidden
        })
    }

    /// With a header in the row above its cells.
    pub(crate) fn with_header_row(&self) -> Option<Self> {
        Some(Self {
            area: Area::new(row_before(self.area.first())?, self.area.last()),
            hides_header: false,
            ..self.clone()
        })
    }

    /// Without its first row, and so without the filter that has its buttons there.
    pub(crate) fn without_header_row(&self) -> Option<Self> {
        Some(Self {
            area: Area::new(row_after(self.area.first())?, self.area.last()),
            hides_header: true,
            filter: None,
            ..self.clone()
        })
    }

    /// What the totals row showed before it was hidden. `None` if there never was one.
    pub(crate) fn hidden_totals(&self) -> Option<Vec<Option<ColumnTotal>>> {
        let columns = self.columns.as_slice().iter();
        let hidden: Vec<_> = columns.map(|column| column.hidden_total.clone()).collect();
        (self.had_totals || hidden.iter().any(Option::is_some)).then_some(hidden)
    }

    /// What Excel begins with.
    pub(crate) fn first_totals(&self, last_holds_numbers: bool) -> Vec<Option<ColumnTotal>> {
        let mut totals = vec![None; self.columns.as_slice().len()];
        if let Some(first) = totals.first_mut() {
            *first = ShortText::new("Total").map(ColumnTotal::Label);
        }
        if let Some(last) = totals.last_mut() {
            *last = Some(ColumnTotal::Function(if last_holds_numbers {
                TotalsFunction::Sum
            } else {
                TotalsFunction::Count
            }));
        }
        totals
    }

    fn with_hidden_totals(
        &self,
        totals: impl Iterator<Item = Option<ColumnTotal>>,
    ) -> Option<Self> {
        let columns = self.columns.as_slice().iter().zip(totals);
        let changed = columns.map(|(column, hidden_total)| TableColumn {
            hidden_total,
            ..column.clone()
        });

        Some(Self {
            columns: TableColumns::new(changed.collect())?,
            ..self.clone()
        })
    }
}

impl TotalsFunction {
    /// The formula that Excel writes for it into a totals row, without `=`.
    #[must_use]
    pub fn formula(self, table_name: &str, column_name: &str) -> String {
        let number = self.subtotal_number();
        let column = column_in_reference(column_name);
        format!("SUBTOTAL({number},{table_name}[{column}])")
    }

    /// The one whose formula this is, for the same table and column. `None` for any other
    /// formula, also for one that gives the same result.
    #[must_use]
    pub fn of_formula(formula: &str, table_name: &str, column_name: &str) -> Option<Self> {
        let call = formula.strip_prefix("SUBTOTAL(")?.strip_suffix(')')?;
        let (number, reference) = call.split_once(',')?;
        let column = in_brackets(reference.strip_prefix(table_name)?)?;
        if !names_column(column, column_name) {
            return None;
        }

        let mut functions = Self::ALL.iter().copied();
        functions.find(|function| function.subtotal_number() == number)
    }

    /// How `SUBTOTAL` knows it: the numbers that leave out every hidden row.
    const fn subtotal_number(self) -> &'static str {
        match self {
            Self::Average => "101",
            Self::CountNumbers => "102",
            Self::Count => "103",
            Self::Greatest => "104",
            Self::Least => "105",
            Self::Deviation => "107",
            Self::Sum => "109",
            Self::Variance => "110",
        }
    }
}

/// Formulas put `'` before these characters of a column's name, and brackets of its own
/// around a name with a space at either end.
fn column_in_reference(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for character in name.chars() {
        if matches!(character, '[' | ']' | '#' | '\'' | '@') {
            escaped.push('\'');
        }
        escaped.push(character);
    }

    if name.starts_with(' ') || name.ends_with(' ') {
        format!("[{escaped}]")
    } else {
        escaped
    }
}

/// Files leave `@` without an escape, so the name is compared and not its spelling.
fn names_column(written: &str, name: &str) -> bool {
    let mut read = String::with_capacity(written.len());
    let mut characters = in_brackets(written).unwrap_or(written).chars();
    while let Some(character) = characters.next() {
        match character {
            '\'' => match characters.next() {
                Some(escaped) => read.push(escaped),
                None => return false,
            },
            '[' | ']' | '#' => return false,
            plain => read.push(plain),
        }
    }

    read == name
}

fn in_brackets(text: &str) -> Option<&str> {
    text.strip_prefix('[')?.strip_suffix(']')
}

fn row_after(cell: CellPos) -> Option<CellPos> {
    let row = Row::new(cell.row.index().checked_add(1)?)?;
    Some(CellPos { row, ..cell })
}

fn row_before(cell: CellPos) -> Option<CellPos> {
    let row = Row::new(cell.row.index().checked_sub(1)?)?;
    Some(CellPos { row, ..cell })
}
