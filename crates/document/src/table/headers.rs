//! The names of a table's columns, which are the texts of its header cells. No
//! two are the same, so Excel changes a text that is there already. Recorded in
//! Excel 16.0 (build 20625).

use std::collections::{BTreeMap, BTreeSet};

use sheetwrite_base::{name_key, NameKey};

use super::{Table, TableColumn, TableColumns};
use crate::column_id::ColumnId;
use crate::record::checked_text;
use crate::text_rules::is_within;
use crate::text_series::next_in_series;

/// Excel cuts a longer text off.
const HEADER_UNITS_MAX: usize = 255;
const NUMBER_DIGITS_MAX: usize = 10;

checked_text! {
    /// With its spaces and line breaks.
    HeaderText: |text: &str| !text.is_empty() && is_within(text, HEADER_UNITS_MAX)
}

/// The keys of the names in use. None becomes free again.
struct TakenNames {
    keys: BTreeSet<NameKey>,
    /// From where to count on, for each text with its first number.
    next_numbers: BTreeMap<(Box<str>, u32), u32>,
}

impl TakenNames {
    const fn new(keys: BTreeSet<NameKey>) -> Self {
        Self {
            keys,
            next_numbers: BTreeMap::new(),
        }
    }
    fn of<'c>(columns: impl IntoIterator<Item = &'c TableColumn>) -> Self {
        let names = columns
            .into_iter()
            .map(|column| name_key(column.name.as_str()));

        Self::new(names.collect())
    }

    fn take(&mut self, name: HeaderText) -> HeaderText {
        self.keys.insert(name_key(name.as_str()));
        name
    }

    fn free(&self, name: &str) -> Option<HeaderText> {
        let is_free = !self.keys.contains(&name_key(name));

        is_free.then(|| HeaderText::new(name)).flatten()
    }

    /// `H1` becomes `H12` when there is one already. A name that would get too
    /// long loses characters at its end.
    fn different_from(&mut self, name: &str) -> HeaderText {
        self.numbered(cut(name, HEADER_UNITS_MAX - NUMBER_DIGITS_MAX), 2)
    }

    /// For a text that can't be a name as it is.
    fn instead_of(&mut self, text: &str) -> HeaderText {
        if text.is_empty() {
            self.plain()
        } else {
            self.different_from(text)
        }
    }

    /// `Column1`, or the next number that is free.
    fn plain(&mut self) -> HeaderText {
        self.numbered("Column", 1)
    }

    fn numbered(&mut self, start: &str, first_number: u32) -> HeaderText {
        let counted = (Box::from(start), first_number);
        let number = self.next_numbers.entry(counted).or_insert(first_number);
        let mut name = format!("{start}{number}");
        while self.keys.contains(&name_key(&name)) {
            *number += 1;
            name = format!("{start}{number}");
        }

        HeaderText(name.into_boxed_str())
    }
}

/// Its longest start that has at most so many UTF-16 units.
fn cut(text: &str, units_max: usize) -> &str {
    let mut units = 0;
    let too_far = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > units_max
    });

    too_far.map_or(text, |(at, _)| &text[..at])
}

/// New columns go on from the header to their left, and from `last_number`.
pub(super) fn insert_columns(
    columns: &mut Vec<TableColumn>,
    at: usize,
    count: u32,
    last_number: &mut u32,
) {
    let mut taken = TakenNames::of(columns.iter());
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
        let new = from_left.unwrap_or_else(|| taken.plain());
        let name = taken.take(new);

        inserted.push(TableColumn {
            id: next_id(last_number),
            name: name.clone(),
            formula: None,
            hidden_total: None,
        });
        left = Some(name);
    }

    columns.splice(at..at, inserted);
}

impl TableColumns {
    /// Of two equal names, the second gets a number, and the same one each time.
    pub(super) fn renewed(&self, names: &[&str], mut last_number: u32) -> Option<Self> {
        let texts: Vec<_> = names
            .iter()
            .map(|name| cut(name, HEADER_UNITS_MAX))
            .collect();
        let own = self.as_slice().iter();
        let old_by_name: BTreeMap<_, _> = own
            .map(|column| (name_key(column.name.as_str()), column))
            .collect();

        let mut taken = TakenNames::new(texts.iter().map(|text| name_key(text)).collect());
        let mut used = TakenNames::new(BTreeSet::new());
        let renewed = texts.into_iter().map(|text| {
            let unused = used.free(text).unwrap_or_else(|| {
                let other = taken.instead_of(text);
                taken.take(other)
            });
            let name = used.take(unused);

            match old_by_name.get(&name_key(name.as_str())) {
                Some(&column) => TableColumn {
                    name,
                    ..column.clone()
                },
                None => TableColumn {
                    id: next_id(&mut last_number),
                    name,
                    formula: None,
                    hidden_total: None,
                },
            }
        });

        Self::new(renewed.collect())
    }
}

/// Every peer makes the same one.
fn next_id(last_number: &mut u32) -> ColumnId {
    *last_number += 1;
    ColumnId::numbered(*last_number)
}

fn name_columns(columns: &mut [TableColumn], typed: &[(usize, &str)]) {
    // Of two texts for one place, the later one counts.
    let last_orders: BTreeMap<_, _> = (0..)
        .zip(typed)
        .map(|(order, (position, _))| (*position, order))
        .collect();
    let others = columns.iter().enumerate();
    let mut taken = TakenNames::of(
        others.filter_map(|(at, column)| (!last_orders.contains_key(&at)).then_some(column)),
    );

    for (order, (position, whole)) in (0_usize..).zip(typed) {
        let counts = last_orders.get(position) == Some(&order);
        let Some(column) = columns.get_mut(*position).filter(|_| counts) else {
            continue;
        };

        let text = cut(whole, HEADER_UNITS_MAX);
        let name = taken.free(text).unwrap_or_else(|| taken.instead_of(text));
        column.name = taken.take(name);
    }
}

impl Table {
    /// The table after these texts were put into its header cells, by position
    /// from the left. A text that another column has gets a number, and an empty
    /// one becomes `Column1`: the cell must show the name that comes out. Of two
    /// texts for one cell, the later one counts.
    #[must_use]
    pub fn with_headers(&self, typed: &[(usize, &str)]) -> Self {
        let mut columns = self.columns.as_slice().to_vec();
        name_columns(&mut columns, typed);

        Self {
            columns: TableColumns::new(columns).unwrap_or_else(|| self.columns.clone()),
            ..self.clone()
        }
    }
}
