use std::rc::Rc;

use rustc_hash::FxHashSet;
use sheetwrite_base::number_conversion::{f64_from_i64, usize_from_u32};

use crate::data_model::StoredColumnType;

/// The rows of a stored table's column as Excel's data model packs them: a number per row, and
/// each distinct value once.
#[derive(Debug, Clone, PartialEq)]
pub struct PackedColumn {
    column_type: StoredColumnType,
    ids: Box<[i32]>,
    values: PackedValues,
}

/// What the number of a row stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum PackedValues {
    /// [`PackedColumn::FIRST_ID`] is the first text.
    Texts(Box<[Rc<str>]>),
    /// [`PackedColumn::FIRST_ID`] is the first number.
    Numbers(Box<[f64]>),
    /// [`PackedColumn::FIRST_ID`] is the first number, and `units` of it are one. A file keeps
    /// whole numbers here that no `f64` has.
    Longs { numbers: Box<[i64]>, units: u32 },
    /// `id` is `(id + base) / magnitude`.
    Scaled { base: i64, magnitude: f64 },
}

impl StoredColumnType {
    /// How many of the whole numbers that Excel stores for such a column are one. `None` if it
    /// stores texts or decimal numbers.
    #[must_use]
    pub const fn units(self) -> Option<u32> {
        match self {
            Self::WholeNumber | Self::Logical => Some(1),
            Self::Currency => Some(10_000),
            Self::Text | Self::Decimal | Self::Date => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PackedValue<'a> {
    Blank,
    Text(&'a Rc<str>),
    Number(f64),
    Logical(bool),
}

impl PackedColumn {
    /// Excel writes a blank as 2 ([MS-XLDM] 2.3.2.1); all below this one read as blank.
    pub const FIRST_ID: i32 = 3;

    /// `None` if a row names a value that isn't there, or the scale isn't one.
    #[must_use]
    pub fn new(column_type: StoredColumnType, ids: Vec<i32>, values: PackedValues) -> Option<Self> {
        let fits = match &values {
            PackedValues::Texts(texts) => ids_fit(&ids, texts.len()),
            PackedValues::Numbers(numbers) => ids_fit(&ids, numbers.len()),
            PackedValues::Longs { numbers, units } => *units != 0 && ids_fit(&ids, numbers.len()),
            PackedValues::Scaled { base, magnitude } => {
                base.checked_add(i64::from(i32::MAX)).is_some()
                    && magnitude.is_finite()
                    && *magnitude != 0.0
            }
        };

        fits.then(|| Self {
            column_type,
            ids: ids.into(),
            values,
        })
    }

    #[must_use]
    pub const fn column_type(&self) -> StoredColumnType {
        self.column_type
    }

    /// The same numbers under another type of numbers. Texts stay texts.
    #[must_use]
    pub fn with_number_type(self, column_type: StoredColumnType) -> Self {
        match self.values {
            PackedValues::Texts(_) => self,
            PackedValues::Numbers(_) | PackedValues::Longs { .. } | PackedValues::Scaled { .. } => {
                Self {
                    column_type,
                    ..self
                }
            }
        }
    }

    /// One for each row, in Excel's storage order.
    #[must_use]
    pub const fn ids(&self) -> &[i32] {
        &self.ids
    }

    #[must_use]
    pub const fn values(&self) -> &PackedValues {
        &self.values
    }

    /// Blank past the last row.
    #[inline]
    #[must_use]
    pub fn value(&self, row: u32) -> PackedValue<'_> {
        match self.ids.get(usize_from_u32(row)) {
            Some(id) => self.value_of(*id),
            None => PackedValue::Blank,
        }
    }

    /// In the order in which the rows have them. A text in another case is another value.
    pub fn distinct_values(&self) -> impl Iterator<Item = PackedValue<'_>> {
        let mut known = FxHashSet::default();
        let new = self.ids.iter().filter(move |id| known.insert(**id));
        new.map(|id| self.value_of(*id))
    }

    /// What the number of a row stands for. Blank if it stands for nothing.
    #[inline]
    #[must_use]
    pub fn value_of(&self, id: i32) -> PackedValue<'_> {
        let Some(index) = index_of(id) else {
            return PackedValue::Blank;
        };

        let number = match &self.values {
            PackedValues::Texts(texts) => {
                return texts
                    .get(index)
                    .map_or(PackedValue::Blank, PackedValue::Text);
            }
            PackedValues::Numbers(numbers) => match numbers.get(index) {
                Some(number) => *number,
                None => return PackedValue::Blank,
            },
            PackedValues::Longs { numbers, units } => match numbers.get(index) {
                Some(number) => f64_from_i64(*number) / f64::from(*units),
                None => return PackedValue::Blank,
            },
            PackedValues::Scaled { base, magnitude } => {
                f64_from_i64(i64::from(id) + base) / magnitude
            }
        };
        match self.column_type {
            StoredColumnType::Logical => PackedValue::Logical(number != 0.0),
            StoredColumnType::Text
            | StoredColumnType::WholeNumber
            | StoredColumnType::Decimal
            | StoredColumnType::Currency
            | StoredColumnType::Date => PackedValue::Number(number),
        }
    }
}

fn index_of(id: i32) -> Option<usize> {
    usize::try_from(id.checked_sub(PackedColumn::FIRST_ID)?).ok()
}

fn ids_fit(ids: &[i32], value_count: usize) -> bool {
    ids.iter()
        .all(|id| index_of(*id).is_none_or(|index| index < value_count))
}
