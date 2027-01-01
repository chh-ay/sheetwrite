use sheetwrite_base::number_conversion::excel_integer;

use super::{Input, Record};

impl Input<'_, '_> {
    pub(crate) fn number(&mut self) -> f64 {
        let read = self.json.number();
        let number = self.or_refuse(read);
        self.checked(number.is_finite().then_some(number), || 0.0)
    }

    /// `None` for a number with a fraction or one that `T` can't hold.
    pub(crate) fn whole_number<T: TryFrom<i64>>(&mut self) -> Option<T> {
        T::try_from(self.integer()?).ok()
    }

    /// Exists once, not again for each type of number.
    #[inline(never)]
    fn integer(&mut self) -> Option<i64> {
        let number = self.number();
        if number.fract() != 0.0 {
            return None;
        }

        excel_integer(number).ok()
    }
}

pub(crate) fn write_number(out: &mut String, number: f64) {
    out.push_str(&number.to_string());
}

/// Rust's formatting of `f64` is 6 KB of WebAssembly that whole numbers don't
/// need.
pub(crate) fn write_whole_number(out: &mut String, number: i64) {
    out.push_str(&number.to_string());
}

impl Record for u8 {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let number = input.whole_number();
        input.checked(number, || 0)
    }

    fn write(&self, out: &mut String) {
        write_whole_number(out, i64::from(*self));
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "number".to_owned()
    }
}

impl Record for u32 {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let number = input.whole_number();
        input.checked(number, || 0)
    }

    fn write(&self, out: &mut String) {
        write_whole_number(out, i64::from(*self));
    }

    #[cfg(test)]
    fn typescript(_types: &mut crate::record::TypeScript) -> String {
        "number".to_owned()
    }
}

/// A whole number with limits.
macro_rules! whole_number {
    ($(#[$attribute:meta])* $number:ident($type:ty), $least:literal..=$most:literal) => {
        $(#[$attribute])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct $number($type);

        impl $number {
            #[must_use]
            pub fn new(number: $type) -> Option<Self> {
                ($least..=$most).contains(&number).then_some(Self(number))
            }

            #[must_use]
            pub const fn get(self) -> $type {
                self.0
            }
        }

        impl $crate::record::Record for $number {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let number = input.whole_number().and_then(Self::new);
                input.checked(number, || Self($least))
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_whole_number(out, i64::from(self.0));
            }

            #[cfg(test)]
            fn typescript(_types: &mut $crate::record::TypeScript) -> String {
                "number".to_owned()
            }
        }
    };
}
pub(crate) use whole_number;

/// A finite number with limits. Equal ones have the same bits: there is no
/// negative zero.
macro_rules! decimal_number {
    ($(#[$attribute:meta])* $number:ident, $limits:expr) => {
        $(#[$attribute])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $number(f64);

        impl $number {
            #[must_use]
            pub fn new(number: f64) -> Option<Self> {
                $limits.contains(&number).then_some(Self(number + 0.0))
            }

            #[must_use]
            pub const fn get(self) -> f64 {
                self.0
            }
        }

        impl Eq for $number {}

        impl std::hash::Hash for $number {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                self.0.to_bits().hash(state);
            }
        }

        impl $crate::record::Record for $number {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let number = input.number();
                input.checked(Self::new(number), || Self(0.0))
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_number(out, self.0);
            }

            #[cfg(test)]
            fn typescript(_types: &mut $crate::record::TypeScript) -> String {
                "number".to_owned()
            }
        }
    };
}
pub(crate) use decimal_number;
