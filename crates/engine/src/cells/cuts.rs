//! Where the pages of a sheet start. All columns are cut at the same rows, so inserting rows splits
//! one page in each column, and the pages below only start at other rows.

pub(super) const PAGE_ROWS: usize = 1_024;

/// A row's page and its place in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) page: usize,
    pub(super) row: usize,
}

/// What an insert or a removal does to the pages of every column, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageChange {
    /// The rows of `page` from `row` on become a page of their own behind it.
    Split { page: usize, row: usize },
    /// The rows of `page` from `row` on move down by `count` and stay in the page.
    MoveDown { page: usize, row: usize, count: usize },
    /// `count` empty pages come before `page`.
    AddEmpty { page: usize, count: usize },
    /// `count` rows of `page` go, and those below move up.
    RemoveRows { page: usize, row: usize, count: usize },
    RemovePages { page: usize, count: usize },
    /// The page after `page` comes behind its `rows` rows.
    Join { page: usize, rows: usize },
}

/// Pages that nobody has cut have `PAGE_ROWS` rows. Only those up to the last other one are listed.
#[derive(Clone, Debug, Default)]
pub(super) struct Cuts {
    /// The row after each listed page.
    ends: Vec<usize>,
}

impl Cuts {
    fn listed_end(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    #[inline]
    #[must_use]
    pub(super) fn place(&self, row: usize) -> Place {
        let listed_end = self.listed_end();
        if row >= listed_end {
            let below = row - listed_end;
            return Place { page: self.ends.len() + below / PAGE_ROWS, row: below % PAGE_ROWS };
        }

        let page = self.ends.partition_point(|&end| end <= row);
        Place { page, row: row - self.start(page) }
    }

    #[must_use]
    pub(super) fn start(&self, page: usize) -> usize {
        match page.checked_sub(1) {
            None => 0,
            Some(before) => self.ends.get(before).copied().unwrap_or_else(|| {
                self.listed_end() + (page - self.ends.len()) * PAGE_ROWS
            }),
        }
    }

    #[must_use]
    pub(super) fn rows(&self, page: usize) -> usize {
        self.start(page + 1) - self.start(page)
    }

    fn list_up_to(&mut self, page: usize) {
        while self.ends.len() <= page {
            self.ends.push(self.listed_end() + PAGE_ROWS);
        }
    }

    /// Pages at the end that have all their rows need no listing.
    fn forget_whole_pages(&mut self) {
        while let Some(last) = self.ends.len().checked_sub(1) {
            if self.rows(last) != PAGE_ROWS {
                break;
            }
            self.ends.pop();
        }
    }

    pub(super) fn insert_rows(&mut self, at: usize, count: usize) -> Vec<PageChange> {
        let Place { page, row } = self.place(at);
        let rows = self.rows(page);
        self.list_up_to(page);
        let mut changes = Vec::new();
        if rows + count <= PAGE_ROWS {
            changes.push(PageChange::MoveDown { page, row, count });
            self.move_ends(page, count);
            return changes;
        }

        // The new rows fill up the page above the cut, then whole pages, then a short one.
        let above = if row > 0 {
            changes.push(PageChange::Split { page, row });
            self.ends.insert(page, at);
            count.min(PAGE_ROWS - row)
        } else {
            0
        };
        let first_new = page + usize::from(row > 0);
        let new_pages = (count - above).div_ceil(PAGE_ROWS);
        if new_pages > 0 {
            changes.push(PageChange::AddEmpty { page: first_new, count: new_pages });
        }
        self.move_ends(first_new, count);
        if row > 0 {
            self.ends[page] += above;
        }
        let first_end = at + above;
        let new_ends = (1..=new_pages).map(|place| (first_end + place * PAGE_ROWS).min(at + count));
        self.ends.splice(first_new..first_new, new_ends);
        self.forget_whole_pages();
        changes
    }

    fn move_ends(&mut self, first_page: usize, count: usize) {
        for end in &mut self.ends[first_page..] {
            *end += count;
        }
    }

    pub(super) fn remove_rows(&mut self, at: usize, count: usize) -> Vec<PageChange> {
        let mut changes = Vec::new();
        if count == 0 {
            return changes;
        }

        let (first, last) = (self.place(at), self.place(at + count - 1));
        self.list_up_to(last.page);
        let last_rows = self.rows(last.page);
        if first.page == last.page && (first.row > 0 || last.row + 1 < last_rows) {
            changes.push(PageChange::RemoveRows { page: first.page, row: first.row, count });
        } else {
            // From the bottom up, so that the numbers of the pages above stay right.
            let keeps_last = last.row + 1 < last_rows;
            if keeps_last {
                let count = last.row + 1;
                changes.push(PageChange::RemoveRows { page: last.page, row: 0, count });
            }
            let first_whole = first.page + usize::from(first.row > 0);
            let whole = last.page + usize::from(!keeps_last) - first_whole;
            if whole > 0 {
                changes.push(PageChange::RemovePages { page: first_whole, count: whole });
            }
            if first.row > 0 {
                let count = self.rows(first.page) - first.row;
                changes.push(PageChange::RemoveRows { page: first.page, row: first.row, count });
            }
        }

        for end in &mut self.ends {
            *end -= (*end).min(at + count).saturating_sub(at);
        }
        let mut before = 0;
        self.ends.retain(|&end| std::mem::replace(&mut before, end) != end);
        self.join_short_pages(first.page, &mut changes);
        self.forget_whole_pages();
        changes
    }

    /// Without this, removing rows here and there would leave a sheet of tiny pages.
    fn join_short_pages(&mut self, near: usize, changes: &mut Vec<PageChange>) {
        let first = near.saturating_sub(1);
        for page in [near, first] {
            if page + 1 < self.ends.len() {
                let rows = self.rows(page);
                if rows + self.rows(page + 1) <= PAGE_ROWS {
                    changes.push(PageChange::Join { page, rows });
                    self.ends.remove(page);
                }
            }
        }
    }
}
