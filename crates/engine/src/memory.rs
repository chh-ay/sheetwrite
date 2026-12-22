//! Versioned, non-overlapping logical/capacity accounting for store-owned WASM data.
//!
//! Vector capacities are exact (`capacity * size_of::<T>()`). Hash-table bytes use
//! the stable v1 estimate `(key + value + one control byte) * reported capacity`;
//! allocator headers, alignment, and implementation-private group padding remain
//! outside the logical store contract and are reported by the host as allocator
//! margin rather than invented from `size_of_val`.

use crate::convert::f64_from_usize;

pub(crate) const STORE_MEMORY_SCHEMA_VERSION: u32 = 3;
pub(crate) const HASH_TABLE_ESTIMATE_VERSION: u32 = 1;
pub(crate) const STORE_MEMORY_OWNER_COUNT: usize = 19;

pub(crate) const DENSE_KINDS: usize = 0;
pub(crate) const DENSE_PAYLOADS: usize = 1;
pub(crate) const DENSE_STYLES: usize = 2;
pub(crate) const PAGED_KINDS: usize = 3;
pub(crate) const PAGED_PAYLOADS: usize = 4;
pub(crate) const PAGED_STYLES: usize = 5;
pub(crate) const PAGED_LOADED_BITMAPS: usize = 6;
pub(crate) const PAGED_DIRTY_BITMAPS: usize = 7;
pub(crate) const PAGED_INDEXES: usize = 8;
pub(crate) const STRING_POOL_UTF8: usize = 9;
pub(crate) const STRING_POOL_SPANS: usize = 10;
pub(crate) const STRING_INDEX: usize = 11;
pub(crate) const FORMULAS: usize = 12;
pub(crate) const DEPENDENCY_NODES: usize = 13;
pub(crate) const DEPENDENCY_EDGES: usize = 14;
pub(crate) const SHEET_INDEXES_METADATA: usize = 15;
pub(crate) const SPILL_RANGES: usize = 16;
pub(crate) const SPILL_OWNERS: usize = 17;
pub(crate) const SPILL_BLOCKERS: usize = 18;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MemoryOwnerStats {
    pub(crate) logical_bytes: usize,
    pub(crate) allocated_bytes: usize,
    pub(crate) entries: usize,
}

impl MemoryOwnerStats {
    pub(crate) const fn add(&mut self, other: Self) {
        self.logical_bytes = self.logical_bytes.saturating_add(other.logical_bytes);
        self.allocated_bytes = self.allocated_bytes.saturating_add(other.allocated_bytes);
        self.entries = self.entries.saturating_add(other.entries);
    }

    pub(crate) const fn add_vec<T>(&mut self, count: usize, capacity: usize) {
        self.logical_bytes = self
            .logical_bytes
            .saturating_add(count.saturating_mul(size_of::<T>()));
        self.allocated_bytes = self
            .allocated_bytes
            .saturating_add(capacity.saturating_mul(size_of::<T>()));
        self.entries = self.entries.saturating_add(count);
    }

    pub(crate) const fn add_hash_table<K, V>(&mut self, count: usize, capacity: usize) {
        let bucket_bytes = size_of::<K>()
            .saturating_add(size_of::<V>())
            .saturating_add(1);

        self.logical_bytes = self
            .logical_bytes
            .saturating_add(count.saturating_mul(bucket_bytes));
        self.allocated_bytes = self
            .allocated_bytes
            .saturating_add(capacity.saturating_mul(bucket_bytes));
        self.entries = self.entries.saturating_add(count);
    }

