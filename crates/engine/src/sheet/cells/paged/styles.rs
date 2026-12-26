use super::{PageState, PagedStorage, FREE_SLOT};
use crate::sheet::cells::filled::count_set;

impl PagedStorage {
    /// How many cells of the clean pages have a value or a style.
    pub(in crate::sheet::cells) fn count_set(&self) -> usize {
        let pages = self.live_records().filter(|record| record.clean.is_some());
        let counts = pages.map(|record| {
            let clean = &self.clean[record.clean];
            count_set(&clean.kind, &clean.style)
        });
        counts.sum()
    }

    /// Visits every stored style id: clean pages and dirty slots.
    pub(in crate::sheet::cells) fn visit_styles_mut(&mut self, mut visit: impl FnMut(&mut u32)) {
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
