//! The names of a table's columns, which are the texts of its header cells. No
//! two are the same, so Excel changes a text that is there already. Recorded in
//! Excel 16.0 (build 20625).

use sheetwrite_base::name_key;

use super::series::next_in_series;
use super::{Table, TableColumn, TableColumns};
use crate::column_id::ColumnId;
use crate::record::checked_text;
use crate::text_rules::is_within;

/// Excel cuts a longer text off.
const HEADER_UNITS_MAX: usize = 255;
const NUMBER_DIGITS_MAX: usize = 10;

checked_text! {
    /// With its spaces and line breaks.
    HeaderText: |text: &str| !text.is_empty() && is_within(text, HEADER_UNITS_MAX)
}

/// The keys of the names in use.
struct TakenNames(Vec<String>);

impl TakenNames {
    fn of<'c>(columns: impl IntoIterator<Item = &'c TableColumn>) -> Self {
        let names = columns
            .into_iter()
            .map(|column| name_key(column.name.as_str()));

        Self(names.collect())
    }

    fn take(&mut self, name: HeaderText) -> HeaderText {
        self.0.push(name_key(name.as_str()));
        name
    }

    fn free(&self, name: &str) -> Option<HeaderText> {
        let own = name_key(name);
        let is_free = !self.0.contains(&own);

        is_free.then(|| HeaderText::new(name)).flatten()
    }

    /// `H1` becomes `H12` when there is one already. A name that would get too
    /// long loses characters at its end.
    fn different_from(&self, name: &str) -> HeaderText {
        self.numbered(cut(name, HEADER_UNITS_MAX - NUMBER_DIGITS_MAX), 2)
    }

    /// `Column1`, or the next number that is free.
    fn plain(&self) -> HeaderText {
        self.numbered("Column", 1)
    }

    fn numbered(&self, start: &str, first_number: u32) -> HeaderText {
        let start_in_use = name_key(start);
        let in_use = self.0.iter().filter_map(|name| {
            let number = name.strip_prefix(&start_in_use)?;
            number
                .parse()
                .ok()
                .filter(|_| !number.starts_with(['0', '+']))
        });
        let mut numbers: Vec<u32> = in_use.collect();
        numbers.sort_unstable();

        let mut free = first_number;
        for number in numbers {
            if number == free {
                free += 1;
            }
        }

        HeaderText(format!("{start}{free}").into_boxed_str())
    }
}

/// Its longest start that has at most so many UTF-16 units.
fn cut(text: &str, units_max: usize) -> &str {
    let mut units = 0;
    let too_far = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > units_max
    });

    too_far.and_then(|(at, _)| text.get(..at)).unwrap_or(text)
}

/// New columns go on from the header to their left.
pub(super) fn insert_columns(columns: &mut Vec<TableColumn>, at: usize, count: u32) {
    let mut taken = TakenNames::of(columns.iter());
    let mut next_id = columns.len();

    let mut left = at
        .checked_sub(1)
        .and_then(|position| columns.get(position))
        .map(|column| column.name.clone());
    let mut inserted = Vec::new();
    for _ in 0..count {
        let from_left = left.as_ref().and_then(|before| {
            let next = next_in_series(before.as_str())?;
            let free = taken.free(&next);
            Some(free.unwrap_or_else(|| taken.different_from(before.as_str())))
        });
        let name = taken.take(from_left.unwrap_or_else(|| taken.plain()));

        inserted.push(TableColumn {
            id: free_id(columns, &mut next_id),
            name: name.clone(),
            total: None,
        });
        left = Some(name);
    }

    columns.splice(at..at, inserted);
}

/// Every peer makes the same one.
fn free_id(columns: &[TableColumn], last_number: &mut usize) -> ColumnId {
    loop {
        *last_number += 1;
        let id = ColumnId::numbered(*last_number);
        if columns.iter().all(|column| column.id != id) {
            return id;
        }
    }
}

/// The names of a saved table's columns after its header cells: each text with the
/// position of its column. `None` when the names can't be those of a table.
#[must_use]
pub fn names_from_headers(names: &[String], typed: &[(usize, &str)]) -> Option<Vec<HeaderText>> {
    let named = (0..).zip(names).map(|(position, name)| {
        Some(TableColumn {
            id: ColumnId::numbered(position),
            name: HeaderText::new(name)?,
            total: None,
        })
    });
    let mut columns = named.collect::<Option<Vec<_>>>()?;
    name_columns(&mut columns, typed);

    Some(columns.into_iter().map(|column| column.name).collect())
}

fn name_columns(columns: &mut [TableColumn], typed: &[(usize, &str)]) {
    let is_typed = |position| typed.iter().any(|(other, _)| *other == position);
    let others = columns.iter().enumerate();
    let mut taken =
        TakenNames::of(others.filter_map(|(at, column)| (!is_typed(at)).then_some(column)));

    for (order, (position, whole)) in typed.iter().enumerate() {
        let is_replaced = typed
            .iter()
            .skip(order + 1)
            .any(|(later, _)| later == position);
        let Some(column) = columns.get_mut(*position).filter(|_| !is_replaced) else {
            continue;
        };

        let text = cut(whole, HEADER_UNITS_MAX);
        let name = if text.is_empty() {
            taken.plain()
        } else {
            taken
                .free(text)
                .unwrap_or_else(|| taken.different_from(text))
        };
        column.name = taken.take(name);
    }
}

impl Table {
    /// The table after these texts were put into its header cells, by position
    /// from the left. A text that another column has gets a number, and an empty
    /// one becomes `Column1`: the cell must show the name that comes out. Of two
    /// texts for one cell, the later one counts.
    pub(crate) fn with_headers(&self, typed: &[(usize, &str)]) -> Self {
        let mut columns = self.columns.as_slice().to_vec();
        name_columns(&mut columns, typed);

        Self {
            columns: TableColumns::new(columns).unwrap_or_else(|| self.columns.clone()),
            ..self.clone()
        }
    }
}
