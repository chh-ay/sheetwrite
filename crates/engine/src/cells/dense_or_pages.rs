//! Moves a sheet's cells between one dense piece and pages.

use super::{
    copy_calculated_column, dense_source, try_dense_buffers, CellStorage, DirtyRowWrite,
    PagedStorage, RawCells, DEFAULT_PAGE_CHUNK_ROWS, KIND_EMPTY,
};

/// Each column with a cell in a chunk of rows takes a whole page, so one filled row of a local
/// sheet costs this many cells at most.
const LOCAL_CHUNK_CELLS_MAX: usize = 1 << 20;

pub(super) const fn local_chunk_rows(n_cols: usize) -> usize {
    let columns = if n_cols == 0 { 1 } else { n_cols };
    let rows = LOCAL_CHUNK_CELLS_MAX.div_euclid(columns);
    if rows < DEFAULT_PAGE_CHUNK_ROWS {
        rows
    } else {
        DEFAULT_PAGE_CHUNK_ROWS
    }
}

impl CellStorage {
    /// Moves a dense sheet's cells into local pages, one column at a time:
    /// empty unstyled cells allocate nothing, and calculated values move to
    /// calculated blocks. On error the dense cells stay as they were.
    pub(crate) fn convert_to_local_paged(&mut self) -> Result<(), String> {
        self.changed();
        if self.paged.is_some() {
            return Ok(());
        }

        let mut paged = PagedStorage::new_local(local_chunk_rows(self.n_cols))?;
        let rows = self.row_count;
        let mut live = Vec::new();
        for column in 0..self.n_cols {
            let base = self.column_start(column);
            live.clear();
            live.extend(
                (0..rows).filter(|&row| {
                    self.kind[base + row] != KIND_EMPTY || self.style[base + row] != 0
                }),
            );
            let cell = |index: usize| {
                let row = live[index];
                let (kind, payload) = dense_source(self.kind[base + row], self.payload[base + row]);
                (row, kind, payload, self.style[base + row])
            };
            paged.write_column(column, live.len(), &cell, DirtyRowWrite::Update);
            let kinds = &self.kind[base..base + rows];
            let payloads = &self.payload[base..base + rows];
            copy_calculated_column(RawCells { kinds, payloads }, &live, column, &mut paged)?;
        }

        self.kind = Vec::new();
        self.payload = Vec::new();
        self.style = Vec::new();
        self.dense_calculated_cells = 0;
        self.set_row_count(rows);
        self.paged = Some(Box::new(paged));
        Ok(())
    }

    /// The cells that this storage has taken memory for, empty ones included.
    pub(crate) fn cells_with_room(&self) -> usize {
        self.paged
            .as_ref()
            .map_or(self.kind.len(), |paged| paged.cells_in_pages())
    }

    /// Whether a local sheet's pages take a fair part of what dense cells would.
    pub(crate) fn is_worth_dense_cells(&self) -> bool {
        const FAIR_PART: usize = 4;
        let cells = self.row_count.saturating_mul(self.n_cols);
        self.is_local_paged() && self.cells_with_room() >= cells.div_ceil(FAIR_PART)
    }

    /// Moves a local sheet's cells into dense slots, the reverse of
    /// [`Self::convert_to_local_paged`]. On error the pages stay as they were.
    pub(crate) fn convert_to_dense(&mut self) -> Result<(), String> {
        debug_assert!(!self.is_datasource_paged(), "a datasource owns its pages");
        if self.paged.is_none() {
            return Ok(());
        }

        let (mut kind, mut payload, mut style) = try_dense_buffers(self.n_cols, self.row_count)?;
        let mut calculated_cells = 0;
        let mut start = 0;
        while start < kind.len() {
            let run = self.tile_run(start, kind.len());
            let cells = start..run.end;
            calculated_cells += run.copy_to_dense(
                &mut kind[cells.clone()],
                &mut payload[cells.clone()],
                &mut style[cells],
            );
            start = run.end;
        }

        self.changed();
        self.kind = kind;
        self.payload = payload;
        self.style = style;
        self.dense_calculated_cells = calculated_cells;
        self.paged = None;
        Ok(())
    }
}
