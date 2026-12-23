//! The cells of a sheet in one form: each column has a list of pages, and a page is empty, sparse or
//! full. A cell is a kind and a payload; formats and formulas lie elsewhere.

use std::ops::Range;

use super::cuts::{Cuts, PageChange, Place, PAGE_ROWS};

const EMPTY: u8 = 0;
/// A sparse page takes 11 bytes a cell and a full one 9 bytes a row. Reading and writing single
/// cells is much faster in a full one, so a sparse page has to save at least two thirds.
const SPARSE_CELLS_MAX: usize = PAGE_ROWS / 4;
/// Far below the other limit, so that a page doesn't switch with every edit.
const FULL_CELLS_MIN: usize = PAGE_ROWS / 16;

/// The cells of a page that have a value, in row order.
#[derive(Clone, Default)]
struct Sparse {
    rows: Vec<u16>,
    kinds: Vec<u8>,
    payloads: Vec<u64>,
}

/// Rows that the page doesn't have, because it was cut, are empty.
#[derive(Clone)]
struct Full {
    kinds: [u8; PAGE_ROWS],
    payloads: [u64; PAGE_ROWS],
    filled: usize,
}

#[derive(Clone, Default)]
enum Page {
    #[default]
    Empty,
    Sparse(Box<Sparse>),
    Full(Box<Full>),
}

/// What a reader gets for a page.
pub(super) enum PageCells<'a> {
    Empty,
    /// Rows in the page, kinds and payloads of the cells with a value.
    Sparse(&'a [u16], &'a [u8], &'a [u64]),
    /// Kinds and payloads of every row.
    Full(&'a [u8], &'a [u64]),
}

fn count_filled(kinds: &[u8]) -> usize {
    kinds.iter().map(|&kind| usize::from(kind != EMPTY)).sum()
}

impl Sparse {
    fn place(&self, row: usize) -> usize {
        self.rows.partition_point(|&place| usize::from(place) < row)
    }

    fn get(&self, row: usize) -> (u8, u64) {
        let place = self.place(row);
        match self.rows.get(place) {
            Some(&found) if usize::from(found) == row => (self.kinds[place], self.payloads[place]),
            _ => (EMPTY, 0),
        }
    }

    fn set(&mut self, row: usize, kind: u8, payload: u64) {
        // Cells mostly arrive from top to bottom.
        let is_last = self.rows.last().is_none_or(|&last| usize::from(last) < row);
        let place = if is_last { self.rows.len() } else { self.place(row) };
        let is_there = self.rows.get(place).is_some_and(|&found| usize::from(found) == row);
        match (is_there, kind) {
            (true, EMPTY) => {
                self.rows.remove(place);
                self.kinds.remove(place);
                self.payloads.remove(place);
            }
            (true, _) => (self.kinds[place], self.payloads[place]) = (kind, payload),
            (false, EMPTY) => {}
            (false, _) => {
                self.rows.insert(place, row as u16);
                self.kinds.insert(place, kind);
                self.payloads.insert(place, payload);
            }
        }
    }

    fn split_off(&mut self, row: usize) -> Self {
        let place = self.place(row);
        let rows = self.rows.split_off(place);
        Self {
            rows: rows.into_iter().map(|below| below - row as u16).collect(),
            kinds: self.kinds.split_off(place),
            payloads: self.payloads.split_off(place),
        }
    }

    fn to_full(&self) -> Box<Full> {
        let mut full = Full::empty();
        for (place, &row) in self.rows.iter().enumerate() {
            full.kinds[usize::from(row)] = self.kinds[place];
            full.payloads[usize::from(row)] = self.payloads[place];
        }
        full.filled = self.rows.len();
        full
    }
}

impl Full {
    fn empty() -> Box<Self> {
        Box::new(Self { kinds: [EMPTY; PAGE_ROWS], payloads: [0; PAGE_ROWS], filled: 0 })
    }

