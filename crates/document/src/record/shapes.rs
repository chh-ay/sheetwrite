//! Values that are not a plain list of fields: a text or a list with a rule,
//! one of some words, and one of some members.

use super::{Input, Record};

impl<T: Record> Record for Box<T> {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(T::read(input))
    }

    fn write(&self, out: &mut String) {
        T::write(self, out);
    }
}

/// `checked_text! { Name: is_valid }`, where `is_valid` takes a `&str`.
macro_rules! checked_text {
    ($(#[$attribute:meta])* $text:ident: $is_valid:expr $(,)?) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $text(Box<str>);

        impl $text {
            #[must_use]
            pub fn new(text: &str) -> Option<Self> {
                $is_valid(text).then(|| Self(Box::from(text)))
            }

            #[must_use]
            pub const fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl $crate::record::Record for $text {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                Self::new(&input.string()).unwrap_or_else(|| {
                    input.refuse();
                    Self(Box::from(""))
                })
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_string(out, self.as_str());
            }
        }
    };
}
pub(crate) use checked_text;

/// `checked_list! { Name of Item: is_valid }`, where `is_valid` takes a `&[Item]`.
macro_rules! checked_list {
    ($(#[$attribute:meta])* $list:ident of $item:ty: $is_valid:expr $(,)?) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $list(Vec<$item>);

        impl $list {
            #[must_use]
            pub fn new(items: Vec<$item>) -> Option<Self> {
                $is_valid(&items).then_some(Self(items))
            }

            #[must_use]
            pub fn as_slice(&self) -> &[$item] {
                &self.0
            }
        }

        impl $crate::record::Record for $list {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let items = <Vec<$item> as $crate::record::Record>::read(input);

                Self::new(items).unwrap_or_else(|| {
                    input.refuse();
                    Self(Vec::new())
                })
            }

            fn write(&self, out: &mut String) {
                self.0.write(out);
            }
        }
    };
}
pub(crate) use checked_list;

macro_rules! words {
    ($(#[$attribute:meta])* $words:ident {
        $first:ident = $first_name:literal
        $(, $(#[$word_attribute:meta])* $word:ident = $name:literal)* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $words {
            $first,
            $($(#[$word_attribute])* $word),*
        }

        impl $crate::record::Record for $words {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                match &*input.string() {
                    $first_name => Self::$first,
                    $($name => Self::$word,)*
                    _ => {
                        input.refuse();
                        Self::$first
                    }
                }
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_string(out, match self {
                    Self::$first => $first_name,
                    $(Self::$word => $name),*
                });
            }
        }
    };
}
pub(crate) use words;

/// An object with exactly one of these members, which says what it is. The
/// first variant stands in after a fault, so it must not hold the type itself.
macro_rules! one_of {
    ($(#[$attribute:meta])* $choice:ident {
        $first:ident($first_type:ty) = $first_name:literal
        $(, $(#[$variant_attribute:meta])* $variant:ident($type:ty) = $name:literal)* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $choice {
            $first($first_type),
            $($(#[$variant_attribute])* $variant($type)),*
        }

        impl $crate::record::Record for $choice {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let fields = $crate::record::Fields::open(input, &[$first_name $(, $name)*]);
                let members = [
                    fields.field::<Option<$first_type>>($first_name).map(Self::$first),
                    $(fields.field::<Option<$type>>($name).map(Self::$variant)),*
                ];

                let mut given = members.into_iter().flatten();
                let choice = given.next();
                if choice.is_none() || given.next().is_some() {
                    input.refuse();
                }

                choice.unwrap_or_else(|| Self::$first(fields.field($first_name)))
            }

            fn write(&self, out: &mut String) {
                let mut object = $crate::record::ObjectWriter::open(out);
                match self {
                    Self::$first(value) => object.field($first_name, value),
                    $(Self::$variant(value) => object.field($name, value)),*
                }

                object.close();
            }
        }
    };
}
pub(crate) use one_of;
