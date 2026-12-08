//! The two-level map from a column and a row block to a slab id that each of
//! paged storage's three directories uses.

use super::NONE;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::memory::MemoryOwnerStats;
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferResult};

/// log2 of the block ids in one directory leaf.
const LEAF_SHIFT: u32 = 6;
/// Block ids per directory leaf: 256 B of ids.
const LEAF_IDS: usize = 1 << LEAF_SHIFT;

/// Maps (column, block) to a slab id or [`NONE`] through two levels:
/// `columns[col][block / LEAF_IDS]` names a leaf of [`LEAF_IDS`] ids in
/// `leaves`. A column's leaf list grows only to its highest touched block, and
/// a leaf is freed when its last id clears, so the directory follows the live
/// blocks rather than the extent a scroll has passed.
#[derive(Default)]
pub(super) struct Directory {
    pub(super) columns: Vec<Vec<u32>>,
    pub(super) leaves: Vec<u32>,
    /// Live ids per leaf.
    pub(super) leaf_ids: Vec<u32>,
    pub(super) free_leaves: Vec<u32>,
}

impl Directory {
    /// The slab id at `col` and `block`, or [`NONE`] when nothing is there.
    #[inline]
    pub(super) fn get(&self, col: usize, block: usize) -> u32 {
        let Some(leaves) = self.columns.get(col) else {
            return NONE;
        };

        match leaves.get(block >> LEAF_SHIFT) {
            None | Some(&NONE) => NONE,
            Some(&leaf) => self.leaves[usize_from_u32(leaf) * LEAF_IDS + (block & (LEAF_IDS - 1))],
        }
    }

    /// Names slab `id` at `col` and `block`, growing the column and taking a
    /// free leaf as needed.
    pub(super) fn set(&mut self, col: usize, block: usize, id: u32) {
        if self.columns.len() <= col {
            self.columns.resize_with(col + 1, Vec::new);
        }

        let leaf_index = block >> LEAF_SHIFT;
        let leaves = &mut self.columns[col];
        if leaves.len() <= leaf_index {
            leaves.resize(leaf_index + 1, NONE);
        }

        if leaves[leaf_index] == NONE {
            let leaf = if let Some(reused) = self.free_leaves.pop() {
                reused
            } else {
                self.leaves.resize(self.leaves.len() + LEAF_IDS, NONE);
                self.leaf_ids.push(0);
                u32_from_usize(self.leaf_ids.len() - 1)
            };
            leaves[leaf_index] = leaf;
        }

        let leaf = usize_from_u32(leaves[leaf_index]);
        let entry = &mut self.leaves[leaf * LEAF_IDS + (block & (LEAF_IDS - 1))];
        self.leaf_ids[leaf] += u32::from(*entry == NONE);
        *entry = id;
    }

    /// Clears the id at `col` and `block`, freeing its leaf when it was the
    /// leaf's last.
    pub(super) fn clear(&mut self, col: usize, block: usize) {
        let leaf_index = block >> LEAF_SHIFT;
        let leaf = usize_from_u32(self.columns[col][leaf_index]);
        let entry = &mut self.leaves[leaf * LEAF_IDS + (block & (LEAF_IDS - 1))];
        if *entry == NONE {
            return;
        }

        *entry = NONE;
        self.leaf_ids[leaf] -= 1;

        if self.leaf_ids[leaf] == 0 {
            self.columns[col][leaf_index] = NONE;
            self.free_leaves.push(u32_from_usize(leaf));
        }
    }

    /// Adds the directory's vectors to `owner`.
    pub(super) fn add_memory_stats(&self, owner: &mut MemoryOwnerStats) {
        owner.add_vec::<Vec<u32>>(self.columns.len(), self.columns.capacity());
        for leaves in &self.columns {
            owner.add_vec::<u32>(leaves.len(), leaves.capacity());
        }
        owner.add_vec::<u32>(self.leaves.len(), self.leaves.capacity());
        owner.add_vec::<u32>(self.leaf_ids.len(), self.leaf_ids.capacity());
        owner.add_vec::<u32>(self.free_leaves.len(), self.free_leaves.capacity());
    }

    /// Writes the directory in the order [`Directory::read_transfer`] reads it.
    pub(super) fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.columns.len());
        for leaves in &self.columns {
            out.ints(leaves);
        }
        out.ints(&self.leaves);
        out.ints(&self.leaf_ids);
        out.ints(&self.free_leaves);
    }

    /// Reads a directory that [`Directory::write_transfer`] wrote.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let columns = (0..input.count()?)
            .map(|_| input.ints())
            .collect::<TransferResult<_>>()?;
        Ok(Self {
            columns,
            leaves: input.ints()?,
            leaf_ids: input.ints()?,
            free_leaves: input.ints()?,
        })
    }
}