    /// Replaces the rows from `first` on.
    fn write(&mut self, first: usize, kinds: &[u8], payloads: &[u64]) {
        let target = &mut self.kinds[first..first + kinds.len()];
        self.filled -= count_filled(target);
        target.copy_from_slice(kinds);
        self.filled += count_filled(kinds);
        self.payloads[first..first + payloads.len()].copy_from_slice(payloads);
    }

    fn clear(&mut self, rows: Range<usize>) {
        self.kinds[rows.clone()].fill(EMPTY);
        self.payloads[rows].fill(0);
    }

    fn to_sparse(&self) -> Sparse {
        let mut sparse = Sparse::default();
        for (row, &kind) in self.kinds.iter().enumerate() {
            if kind != EMPTY {
                sparse.rows.push(row as u16);
                sparse.kinds.push(kind);
                sparse.payloads.push(self.payloads[row]);
            }
        }
        sparse
    }
}

impl Page {
    /// The page in the form that its number of cells asks for.
    fn from_full(full: Box<Full>) -> Self {
        match full.filled {
            0 => Self::Empty,
            1..=SPARSE_CELLS_MAX => Self::Sparse(Box::new(full.to_sparse())),
            _ => Self::Full(full),
        }
    }

    fn from_sparse(sparse: Sparse) -> Self {
        match sparse.rows.len() {
            0 => Self::Empty,
            1..=SPARSE_CELLS_MAX => Self::Sparse(Box::new(sparse)),
            _ => Self::Full(sparse.to_full()),
        }
    }

    fn into_full(self) -> Box<Full> {
        match self {
            Self::Full(full) => full,
            Self::Sparse(sparse) => sparse.to_full(),
            Self::Empty => Full::empty(),
        }
    }

    /// Replaces the rows from `first` on.
    fn write(&mut self, first: usize, kinds: &[u8], payloads: &[u64]) {
        match self {
            Self::Full(full) => {
                full.write(first, kinds, payloads);
                if full.filled < FULL_CELLS_MIN {
                    *self = Self::from_sparse(full.to_sparse());
                }
            }
            Self::Empty if count_filled(kinds) <= SPARSE_CELLS_MAX => {
                let mut sparse = Sparse::default();
                for (offset, (&kind, &payload)) in kinds.iter().zip(payloads).enumerate() {
                    if kind != EMPTY {
                        sparse.rows.push((first + offset) as u16);
                        sparse.kinds.push(kind);
                        sparse.payloads.push(payload);
                    }
                }
                *self = Self::from_sparse(sparse);
            }
            Self::Empty | Self::Sparse(_) => {
                let mut full = std::mem::take(self).into_full();
                full.write(first, kinds, payloads);
                *self = Self::from_full(full);
            }
        }
    }

    #[inline]
    fn get(&self, row: usize) -> (u8, u64) {
        match self {
            Self::Full(full) => (full.kinds[row], full.payloads[row]),
            Self::Empty => (EMPTY, 0),
            Self::Sparse(sparse) => sparse.get(row),
        }
    }

    fn set(&mut self, row: usize, kind: u8, payload: u64) {
        match self {
            Self::Full(full) => {
                let was_filled = full.kinds[row] != EMPTY;
                (full.kinds[row], full.payloads[row]) = (kind, payload);
                full.filled += usize::from(kind != EMPTY);
                full.filled -= usize::from(was_filled);
                if full.filled < FULL_CELLS_MIN {
                    *self = Self::from_sparse(full.to_sparse());
                }
            }
            Self::Sparse(sparse) => {
                sparse.set(row, kind, payload);
                if !(1..=SPARSE_CELLS_MAX).contains(&sparse.rows.len()) {
                    *self = Self::from_sparse(std::mem::take(sparse));
                }
            }
            Self::Empty if kind == EMPTY => {}
            Self::Empty => {
                let mut sparse = Sparse::default();
                sparse.set(row, kind, payload);
                *self = Self::Sparse(Box::new(sparse));
            }
        }
    }

