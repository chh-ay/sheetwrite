use std::hash::{Hash, Hasher};

/// A number in the key of a hash map. Equal numbers are one key, `-0` and `0`
/// too.
///
/// It hashes as bytes, which `FxHasher` mixes. A `u64` it only adds and
/// multiplies, and the floats of small whole numbers differ in their highest
/// bits alone, so 100,000 rows of such numbers would share 4,096 hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberKey(u64);

impl NumberKey {
    #[must_use]
    pub const fn of(number: f64) -> Self {
        Self(if number == 0.0 { 0 } else { number.to_bits() })
    }
}

impl Hash for NumberKey {
    #[inline]
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write(&self.0.to_le_bytes());
    }
}
