use crate::record::{Input, Record};

/// A higher one is drawn over a lower one, for all floating objects of a sheet
/// together. Equal ones are drawn in the order of their ids, so that every peer
/// sees the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Layer(pub i32);

impl Record for Layer {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let number = input.whole_number();
        Self(input.checked(number, || 0))
    }

    fn write(&self, out: &mut String) {
        out.push_str(&self.0.to_string());
    }
}
