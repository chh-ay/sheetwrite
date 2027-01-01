use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::rc::{Rc, Weak};

use crate::javascript::random_seed;
use sheetwrite_document::NewIds;
use sheetwrite_engine::{FindSession, Workbook};
use wasm_bindgen::prelude::*;

/// Someone who reads the store over several calls.
pub(crate) trait Reader {
    /// Comes before every change to the store.
    fn before_change(&mut self, store: &sheetwrite_engine::CellStore);
}

type WeakReader = Weak<RefCell<dyn Reader>>;

/// The workbook-wide store: every sheet, one string pool.
#[wasm_bindgen]
#[derive(Debug)]
pub struct CellStore(
    pub(crate) WatchedStore,
    /// Its find bar's session.
    pub(crate) FindSession,
);

/// The engine's workbook. Its fields are private, so no method of this crate can change the
/// store behind a reader's back.
pub(crate) struct WatchedStore {
    workbook: ManuallyDrop<Workbook>,
    readers: Vec<WeakReader>,
}

impl WatchedStore {
    /// `reader` hears of every change until it is dropped. It hears of one before the change
    /// reads the formulas that wait, so they are read here.
    pub(crate) fn add_reader(&mut self, reader: &Rc<RefCell<impl Reader + 'static>>) {
        self.workbook.store_for_old_calls();
        let weak = Rc::downgrade(reader);
        self.readers.push(weak);
    }

    /// The only way to change the workbook, so its readers always hear of it.
    #[inline]
    pub(crate) fn for_change(&mut self) -> &mut Workbook {
        if !self.readers.is_empty() {
            self.tell_readers();
        }
        &mut self.workbook
    }

    pub(crate) fn workbook(&self) -> &Workbook {
        &self.workbook
    }

    /// As [`Workbook::store_for_old_calls`].
    #[inline]
    pub(crate) fn store_for_old_calls(&mut self) -> &mut sheetwrite_engine::CellStore {
        self.for_change().store_for_old_calls()
    }

    /// Kept apart, because almost no call comes here.
    #[cold]
    fn tell_readers(&mut self) {
        self.readers.retain(|weak| weak.strong_count() > 0);
        for reader in self.readers.iter().filter_map(Weak::upgrade) {
            reader.borrow_mut().before_change(self.workbook.store());
        }
    }
}

impl std::fmt::Debug for WatchedStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.workbook.fmt(formatter)
    }
}

impl Deref for WatchedStore {
    type Target = sheetwrite_engine::CellStore;

    fn deref(&self) -> &Self::Target {
        self.workbook.store()
    }
}

impl CellStore {
    pub(crate) fn of(store: sheetwrite_engine::CellStore) -> Self {
        let watched = WatchedStore {
            workbook: ManuallyDrop::new(Workbook::new(store, NewIds::new(random_seed()))),
            readers: Vec::new(),
        };
        Self(watched, FindSession::default())
    }
}

/// The engine frees the workbook. Freeing it here would compile all the code for
/// that a second time, 15 KB of the first download.
impl Drop for WatchedStore {
    #[expect(
        unsafe_code,
        reason = "`ManuallyDrop` gives its value back only this way"
    )]
    fn drop(&mut self) {
        // SAFETY: `drop` runs once, and nothing uses the workbook after it.
        let workbook = unsafe { ManuallyDrop::take(&mut self.workbook) };

        workbook.free();
    }
}