    pub(crate) const fn add_payload(&mut self, logical_bytes: usize, allocated_bytes: usize) {
        self.logical_bytes = self.logical_bytes.saturating_add(logical_bytes);
        self.allocated_bytes = self.allocated_bytes.saturating_add(allocated_bytes);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StoreMemoryStats {
    pub(crate) owners: [MemoryOwnerStats; STORE_MEMORY_OWNER_COUNT],
}

impl Default for StoreMemoryStats {
    fn default() -> Self {
        Self {
            owners: [MemoryOwnerStats::default(); STORE_MEMORY_OWNER_COUNT],
        }
    }
}

impl StoreMemoryStats {
    pub(crate) const fn owner_mut(&mut self, owner: usize) -> &mut MemoryOwnerStats {
        &mut self.owners[owner]
    }

    pub(crate) fn logical_bytes(&self) -> usize {
        self.owners.iter().fold(0usize, |total, owner| {
            total.saturating_add(owner.logical_bytes)
        })
    }

    pub(crate) fn allocated_bytes(&self) -> usize {
        self.owners.iter().fold(0usize, |total, owner| {
            total.saturating_add(owner.allocated_bytes)
        })
    }

    /// Flat protocol consumed by `packages/core/src/resource-accounting.ts`:
    /// `[schema, ownerCount, hashEstimateVersion, owner(logical, allocated, entries)*, totals]`.
    pub(crate) fn encode(&self) -> Vec<f64> {
        let mut encoded = Vec::with_capacity(5 + STORE_MEMORY_OWNER_COUNT * 3);

        encoded.push(f64::from(STORE_MEMORY_SCHEMA_VERSION));
        encoded.push(f64_from_usize(STORE_MEMORY_OWNER_COUNT));
        encoded.push(f64::from(HASH_TABLE_ESTIMATE_VERSION));

        for owner in &self.owners {
            encoded.push(f64_from_usize(owner.logical_bytes));
            encoded.push(f64_from_usize(owner.allocated_bytes));
            encoded.push(f64_from_usize(owner.entries));
        }

        encoded.push(f64_from_usize(self.logical_bytes()));
        encoded.push(f64_from_usize(self.allocated_bytes()));

        encoded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::excel_integer;
    use crate::CellStore;

    fn owner(encoded: &[f64], index: usize) -> (usize, usize, usize) {
        let at = 3 + index * 3;
        (
            usize::try_from(excel_integer(encoded[at]).unwrap()).unwrap(),
            usize::try_from(excel_integer(encoded[at + 1]).unwrap()).unwrap(),
            usize::try_from(excel_integer(encoded[at + 2]).unwrap()).unwrap(),
        )
    }

    #[test]
    fn bulk_string_compaction_releases_only_admitted_owner_slack() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(1, 3_000);

        for row in 0..3_000 {
            store.set_string(sheet, row, 0, &format!("unique-string-{row:04}"), 0);
        }

        let before = store.memory_stats();
        store.compact_string_storage();
        let after = store.memory_stats();

        for index in 0..STORE_MEMORY_OWNER_COUNT {
            assert_eq!(
                owner(&after, index).0,
                owner(&before, index).0,
                "owner {index} logical bytes changed during compaction"
            );
            assert!(owner(&after, index).1 <= owner(&before, index).1);
        }
        assert!(
            owner(&after, STRING_POOL_UTF8).1 < owner(&before, STRING_POOL_UTF8).1
                || owner(&after, STRING_POOL_SPANS).1 < owner(&before, STRING_POOL_SPANS).1
                || owner(&after, STRING_INDEX).1 < owner(&before, STRING_INDEX).1
        );
        assert_eq!(
            store.get_cell(sheet, 2_999, 0).string().as_deref(),
            Some("unique-string-2999")
        );
    }

    #[test]
    fn spill_anchors_owners_and_blockers_have_disjoint_capacity_owners() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 1000);
        for row in 0..1000 {
            store.set_number(sheet, row, 0, f64_from_usize(row + 1), 0);
        }
        store.set_formula(sheet, 0, 1, "=A1:A1000", 0);
        store.recompute(sheet);

        // Ownership is one run per spilled column, whatever the spill's
        // height: the boxed run table, one column record and its one run.
        let materialized = store.memory_stats();
        assert_eq!(owner(&materialized, SPILL_RANGES).2, 1);
        assert_eq!(owner(&materialized, SPILL_OWNERS).2, 3);
        assert!(owner(&materialized, SPILL_OWNERS).0 <= 160);
        assert_eq!(owner(&materialized, SPILL_BLOCKERS).2, 0);

        // A source write inside the spill obstructs it: the anchor keeps its
        // attempt, now listed as incomplete, owns nothing, and the run storage is
        // released.
        store.set_number(sheet, 500, 1, 7.0, 0);
        store.recompute(sheet);
        let obstructed = store.memory_stats();
        assert_eq!(owner(&obstructed, SPILL_RANGES).2, 2);
        assert_eq!(owner(&obstructed, SPILL_OWNERS), (0, 0, 0));
        store.clear_cell(sheet, 500, 1, 0);
        store.recompute(sheet);
        assert_eq!(owner(&store.memory_stats(), SPILL_OWNERS).2, 3);

        assert!(store.set_spill_blockers(sheet, &[1, 1, 1, 1]));
        store.recompute(sheet);
        let blocked = store.memory_stats();
        assert_eq!(owner(&blocked, SPILL_RANGES).2, 2);
        assert_eq!(owner(&blocked, SPILL_OWNERS).2, 0);
        assert_eq!(owner(&blocked, SPILL_BLOCKERS).2, 1);
    }
}
