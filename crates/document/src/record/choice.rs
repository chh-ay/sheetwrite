/// An enum and the words for it in JSON, from one list.
macro_rules! choice {
    ($(#[$attribute:meta])* $choice:ident {
        $(#[$first_attribute:meta])* $first:ident = $first_word:literal
        $(, $(#[$variant_attribute:meta])* $variant:ident = $word:literal)* $(,)?
    }) => {
        $(#[$attribute])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $choice {
            $(#[$first_attribute])* $first
            $(, $(#[$variant_attribute])* $variant)*
        }

        impl $choice {
            pub(crate) fn from_word(word: &str) -> Option<Self> {
                match word {
                    $first_word => Some(Self::$first),
                    $($word => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub(crate) const fn word(self) -> &'static str {
                match self {
                    Self::$first => $first_word,
                    $(Self::$variant => $word),*
                }
            }
        }

        impl $crate::record::Record for $choice {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                let word = input.string();
                input.checked(Self::from_word(&word), || Self::$first)
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_string(out, self.word());
            }
        }
    };
}
pub(crate) use choice;
