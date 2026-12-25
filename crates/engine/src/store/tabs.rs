use super::sheets::KeptSheet;
use super::transfer::sheet_handle;
use crate::calc::{is_external_sheet, sheet_name_key};
use crate::memory::MemoryOwnerStats;
use crate::sheet_handle::SheetHandle;
use crate::transfer::{Reader, TransferResult, Writer};
use rustc_hash::FxHashMap;
use sheetwrite_document::SheetId;
use std::borrow::Cow;

/// A removed sheet keeps its slot, so that handles stay valid; the sheets of linked workbooks have
/// a name but are not tabs.
#[derive(Default)]
pub(crate) struct Tabs {
    names: Vec<String>,
    /// `None` for a sheet that has no name yet, is gone, or belongs to a linked workbook that
    /// isn't in the document.
    ids: Vec<Option<SheetId>>,
    alive: Vec<bool>,
    /// 3-D references span the tabs in this order. `None` means ascending handle order: the list
    /// exists once the host reorders.
    #[expect(
        clippy::box_collection,
        reason = "boxed so the field stays one pointer: a bare `Vec` header would grow every store, and most workbooks never reorder tabs"
    )]
    order: Option<Box<Vec<SheetHandle>>>,
    /// By [`sheet_name_key`].
    by_name: FxHashMap<String, SheetHandle>,
    /// Sheets that an undo can bring back.
    removed: FxHashMap<SheetId, RemovedSheet>,
}

/// Where a removed sheet was and how large. Whoever holds its handle finds it there
/// again when it comes back.
pub(super) struct RemovedSheet {
    pub(super) sheet: SheetHandle,
    pub(super) n_cols: usize,
    pub(super) row_count: usize,
    /// While its edit may be taken back.
    pub(super) kept: Option<Box<KeptSheet>>,
    /// Names that read another linked workbook since this one went.
    pub(super) respelled_names: Vec<RespelledName>,
}

/// A defined name with its formula, which names a linked workbook.
pub(super) struct RespelledName {
    pub(super) name: String,
    /// As [`NameInput`](super::names::NameInput) has it.
    pub(super) scope: i32,
    pub(super) before: String,
    pub(super) after: String,
}

impl Tabs {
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

    /// Handles come from the host and from formulas bound before a removal, so one may name no
    /// sheet.
    pub(crate) fn is_live(&self, sheet: SheetHandle) -> bool {
        self.alive.get(sheet.index()) == Some(&true)
    }

    pub(super) fn called(&self, name: &str) -> Option<SheetHandle> {
        self.by_name.get(&sheet_name_key(name)).copied()
    }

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

    /// Returns the name's lookup key, or `None` unless the sheet is live and the name is nonempty
    /// and held by no other sheet, case-insensitively.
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

    /// Returns the old name. `name_key` is what [`Self::admitted_name_key`] returned for `name`.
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

    /// The new sheet becomes one of a linked workbook, which is not a tab, so it leaves the order.
    pub(super) fn link(
        &mut self,
        sheet: SheetHandle,
        sheet_id: Option<SheetId>,
        name: String,
        name_key: String,
    ) {
        let mut order = self.order().into_owned();
        order.retain(|&tab| tab != sheet);
        self.order = Some(Box::new(order));
        self.by_name.insert(name_key, sheet);
        self.names[sheet] = name;
        self.ids[sheet] = sheet_id;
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

    pub(super) fn keep_place_of(&mut self, sheet_id: SheetId, removed: RemovedSheet) {
        self.removed.insert(sheet_id, removed);
    }

    pub(super) fn keep_respelled_names(&mut self, sheet_id: &SheetId, names: Vec<RespelledName>) {
        if let Some(removed) = self.removed.get_mut(sheet_id) {
            removed.respelled_names = names;
        }
    }

    pub(super) fn take_respelled_names(&mut self, sheet_id: &SheetId) -> Vec<RespelledName> {
        let removed = self.removed.get_mut(sheet_id);
        removed.map_or_else(Vec::new, |before| {
            std::mem::take(&mut before.respelled_names)
        })
    }

    /// `None` for a sheet that wasn't removed here, or is there again.
    pub(super) fn place_before_removal(&self, sheet_id: &SheetId) -> Option<&RemovedSheet> {
        let removed = self.removed.get(sheet_id);
        removed.filter(|before| !self.is_live(before.sheet))
    }

    /// Those that were kept and are there again.
    pub(super) fn take_kept_sheets(&mut self) -> Vec<(SheetHandle, KeptSheet)> {
        let alive = &self.alive;
        let back = self
            .removed
            .values_mut()
            .filter(|before| alive[before.sheet]);
        back.filter_map(|before| Some((before.sheet, *before.kept.take()?)))
            .collect()
    }

    pub(super) fn forget_kept_sheets(&mut self) {
        for before in self.removed.values_mut() {
            before.kept = None;
        }
    }

    /// Takes back the places of added sheets, which are removed again.
    pub(super) fn shorten_to(&mut self, count: usize) {
        self.names.truncate(count);
        self.ids.truncate(count);
        self.alive.truncate(count);
        self.removed
            .retain(|_, before| before.sheet.index() < count);
    }

    /// Makes a removed sheet the last tab, without a name.
    pub(super) fn bring_back(&mut self, sheet: SheetHandle) {
        let mut order = self.order().into_owned();
        order.push(sheet);
        self.order = Some(Box::new(order));
        self.alive[sheet] = true;
    }

    /// The slot goes to the last added sheet, which has no name yet and is the last tab.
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
        for _ in 0..input.count()? {
            let sheet_id = SheetId::new(&input.text()?).ok_or("a removed sheet has no id")?;
            let removed = RemovedSheet {
                sheet: sheet_handle(input, tabs.names.len())?,
                n_cols: input.usize()?,
                row_count: input.usize()?,
                kept: None,
                respelled_names: (0..input.count()?)
                    .map(|_| {
                        Ok(RespelledName {
                            name: input.text()?,
                            scope: input.u32()?.cast_signed(),
                            before: input.text()?,
                            after: input.text()?,
                        })
                    })
                    .collect::<TransferResult<_>>()?,
            };
            tabs.removed.insert(sheet_id, removed);
        }

        Ok(tabs)
    }

    /// The order holds each live sheet once; sheets of linked workbooks are not tabs. 3-D reference
    /// spans resolve in this order, while sheet handles stay independent of it.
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

        out.usize(self.removed.len());
        for (sheet_id, before) in &self.removed {
            out.text(sheet_id.as_str());
            out.usize(before.sheet.index());
            out.usize(before.n_cols);
            out.usize(before.row_count);
            out.usize(before.respelled_names.len());
            for own in &before.respelled_names {
                out.text(&own.name);
                out.u32(own.scope.cast_unsigned());
                out.text(&own.before);
                out.text(&own.after);
            }
        }
    }
}
