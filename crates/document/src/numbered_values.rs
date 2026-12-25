//! Values that many cells or lines share. Each of those holds only a number.

use rustc_hash::FxHashMap;
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};

use crate::record::{to_json, Record};

/// Equal values have one number, so neighbours that are alike join into one run. The
/// first number is 1; what 0 means is up to the owner of the list.
#[derive(Clone, Debug)]
pub(crate) struct NumberedValues<T> {
    listed: Vec<T>,
    /// By a value's text: equal values are written alike.
    numbers: FxHashMap<Box<str>, u32>,
}

impl<T> Default for NumberedValues<T> {
    fn default() -> Self {
        Self {
            listed: Vec::new(),
            numbers: FxHashMap::default(),
        }
    }
}

impl<T> NumberedValues<T> {
    pub(crate) fn get(&self, number: u32) -> Option<&T> {
        self.listed.get(usize_from_u32(number).checked_sub(1)?)
    }

    /// In the order of their numbers.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &T> {
        self.listed.iter()
    }

    pub(crate) const fn count(&self) -> usize {
        self.listed.len()
    }
}

/// With up to this many values, comparing with each is quicker than writing one as text.
const FEW_VALUES: usize = 8;

impl<T: Record + PartialEq> NumberedValues<T> {
    pub(crate) fn number_of(&mut self, value: T) -> u32 {
        if self.listed.len() <= FEW_VALUES {
            if let Some(place) = self.listed.iter().position(|known| *known == value) {
                return u32_from_usize(place + 1);
            }
        }

        let text = to_json(&value);
        if let Some(known) = self.numbers.get(text.as_str()) {
            return *known;
        }

        self.listed.push(value);
        let number = u32_from_usize(self.listed.len());
        self.numbers.insert(text.into(), number);
        number
    }

    /// From now on, `number` means this value.
    pub(crate) fn replace(&mut self, number: u32, value: T) {
        let place = usize_from_u32(number).checked_sub(1);
        let Some(listed) = place.and_then(|index| self.listed.get_mut(index)) else {
            return;
        };

        self.numbers.remove(to_json(listed).as_str());
        self.numbers.insert(to_json(&value).into(), number);
        *listed = value;
    }
}
