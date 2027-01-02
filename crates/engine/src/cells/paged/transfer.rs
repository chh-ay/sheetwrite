//! A paged sheet's memory transfer: the page records, clean pages, dirty
//! overlay, calculated blocks and pins, written and read in one fixed order.

use std::cell::Cell;

use sheetwrite_base::{Area, CellPos, Col, Row};

use super::super::transfer::{all_source_kinds, source_kind, INVALID_SOURCE_KIND};
use super::{
    CalculatedBlock, CleanPage, Directory, DirtyBlock, DirtySlot, PageRecord, PageState,
    PagedStorage, RevisionSlots, SingleBlock, ToCome, BITS_PER_WORD, FREE_ENTRY,
};
use crate::slab_id::SlabId;
use crate::transfer::{Reader, TransferResult, Writer};

/// The transfer error of a dirty row offset past a page.
const INVALID_DIRTY_ROW: &str = "invalid transferred dirty row";

/// First and last row, first and last column of each area.
fn read_areas(numbers: &[u32]) -> TransferResult<ToCome> {
    let (corners, []) = numbers.as_chunks::<4>() else {
        return Err("invalid transferred areas of a source".into());
    };
    let areas = corners.iter().map(|&[top, bottom, left, right]| {
        let first = Row::new(top).zip(Col::new(left))?;
        let last = Row::new(bottom).zip(Col::new(right))?;
        let [first, last] = [first, last].map(|(row, col)| CellPos { row, col });
        Some(Area::new(first, last))
    });
    let areas = areas.collect::<Option<Vec<_>>>();
    Ok(ToCome::of(
        areas.ok_or("invalid transferred areas of a source")?,
    ))
}

impl PagedStorage {
    fn write_record_transfer(&self, out: &mut Writer) {
        out.usize(self.records.len());
        for record in &self.records {
            for value in [
                record.column,
                record.page,
                record.clean.raw(),
                record.previous.raw(),
                record.next.raw(),
                record.state as u32,
                u32::from(record.pins),
            ] {
                out.u32(value);
            }
            out.u64(record.last_access.get());
        }
        out.ids(&self.free_records);
    }

    /// Writes the clean pages. A free page is reset before reuse, so a
    /// transfer drops its rows: releasing memory then also returns the pages
    /// that evictions, row deletes and shrinking local sheets left free.
    fn write_clean_transfer(&self, out: &mut Writer) {
        let mut free = vec![false; self.clean.len()];
        for &id in &self.free_clean {
            free[id.index()] = true;
        }
        out.usize(self.clean.len());
        for (page, is_free) in self.clean.iter().zip(free) {
            let empty = CleanPage::default();
            let clean = if is_free { &empty } else { page };
            out.bytes(&clean.kind);
            out.words(&clean.payload);
            out.ints(&clean.style);
            out.words(&clean.loaded);
        }
        out.ids(&self.free_clean);
    }

    pub(in crate::cells) fn write_transfer(&self, out: &mut Writer) {
        out.usize(self.chunk_rows);
        out.usize(self.byte_budget);
        out.usize(self.max_dirty_cells);

        self.pages.write_transfer(out);
        self.write_record_transfer(out);

        self.write_clean_transfer(out);

        self.dirty.write_transfer(out);
        out.usize(self.dirty_blocks.len());
        for block in &self.dirty_blocks {
            out.u32(block.column);
            out.u32(block.block);
            let offsets: Vec<u32> = block.offsets.iter().map(|&offset| offset.into()).collect();
            out.ints(&offsets);
            out.ids(&block.slots);
        }
        out.ids(&self.free_dirty_blocks);
        out.usize(self.single_blocks.len());
        for single in &self.single_blocks {
            out.u32(single.column);
            out.u32(single.block);
        }
        out.ids(&self.free_single_blocks);

        out.usize(self.slots.len());
        for slot in &self.slots {
            out.u64(slot.payload);
            out.u64(slot.revision);
            for value in [
                slot.style,
                slot.block,
                slot.revision_index,
                u32::from(slot.offset),
                u32::from(slot.kind),
            ] {
                out.u32(value);
            }
        }
        out.ids(&self.free_slots);

        out.usize(self.revisions.len());
        for list in &self.revisions {
            out.u64(list.revision);
            out.ids(&list.slots);
        }

        self.calculated.write_transfer(out);
        out.usize(self.calculated_blocks.len());
        for block in &self.calculated_blocks {
            out.u32(block.column);
            out.u32(block.block);
            out.u32(block.cells);
            out.words(&block.values);
        }
        out.ids(&self.free_calculated_blocks);

        out.ids(&self.read_pins);
        out.ids(&self.viewport_pins);
        out.u32(self.lru_head.raw());
        out.u32(self.lru_tail.raw());
        out.u64(self.clock.get());
        out.u64(self.eviction_candidate_checks);
        out.u64(self.evictions);
        let corners = self.to_come.areas().into_iter().flat_map(|area| {
            let (first, last) = (area.first(), area.last());
            let rows = [first.row.index(), last.row.index()];
            rows.into_iter()
                .chain([first.col.index(), last.col.index()])
        });
        out.ints(&corners.collect::<Vec<u32>>());
    }

