use sheetwrite_base::number_conversion::usize_from_u32;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Texts {
    joined: String,
    ends: Vec<u32>,
}

impl Texts {
    pub(crate) const BYTES_MAX: u32 = u32::MAX >> 1;

    /// `None` unless the ends rise to the whole length and none splits a
    /// character.
    pub(crate) fn from_joined(joined: &str, ends: Vec<u32>) -> Option<Self> {
        let mut start = 0;
        let mut are_whole = true;
        for &end in &ends {
            are_whole &= start <= end && joined.is_char_boundary(usize_from_u32(end));
            start = end;
        }

        (are_whole && usize_from_u32(start) == joined.len()).then(|| Self {
            joined: joined.to_owned(),
            ends,
        })
    }

    pub(crate) fn push(&mut self, text: &str) -> Option<u32> {
        let index = u32::try_from(self.ends.len()).ok()?;
        let end = u32::try_from(self.joined.len().checked_add(text.len())?).ok()?;
        if end > Self::BYTES_MAX {
            return None;
        }

        self.joined.push_str(text);
        self.ends.push(end);

        Some(index)
    }

    pub(crate) fn get(&self, index: u32) -> Option<&str> {
        let position = usize_from_u32(index);
        let end = *self.ends.get(position)?;
        let start = match position.checked_sub(1) {
            Some(previous) => *self.ends.get(previous)?,
            None => 0,
        };

        self.joined.get(usize_from_u32(start)..usize_from_u32(end))
    }

    pub(super) const fn byte_length(&self) -> usize {
        self.joined.len() + size_of_val(self.ends.as_slice())
    }

    pub(crate) fn joined(&self) -> &str {
        &self.joined
    }

    pub(crate) fn ends(&self) -> &[u32] {
        &self.ends
    }
}
