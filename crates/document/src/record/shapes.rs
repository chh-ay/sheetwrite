//! Values that are not a plain list of fields: a text with a rule, a list with
//! a limit, and one of some members.

use super::{Input, Record};

impl<T: Record> Record for Box<T> {
    const CAN_BE_LEFT_OUT: bool = T::CAN_BE_LEFT_OUT;

    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(T::read(input))
    }

    fn write(&self, out: &mut String) {
        T::write(self, out);
    }

    fn is_left_out(&self) -> bool {
        T::is_left_out(self)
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
                let text = input.string();
                input.checked(Self::new(&text), || Self(Box::default()))
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_string(out, self.as_str());
            }
        }
    };
}
pub(crate) use checked_text;

/// `checked_list! { Name of Item, up to COUNT_MAX, if is_valid }`, where
/// `is_valid` takes a `&[Item]` and can be left out.
macro_rules! checked_list {
    ($(#[$attribute:meta])* $list:ident of $item:ty, up to $count_max:expr $(, if $is_valid:expr)? $(,)?) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $list(Vec<$item>);

        impl $list {
            #[must_use]
            pub fn new(items: Vec<$item>) -> Option<Self> {
                let is_valid = items.len() <= $count_max $(&& $is_valid(&items))?;
                is_valid.then_some(Self(items))
            }

            #[must_use]
            pub fn as_slice(&self) -> &[$item] {
                &self.0
            }
        }

        impl $crate::record::Record for $list {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let items = input.list($count_max);
                input.checked(Self::new(items), || Self(Vec::new()))
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_list(out, &self.0);
            }

            #[cfg(test)]
            fn typescript(types: &mut $crate::record::TypeScript) -> String {
                let item = <$item as $crate::record::Record>::typescript(types);
                format!("readonly {item}[]")
            }
        }
    };
}
pub(crate) use checked_list;

/// As `record!`, but every field can be left out, and then has its value from `Default`.
macro_rules! options {
    ($(#[$attribute:meta])* $options:ident {
        $($(#[$field_attribute:meta])* $field:ident: $type:ty = $name:literal),* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $options {
            $($(#[$field_attribute])* pub $field: $type),*
        }

        impl $crate::record::Record for $options {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let fields = $crate::record::Fields::open(input, &[$($name),*]);
                let usual = Self::default();
                Self {
                    $($field: fields.field::<Option<$type>>($name).unwrap_or(usual.$field)),*
                }
            }

            fn write(&self, out: &mut String) {
                let usual = Self::default();
                let mut object = $crate::record::ObjectWriter::open(out);
                $(if self.$field != usual.$field {
                    object.field_always($name, &self.$field);
                })*
                object.close();
            }

            #[cfg(test)]
            fn typescript(types: &mut $crate::record::TypeScript) -> String {
                types.interface(stringify!($options), |own| {
                    vec![$($crate::record::Field::of::<Option<$type>>($name, own)),*]
                })
            }
        }
    };
}
pub(crate) use options;

/// An object with exactly one of these members, which says what it is. As in
/// every record, a member that is `null` counts as left out. The
/// first variant stands in after a fault, so it must not hold the type itself.
macro_rules! one_of {
    ($(#[$attribute:meta])* $choice:ident {
        $(#[$first_attribute:meta])* $first:ident($first_type:ty) = $first_name:literal
        $(, $(#[$variant_attribute:meta])* $variant:ident($type:ty) = $name:literal)* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $choice {
            $(#[$first_attribute])* $first($first_type),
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
                    Self::$first(value) => object.field_always($first_name, value),
                    $(Self::$variant(value) => object.field_always($name, value)),*
                }

                object.close();
            }
        }
    };
}
pub(crate) use one_of;