    pub(in crate::cells) fn read_transfer(input: &mut Reader<'_>) -> TransferResult<Self> {
        let mut paged = Self::new(input.usize()?, input.usize()?, input.usize()?)?;
        paged.pages = Directory::read_transfer(input)?;
        paged.read_page_records(input)?;
        paged.read_clean_pages(input)?;
        paged.read_dirty_overlay(input)?;
        paged.read_calculated_blocks(input)?;

        paged.read_pins = input.ids()?;
        paged.viewport_pins = input.ids()?;
        paged.lru_head = SlabId::from_raw(input.u32()?);
        paged.lru_tail = SlabId::from_raw(input.u32()?);
        paged.clock.set(input.u64()?);
        paged.eviction_candidate_checks = input.u64()?;
        paged.evictions = input.u64()?;
        paged.to_come = read_areas(&input.ints()?)?;

        Ok(paged)
    }

    fn read_page_records(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        for _ in 0..input.count()? {
            let mut fields = [0u32; 7];
            for field in &mut fields {
                *field = input.u32()?;
            }
            let [column, page, clean, previous, next, state, pins] = fields;
            self.records.push(PageRecord {
                column,
                page,
                clean: SlabId::from_raw(clean),
                previous: SlabId::from_raw(previous),
                next: SlabId::from_raw(next),
                last_access: Cell::new(input.u64()?),
                state: PageState::from_transfer(state).ok_or("invalid transferred page state")?,
                pins: u8::try_from(pins).map_err(|_| "invalid transferred page pins")?,
            });
        }
        self.free_records = input.ids()?;
        Ok(())
    }

    /// Reads the clean pages and their free list. Each page holds a whole
    /// chunk of rows, or none when it is free.
    fn read_clean_pages(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let rows = self.chunk_rows;
        for _ in 0..input.count()? {
            let clean = CleanPage {
                kind: input.bytes()?,
                payload: input.words()?,
                style: input.ints()?,
                loaded: input.words()?,
            };
            let empty = clean.kind.is_empty()
                && clean.payload.is_empty()
                && clean.style.is_empty()
                && clean.loaded.is_empty();
            let full = clean.kind.len() == rows
                && clean.payload.len() == rows
                && clean.style.len() == rows
                && clean.loaded.len() == rows.div_ceil(BITS_PER_WORD);
            if !empty && !full {
                return Err("invalid transferred page chunk".into());
            }
            if !all_source_kinds(&clean.kind) {
                return Err(INVALID_SOURCE_KIND.into());
            }
            self.clean.push(clean);
        }
        self.free_clean = input.ids()?;
        let mut free = vec![false; self.clean.len()];
        for &id in &self.free_clean {
            *free
                .get_mut(id.index())
                .ok_or("invalid transferred free page")? = true;
        }
        // Only a free page may arrive without its rows.
        if self
            .clean
            .iter()
            .zip(&free)
            .any(|(clean, &is_free)| clean.kind.is_empty() && !is_free)
        {
            return Err("invalid transferred page chunk".into());
        }
        Ok(())
    }

    /// Reads the dirty overlay: its directory, blocks, single-cell blocks,
    /// slots and revision lists, with their free lists.
    fn read_dirty_overlay(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        self.dirty = Directory::read_transfer(input)?;
        for _ in 0..input.count()? {
            let mut block = DirtyBlock::new(input.u32()?, input.u32()?);
            block.offsets = input
                .ints()?
                .into_iter()
                .map(|offset| u16::try_from(offset).map_err(|_| INVALID_DIRTY_ROW))
                .collect::<Result<_, _>>()?;
            block.slots = input.ids()?;

            if block.offsets.len() != block.slots.len() {
                return Err("invalid transferred dirty block".into());
            }

            block.rebuild_bands();
            self.dirty_blocks.push(block);
        }
        self.free_dirty_blocks = input.ids()?;
        for _ in 0..input.count()? {
            self.single_blocks.push(SingleBlock {
                column: input.u32()?,
                block: input.u32()?,
            });
        }
        self.free_single_blocks = input.ids()?;

        for _ in 0..input.count()? {
            let payload = input.u64()?;
            let revision = input.u64()?;
            let mut fields = [0u32; 5];
            for field in &mut fields {
                *field = input.u32()?;
            }
            let [style, block, revision_index, offset, kind] = fields;
            self.slots.push(DirtySlot {
                payload,
                revision,
                style,
                block,
                revision_index,
                offset: u16::try_from(offset).map_err(|_| INVALID_DIRTY_ROW)?,
                kind: source_kind(kind).ok_or(INVALID_SOURCE_KIND)?,
            });
        }
        self.free_slots = input.ids()?;

        for _ in 0..input.count()? {
            self.revisions.push(RevisionSlots {
                revision: input.u64()?,
                slots: input.ids()?,
            });
        }
        Ok(())
    }

    /// Reads the calculated-value overlay: its directory and blocks, with
    /// their free list.
    fn read_calculated_blocks(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        self.calculated = Directory::read_transfer(input)?;
        for _ in 0..input.count()? {
            let block = CalculatedBlock {
                column: input.u32()?,
                block: input.u32()?,
                cells: input.u32()?,
                values: input.words()?,
            };
            let is_live = block.column != FREE_ENTRY;
            if is_live && block.values.len() != self.calculated_rows() {
                return Err("invalid transferred calculated block".into());
            }
            self.calculated_blocks.push(block);
        }
        self.free_calculated_blocks = input.ids()?;
        Ok(())
    }
}
