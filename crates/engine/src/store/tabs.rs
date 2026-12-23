use super::transfer::sheet_handle;
use crate::calc::{is_external_sheet, sheet_name_key};
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::transfer::{Reader, TransferResult, Writer};
use rustc_hash::FxHashMap;
use sheetwrite_document::SheetId;
use std::borrow::Cow;

/// The name, the id and the place of each sheet of a workbook. A removed sheet
/// keeps its slot, so that handles stay valid; the sheets of linked workbooks
/// have a name but are not tabs.
#[derive(Default)]
pub(crate) struct Tabs {
    names: Vec<String>,
    /// `None` for a sheet that has no name yet, is gone or belongs to a linked
    /// workbook.
    ids: Vec<Option<SheetId>>,
    alive: Vec<bool>,
    /// Live sheet handles in workbook tab order, which 3-D references span.
    /// `None` means ascending handle order: tabs that were only ever appended
    /// cost one pointer and no heap. The list exists once the host reorders.
    #[expect(
        clippy::box_collection,
        reason = "boxed so the field stays one pointer: a bare `Vec` header would grow every store, and most workbooks never reorder tabs"
    )]
    order: Option<Box<Vec<SheetHandle>>>,
    /// By [`sheet_name_key`].
    by_name: FxHashMap<String, SheetHandle>,
}

impl Tabs {
    /// One name for each slot, empty when its sheet has none.
    pub(crate) fn names(&self) -> &[String] {
        &self.names
    }

    pub(super) const fn by_name(&self) -> &FxHashMap<String, SheetHandle> {
        &self.by_name
    }

    pub(super) fn id(&self, sheet: SheetHandle) -> Option<&SheetId> {
        self.ids.get(sheet.index())?.as_ref()
    }

    /// Looks through all sheets: a second index would have to follow each change.
    pub(super) fn with_id(&self, sheet_id: &SheetId) -> Option<SheetHandle> {
        let index = self
            .ids
            .iter()
            .position(|id| id.as_ref() == Some(sheet_id))?;
        Some(SheetHandle::from_index(index))
    }

    /// Whether `sheet` names a sheet that exists and has not been removed.
    /// Handles come from the host and from formulas bound before a removal,
    /// so one may name no sheet.
    pub(crate) fn is_live(&self, sheet: SheetHandle) -> bool {
        self.alive.get(sheet.index()) == Some(&true)
    }

    pub(super) fn called(&self, name: &str) -> Option<SheetHandle> {
        self.by_name.get(&sheet_name_key(name)).copied()
    }