    fn split_off(&mut self, row: usize) -> Self {
        match self {
            Self::Empty => Self::Empty,
            Self::Sparse(sparse) => {
                let below = sparse.split_off(row);
                *self = Self::from_sparse(std::mem::take(sparse));
                Self::from_sparse(below)
            }
            Self::Full(full) => {
                let mut below = Full::empty();
                below.write(0, &full.kinds[row..], &full.payloads[row..]);
                full.clear(row..PAGE_ROWS);
                full.filled -= below.filled;
                *self = Self::from_full(std::mem::take(self).into_full());
                Self::from_full(below)
            }
        }
    }

    /// Moves the rows from `row` on by `count`. The page has room for them.
    fn move_down(&mut self, row: usize, count: usize) {
        match self {
            Self::Empty => {}
            Self::Sparse(sparse) => {
                let place = sparse.place(row);
                for below in &mut sparse.rows[place..] {
                    *below += count as u16;
                }
            }
            Self::Full(full) => {
                full.kinds.copy_within(row..PAGE_ROWS - count, row + count);
                full.payloads.copy_within(row..PAGE_ROWS - count, row + count);
                full.clear(row..row + count);
            }
        }
    }

    fn remove_rows(&mut self, row: usize, count: usize) {
        match self {
            Self::Empty => {}
            Self::Sparse(sparse) => {
                let (first, last) = (sparse.place(row), sparse.place(row + count));
                sparse.rows.drain(first..last);
                sparse.kinds.drain(first..last);
                sparse.payloads.drain(first..last);
                for below in &mut sparse.rows[first..] {
                    *below -= count as u16;
                }
                *self = Self::from_sparse(std::mem::take(sparse));
            }
            Self::Full(full) => {
                full.filled -= count_filled(&full.kinds[row..row + count]);
                full.kinds.copy_within(row + count.., row);
                full.payloads.copy_within(row + count.., row);
                full.clear(PAGE_ROWS - count..PAGE_ROWS);
                *self = Self::from_full(std::mem::take(self).into_full());
            }
        }
    }

    /// Puts the rows of `below` behind the first `rows` rows.
    fn join(&mut self, rows: usize, below: Self) {
        if matches!(below, Self::Empty) {
            return;
        }
        let below = below.into_full();
        let count = PAGE_ROWS - rows;
        self.write(rows, &below.kinds[..count], &below.payloads[..count]);
    }

    fn cells(&self, rows: usize) -> PageCells<'_> {
        match self {
            Self::Empty => PageCells::Empty,
            Self::Sparse(sparse) => {
                PageCells::Sparse(&sparse.rows, &sparse.kinds, &sparse.payloads)
            }
            Self::Full(full) => PageCells::Full(&full.kinds[..rows], &full.payloads[..rows]),
        }
    }
}

/// Pages up to the last one with a cell.
#[derive(Clone, Default)]
struct Column {
    pages: Vec<Page>,
}

impl Column {
    fn page_mut(&mut self, page: usize) -> &mut Page {
        if page >= self.pages.len() {
            self.pages.resize_with(page + 1, Page::default);
        }
        &mut self.pages[page]
    }

