use super::{PageState, PagedStorage, FREE_SLOT};

impl PagedStorage {
    /// Visits every stored style id: clean pages and dirty slots.
    pub(in crate::cells) fn visit_styles_mut(&mut self, mut visit: impl FnMut(&mut u32)) {
        for record in self
            .records
            .iter()
            .filter(|record| record.state == PageState::Resident)
        {
            self.clean[record.clean]
                .style
                .iter_mut()
                .for_each(&mut visit);
        }

        for slot in self
            .slots
            .iter_mut()
            .filter(|slot| slot.revision != FREE_SLOT)
        {
            visit(&mut slot.style);
        }
    }
}