    /// Live sheet handles in tab order.
    pub(super) fn order(&self) -> Cow<'_, [SheetHandle]> {
        match &self.order {
            Some(order) => Cow::Borrowed(order.as_slice()),
            None => Cow::Owned(
                SheetHandle::all(&self.alive)
                    .filter(|&handle| self.alive[handle])
                    .collect(),
            ),
        }
    }

    /// The one rule for naming a sheet: the sheet is live and the name is
    /// nonempty and held by no other sheet, case-insensitively. Returns the
    /// name's lookup key when admitted.
    pub(super) fn admitted_name_key(&self, sheet: SheetHandle, name: &str) -> Option<String> {
        if name.is_empty() || !self.is_live(sheet) {
            return None;
        }

        let name_key = sheet_name_key(name);
        let held_by_other = self
            .by_name
            .get(&name_key)
            .is_some_and(|holder| *holder != sheet);
        (!held_by_other).then_some(name_key)
    }

    /// Adds the last tab, without a name.
    pub(super) fn add(&mut self) -> SheetHandle {
        let sheet = SheetHandle::from_index(self.names.len());
        self.names.push(String::new());
        self.ids.push(None);
        self.alive.push(true);
        if let Some(order) = &mut self.order {
            order.push(sheet);
        }

        sheet
    }

    /// Gives a sheet its name and id, also the first ones. Returns the old name.
    /// `name_key` is what [`Self::admitted_name_key`] returned for `name`.
    pub(super) fn rename(
        &mut self,
        sheet: SheetHandle,
        sheet_id: SheetId,
        name: &str,
        name_key: String,
    ) -> String {
        self.ids[sheet] = Some(sheet_id);
        self.by_name.retain(|_, held| *held != sheet);
        self.by_name.insert(name_key, sheet);
        std::mem::replace(&mut self.names[sheet], name.to_owned())
    }

    /// Names `sheet`, which was just added, as a sheet of a linked workbook. It
    /// is not a tab, so it leaves the order.
    pub(super) fn link(&mut self, sheet: SheetHandle, name: String, name_key: String) {
        let mut order = self.order().into_owned();
        order.retain(|&tab| tab != sheet);
        self.order = Some(Box::new(order));
        self.by_name.insert(name_key, sheet);
        self.names[sheet] = name;
    }

    /// Returns the id it had.
    pub(super) fn remove(&mut self, sheet: SheetHandle) -> Option<SheetId> {
        self.by_name.retain(|_, held| *held != sheet);
        self.names[sheet].clear();
        self.alive[sheet] = false;
        if let Some(order) = &mut self.order {
            order.retain(|&tab| tab != sheet);
        }

        self.ids[sheet].take()
    }

    /// Gives the slot of the removed sheet `retired` to the last added sheet,
    /// which has no name yet and is the last tab.
    pub(super) fn revive(&mut self, retired: SheetHandle) {
        let mut order = self.order().into_owned();
        if let Some(tab) = order.last_mut() {
            *tab = retired;
        }
        self.order = Some(Box::new(order));
        self.names.pop();
        self.ids.pop();
        self.alive.swap_remove(retired.index());
    }

    /// Returns whether the order changed, or `None` when `order` doesn't list
    /// each tab once.
    pub(super) fn reorder(&mut self, order: &[u32]) -> Option<bool> {
        let mut seen = vec![false; self.alive.len()];
        let current = self.order();
        let valid = order.len() == current.len()
            && order.iter().all(|&raw| {
                let tab = SheetHandle::from_raw(raw);
                let fresh = self.is_live(tab) && !seen[tab];
                if fresh {
                    seen[tab] = true;
                }
                fresh
            });
        if !valid {
            return None;
        }

        if order
            .iter()
            .copied()
            .eq(current.iter().map(|tab| tab.raw()))
        {
            return Some(false);
        }

        let tabs = order.iter().copied().map(SheetHandle::from_raw).collect();
        self.order = Some(Box::new(tabs));
        Some(true)
    }

    pub(super) fn add_memory_stats(&self, stats: &mut MemoryOwnerStats) {
        stats.add_vec::<String>(self.names.len(), self.names.capacity());
        for name in &self.names {
            stats.add_payload(name.len(), name.capacity());
        }
        stats.add_vec::<bool>(self.alive.len(), self.alive.capacity());
        if let Some(order) = &self.order {
            stats.add_payload(size_of::<Vec<u32>>(), size_of::<Vec<u32>>());
            stats.add_vec::<u32>(order.len(), order.capacity());
        }

        stats.add_vec::<Option<SheetId>>(self.ids.len(), self.ids.capacity());
        for id in self.ids.iter().flatten() {
            stats.add_payload(id.as_str().len(), id.as_str().len());
        }
        stats.add_hash_table::<String, usize>(self.by_name.len(), self.by_name.capacity());
        for key in self.by_name.keys() {
            stats.add_payload(key.len(), key.capacity());
        }
    }

    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut tabs = Self::default();
        for _ in 0..input.count()? {
            tabs.names.push(input.text()?);
            tabs.ids.push(SheetId::new(&input.text()?));
            tabs.alive.push(input.bool()?);
        }
        tabs.read_order(input)?;
        for _ in 0..input.count()? {
            let key = input.text()?;
            tabs.by_name
                .insert(key, sheet_handle(input, tabs.names.len())?);
        }

        Ok(tabs)
    }

    /// Reads the tab order, which lists each live sheet once; sheets of
    /// linked workbooks hold values but are not tabs. 3-D reference spans
    /// resolve in this order, while sheet handles stay independent of it.
    fn read_order(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let sheets = self.names.len();
        let mut placed = vec![false; sheets];
        let order = (0..input.count()?)
            .map(|_| {
                let handle = sheet_handle(input, sheets)?;
                if !self.alive[handle] || std::mem::replace(&mut placed[handle], true) {
                    return Err("invalid transferred tab order".to_owned());
                }
                Ok(handle)
            })
            .collect::<TransferResult<Vec<_>>>()?;
        let tabs = self
            .alive
            .iter()
            .zip(&self.names)
            .filter(|&(&alive, name)| alive && !is_external_sheet(name))
            .count();
        if order.len() != tabs {
            return Err("invalid transferred tab order".into());
        }

        if order != self.order().as_ref() {
            self.order = Some(Box::new(order));
        }
        Ok(())
    }

    pub(super) fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.names.len());
        for ((name, id), &alive) in self.names.iter().zip(&self.ids).zip(&self.alive) {
            out.text(name);
            out.text(id.as_ref().map_or("", SheetId::as_str));
            out.bool(alive);
        }

        let order = self.order();
        out.usize(order.len());
        for &handle in order.iter() {
            out.u32(handle.raw());
        }

        out.usize(self.by_name.len());
        for (key, &handle) in &self.by_name {
            out.text(key);
            out.usize(handle.index());
        }
    }
}
