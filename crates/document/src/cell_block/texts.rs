use sheetwrite_base::number_conversion::usize_from_u32;

#[derive(Clone, Debug, Default)]
pub(crate) struct Texts {
    joined: String,
    ends: Vec<u32>,
}

impl Texts {
    pub(crate) const BYTES_MAX: u32 = u32::MAX >> 1;

    pub(crate) fn clear(&mut self) {
        self.joined.clear();
        self.ends.clear();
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

    pub(crate) fn contains(&self, index: u64) -> bool {
        usize::try_from(index).is_ok_and(|position| position < self.ends.len())
    }

    pub(crate) fn joined(&self) -> &str {
        &self.joined
    }

    pub(crate) fn ends(&self) -> &[u32] {
        &self.ends
    }

    #[must_use]
    pub(crate) fn replace_if_valid(
        &mut self,
        joined: &str,
        ends: impl Iterator<Item = u32>,
    ) -> bool {
        self.clear();
        self.joined.push_str(joined);
        self.ends.extend(ends);

        let mut start = 0;
        let mut are_whole = true;
        for &end in &self.ends {
            are_whole &= start <= end && joined.is_char_boundary(usize_from_u32(end));
            start = end;
        }

        let is_valid = are_whole && usize_from_u32(start) == joined.len();
        if !is_valid {
            self.clear();
        }

        is_valid
    }
}
