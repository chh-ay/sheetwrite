use crate::record::{Input, Record};

/// A length as XLSX files hold it, so that none is rounded: 12,700 to a point
/// and 9,525 to a CSS pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Emu(u64);

impl Emu {
    pub const ZERO: Self = Self(0);

    /// The largest coordinate that the file format has.
    pub const MAX: u64 = 27_273_042_316_900;

    #[must_use]
    pub fn new(length: u64) -> Option<Self> {
        (length <= Self::MAX).then_some(Self(length))
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl Record for Emu {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let length = input.whole_number().and_then(Self::new);
        input.checked(length, || Self::ZERO)
    }

    fn write(&self, out: &mut String) {
        out.push_str(&self.0.to_string());
    }
}
