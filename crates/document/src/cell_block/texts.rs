use sheetwrite_base::number_conversion::usize_from_u32;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Texts {
    joined: String,
    ends: Vec<u32>,
}

impl Texts {
    pub(crate) const BYTES_MAX: u32 = u32::MAX >> 1;

    /// `None` unless the lengths add up to the whole text and none splits a character.
    pub(crate) fn from_joined(joined: &str, lengths: Vec<u32>) -> Option<Self> {
        let mut ends = lengths;
        let mut end: u32 = 0;
        for length in &mut ends {
            end = end.checked_add(*length)?;
            if !joined.is_char_boundary(usize_from_u32(end)) {
                return None;
            }
            *length = end;
        }

        (usize_from_u32(end) == joined.len()).then(|| Self {
            joined: joined.to_owned(),
            ends,
        })
    }

    pub(crate) fn lengths(&self) -> Vec<u32> {
        let starts = std::iter::once(&0).chain(&self.ends);
        self.ends
            .iter()
            .zip(starts)
            .map(|(end, start)| end - start)
            .collect()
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
