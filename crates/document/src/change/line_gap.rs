use sheetwrite_base::LineShift;

/// Where lines of mine are to come back, others can delete their own beside it. When those come
/// back too, all go into the same gap, and only this says which were above mine.
#[derive(Clone, Debug, Default)]
pub(crate) struct LineGap(Vec<DeletedBeside>);

#[derive(Clone, Copy, Debug)]
struct DeletedBeside {
    above: u32,
    below: u32,
}

impl LineGap {
    /// Where the lines go that were to go before the line `place`, once others have made
    /// `edit`. `None` when nothing beside the gap comes or goes.
    pub(super) fn place_after(&mut self, place: u32, edit: LineShift) -> Option<u32> {
        match edit {
            LineShift::Remove(lines) if (lines.first()..=lines.last() + 1).contains(&place) => {
                self.0.push(DeletedBeside {
                    above: place - lines.first(),
                    below: lines.last() + 1 - place,
                });
                Some(lines.first())
            }
            // As many lines as were deleted there are taken for the same ones.
            LineShift::Insert(lines) if lines.first() == place => {
                let is_same = |own: &DeletedBeside| own.above + own.below == lines.count();
                let newest = self.0.iter().rposition(is_same)?;
                Some(place + self.0.remove(newest).above)
            }
            LineShift::Insert(_) | LineShift::Remove(_) | LineShift::Move(_) => None,
        }
    }

    pub(crate) const fn byte_length(&self) -> usize {
        self.0.len() * size_of::<DeletedBeside>()
    }
}
