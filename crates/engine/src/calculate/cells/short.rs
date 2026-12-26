use crate::value::types::Value;

/// The values of a short array, row by row. One value needs no memory of its
/// own: most formulas with an array end in one.
#[derive(Clone)]
pub(super) enum ShortValues {
    One(Value),
    Many(Vec<Value>),
}

impl ShortValues {
    pub(super) const fn as_slice(&self) -> &[Value] {
        match self {
            Self::One(value) => std::slice::from_ref(value),
            Self::Many(values) => values.as_slice(),
        }
    }

    pub(super) const fn as_mut_slice(&mut self) -> &mut [Value] {
        match self {
            Self::One(value) => std::slice::from_mut(value),
            Self::Many(values) => values.as_mut_slice(),
        }
    }
}

impl From<Vec<Value>> for ShortValues {
    fn from(values: Vec<Value>) -> Self {
        Self::Many(values)
    }
}
