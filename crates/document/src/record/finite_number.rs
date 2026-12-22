use super::{Input, Record};

/// JSON has no way to write infinity or "not a number".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FiniteNumber(f64);

/// Every finite number equals itself.
impl Eq for FiniteNumber {}

impl FiniteNumber {
    #[must_use]
    pub fn new(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self(value))
    }

    #[must_use]
    pub const fn value(self) -> f64 {
        self.0
    }
}

impl Record for FiniteNumber {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let read = input.json.number();
        let value = input.or_refuse(read);

        Self::new(value).unwrap_or_else(|| {
            input.refuse();
            Self(0.0)
        })
    }

    fn write(&self, out: &mut String) {
        out.push_str(&self.0.to_string());
    }
}
