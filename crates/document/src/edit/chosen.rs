use crate::record::{Input, Record};

/// Written as `true`, for a choice that needs no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chosen;

impl Record for Chosen {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let is_chosen = bool::read(input);
        input.checked(is_chosen.then_some(Self), || Self)
    }

    fn write(&self, out: &mut String) {
        out.push_str("true");
    }
}
