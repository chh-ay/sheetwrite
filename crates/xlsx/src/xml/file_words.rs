use crate::xml::writer::{Place, XmlValue};

/// A choice of the document that a file writes as a word or a number.
pub(crate) trait FileWord: Copy + 'static {
    const ALL: &'static [Self];

    fn word(self) -> &'static str;

    fn from_word(word: &[u8]) -> Option<Self> {
        let mut all = Self::ALL.iter().copied();
        all.find(|choice| choice.word().as_bytes() == word)
    }
}

impl<T: FileWord> XmlValue for T {
    fn push_to(self, xml: &mut String, _: Place) {
        xml.push_str(self.word());
    }
}

/// The words of a file, once for reading and writing. A choice that is left out doesn't compile.
macro_rules! file_words {
    ($($choice:ident { $($variant:ident = $word:literal),+ $(,)? })+) => {$(
        impl $crate::xml::file_words::FileWord for $choice {
            const ALL: &'static [Self] = &[$(Self::$variant),+];

            fn word(self) -> &'static str {
                match self {
                    $(Self::$variant => $word),+
                }
            }
        }
    )+};
}

pub(crate) use file_words;
