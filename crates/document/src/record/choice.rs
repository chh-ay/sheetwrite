/// The variants and their words, in the same order.
pub(crate) trait Choice: Copy + 'static {
    const ALL: &[Self];
    const WORDS: &[&str];

    fn from_word(word: &str) -> Option<Self> {
        let place = Self::WORDS.iter().position(|known| *known == word)?;
        Some(Self::ALL[place])
    }
}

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
            pub(crate) const fn word(self) -> &'static str {
                match self {
                    Self::$first => $first_word,
                    $(Self::$variant => $word),*
                }
            }
        }

        impl $crate::record::Choice for $choice {
            const ALL: &[Self] = &[Self::$first $(, Self::$variant)*];
            const WORDS: &[&str] = &[$first_word $(, $word)*];
        }

        impl $crate::record::Record for $choice {
            fn read(input: &mut $crate::record::Input<'_, '_>) -> Self {
                use $crate::record::Choice;

                let place = input.place_in(Self::WORDS);
                Self::ALL[place]
            }

            fn write(&self, out: &mut String) {
                $crate::record::write_string(out, self.word());
            }

            #[cfg(test)]
            fn typescript(types: &mut $crate::record::TypeScript) -> String {
                use $crate::record::Choice;

                types.union_of_words(stringify!($choice), Self::WORDS)
            }
        }
    };
}
pub(crate) use choice;
