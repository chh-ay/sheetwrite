/// A condition on a place in the text. It takes up no character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    TextStart,
    TextEnd,
    LineStart,
    LineEnd,
    /// Lines end with `\r`, `\n` or both.
    AnyLineStart,
    AnyLineEnd,
    WordBoundary,
    NoWordBoundary,
    WordStart,
    WordEnd,
    NoWordBefore,
    NoWordAfter,
}

impl Look {
    pub(super) fn holds(self, text: &[u8], at: usize) -> bool {
        let before = at.checked_sub(1).and_then(|index| text.get(index)).copied();
        let after = text.get(at).copied();
        let word_before = before.is_some_and(is_word);
        let word_after = after.is_some_and(is_word);

        match self {
            Self::TextStart => before.is_none(),
            Self::TextEnd => after.is_none(),
            Self::LineStart => matches!(before, None | Some(b'\n')),
            Self::LineEnd => matches!(after, None | Some(b'\n')),
            Self::AnyLineStart => {
                matches!(before, None | Some(b'\n'))
                    || before == Some(b'\r') && after != Some(b'\n')
            }
            Self::AnyLineEnd => {
                matches!(after, None | Some(b'\r')) || after == Some(b'\n') && before != Some(b'\r')
            }
            Self::WordBoundary => word_before != word_after,
            Self::NoWordBoundary => word_before == word_after,
            Self::WordStart => !word_before && word_after,
            Self::WordEnd => word_before && !word_after,
            Self::NoWordBefore => !word_before,
            Self::NoWordAfter => !word_after,
        }
    }
}

const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}