    fn change(&mut self, change: PageChange) {
        let count_here = self.pages.len();
        match change {
            PageChange::Split { page, row } if page < count_here => {
                let below = self.pages[page].split_off(row);
                self.pages.insert(page + 1, below);
            }
            PageChange::MoveDown { page, row, count } if page < count_here => {
                self.pages[page].move_down(row, count);
            }
            PageChange::AddEmpty { page, count } if page < count_here => {
                let empty = std::iter::repeat_with(Page::default).take(count);
                self.pages.splice(page..page, empty);
            }
            PageChange::RemoveRows { page, row, count } if page < count_here => {
                self.pages[page].remove_rows(row, count);
            }
            PageChange::RemovePages { page, count } if page < count_here => {
                self.pages.drain(page..count_here.min(page + count));
            }
            PageChange::Join { page, rows } if page + 1 < count_here => {
                let below = self.pages.remove(page + 1);
                self.pages[page].join(rows, below);
            }
            // The column ends above.
            _ => {}
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Cells {
    cuts: Cuts,
    columns: Vec<Column>,
}

impl Cells {
    #[inline]
    #[must_use]
    pub(super) fn get(&self, row: usize, column: usize) -> (u8, u64) {
        let Place { page, row } = self.cuts.place(row);
        let page = self.columns.get(column).and_then(|cells| cells.pages.get(page));
        page.map_or((EMPTY, 0), |page| page.get(row))
    }

    fn column_mut(&mut self, column: usize) -> &mut Column {
        if column >= self.columns.len() {
            self.columns.resize_with(column + 1, Column::default);
        }
        &mut self.columns[column]
    }

    pub(super) fn set(&mut self, row: usize, column: usize, kind: u8, payload: u64) {
        let Place { page, row } = self.cuts.place(row);
        if kind == EMPTY && self.columns.get(column).is_none_or(|cells| page >= cells.pages.len()) {
            return;
        }
        self.column_mut(column).page_mut(page).set(row, kind, payload);
    }

    /// Writes the rows from `first` on in one column.
    pub(super) fn set_rows(&mut self, first: usize, column: usize, kinds: &[u8], payloads: &[u64]) {
        let mut done = 0;
        while done < kinds.len() {
            let Place { page, row } = self.cuts.place(first + done);
            let end = kinds.len().min(done + self.cuts.rows(page) - row);
            let cells = self.column_mut(column);
            cells.page_mut(page).write(row, &kinds[done..end], &payloads[done..end]);
            done = end;
        }
    }

    /// The pages of a column in order, each with its first row. Below the last one all is empty.
    pub(super) fn pages(&self, column: usize) -> impl Iterator<Item = (usize, PageCells<'_>)> {
        let pages = self.columns.get(column).into_iter().flat_map(|cells| &cells.pages);
        pages.enumerate().map(|(place, page)| {
            (self.cuts.start(place), page.cells(self.cuts.rows(place)))
        })
    }

    /// Visits the cells with a value in some rows of a column: row, kind and payload.
    pub(super) fn visit(
        &self,
        column: usize,
        rows: Range<usize>,
        mut visit: impl FnMut(usize, u8, u64),
    ) {
        let Some(cells) = self.columns.get(column) else {
            return;
        };
        let Place { page: first_page, .. } = self.cuts.place(rows.start);
        for (page, content) in cells.pages.iter().enumerate().skip(first_page) {
            let top = self.cuts.start(page);
            if top >= rows.end {
                break;
            }
            let from = rows.start.saturating_sub(top);
            let to = (rows.end - top).min(self.cuts.rows(page));
            match content {
                Page::Empty => {}
                Page::Full(full) => {
                    let cells = full.kinds[from..to].iter().zip(&full.payloads[from..to]);
                    for (offset, (&kind, &payload)) in cells.enumerate() {
                        if kind != EMPTY {
                            visit(top + from + offset, kind, payload);
                        }
                    }
                }
                Page::Sparse(sparse) => {
                    for place in sparse.place(from)..sparse.place(to) {
                        let row = top + usize::from(sparse.rows[place]);
                        visit(row, sparse.kinds[place], sparse.payloads[place]);
                    }
                }
            }
        }
    }

    pub(super) fn insert_rows(&mut self, at: usize, count: usize) {
        let changes = self.cuts.insert_rows(at, count);
        self.change_pages(&changes);
    }

    pub(super) fn remove_rows(&mut self, at: usize, count: usize) {
        let changes = self.cuts.remove_rows(at, count);
        self.change_pages(&changes);
    }

    fn change_pages(&mut self, changes: &[PageChange]) {
        for column in &mut self.columns {
            for &change in changes {
                column.change(change);
            }
        }
    }
}
