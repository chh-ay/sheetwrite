use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::rc::{Rc, Weak};

use sheetwrite_engine::FindSession;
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

/// The engine's store. Its fields are private, so every change goes through [`DerefMut`], and no
/// method of this crate can change the store behind a reader's back.
pub(crate) struct WatchedStore {
    store: ManuallyDrop<sheetwrite_engine::CellStore>,
    readers: Vec<WeakReader>,
}

impl WatchedStore {
    /// `reader` hears of every change until it is dropped.
    pub(crate) fn add_reader(&mut self, reader: &Rc<RefCell<impl Reader + 'static>>) {
        let weak = Rc::downgrade(reader);
        self.readers.push(weak);
    }

    /// Kept apart, because almost no call comes here.
    #[cold]
    fn tell_readers(&mut self) {
        self.readers.retain(|weak| weak.strong_count() > 0);
        for reader in self.readers.iter().filter_map(Weak::upgrade) {
            reader.borrow_mut().before_change(&self.store);
        }
    }
}

impl std::fmt::Debug for WatchedStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.store.fmt(formatter)
    }
}

impl Deref for WatchedStore {
    type Target = sheetwrite_engine::CellStore;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl DerefMut for WatchedStore {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        if !self.readers.is_empty() {
            self.tell_readers();
        }
        &mut self.store
    }
}

impl CellStore {
    pub(crate) fn of(store: sheetwrite_engine::CellStore) -> Self {
        let watched = WatchedStore {
            store: ManuallyDrop::new(store),
            readers: Vec::new(),
        };
        Self(watched, FindSession::default())
    }
}

/// The engine frees the store. Freeing it here would compile all the code for
/// that a second time, 15 KB of the first download.
impl Drop for WatchedStore {
    #[expect(
        unsafe_code,
        reason = "`ManuallyDrop` gives its value back only this way"
    )]
    fn drop(&mut self) {
        // SAFETY: `drop` runs once, and nothing uses the store after it.
        let store = unsafe { ManuallyDrop::take(&mut self.store) };

        store.free();
    }
}
