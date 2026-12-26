//! Structural edits of a sheet's cells: inserting and deleting rows and
//! columns. Dense storage copies each run of rows or each column into new
//! buffers; paged storage renumbers its pages and blocks without copying.

use sheetwrite_base::Axis;

use super::{try_dense_buffers, CellStorage, RowRun, KIND_EMPTY};
use crate::convert::usize_from_u32;

/// Rows or columns of a sheet that had `length` of them. It never gets more than Excel's.
pub(crate) fn length_after_insert(length: usize, count: usize, axis: Axis) -> usize {
    length
        .saturating_add(count)
        .min(usize_from_u32(axis.length()))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StorageSize {
    rows: usize,
    columns: usize,
    is_paged: bool,
}

/// `rows` and an eighth more, as far as `cells_max` allows. So a sheet that grows row by row
/// copies its cells only now and then.
fn room_with_spare(rows: usize, n_cols: usize, cells_max: usize) -> usize {
    const SPARE_ROWS_MIN: usize = 64;
    /// A wide sheet would otherwise fill megabytes for its first rows.
    const SPARE_CELLS_MIN: usize = 4_096;

    let least = SPARE_CELLS_MIN.checked_div(n_cols).unwrap_or(0);
    let wanted = rows + rows.div_euclid(8).max(least.min(SPARE_ROWS_MIN));
    cells_max
        .checked_div(n_cols)
        .map_or(rows, |most| wanted.min(most).max(rows))
}

impl CellStorage {
    /// Rebuilds the dense buffers with `new_rows` rows, copying each run of
    /// old rows in every column. On error nothing changes.
    fn rebuild_rows(&mut self, new_rows: usize, runs: &[RowRun]) -> Result<(), String> {
        self.changed();
        let (mut kind, mut payload, mut style) = try_dense_buffers(self.n_cols, new_rows)?;
        self.invalidate_derived();

        for column in 0..self.n_cols {
            let old_base = self.column_start(column);
            let new_base = column * new_rows;
            for run in runs {
                let old = old_base + run.from..old_base + run.from + run.len;
                let new = new_base + run.to..new_base + run.to + run.len;
                kind[new.clone()].copy_from_slice(&self.kind[old.clone()]);
                payload[new.clone()].copy_from_slice(&self.payload[old.clone()]);
                style[new].copy_from_slice(&self.style[old]);
            }
        }

        self.kind = kind;
        self.payload = payload;
        self.style = style;
        self.set_row_count(new_rows);
        Ok(())
    }

    /// Gives the sheet more rows and columns at its end, if it has fewer. They are
    /// empty, and every cell keeps its place and its result. A dense sheet takes at most
    /// `cells_max`, with its spare rows. On error nothing changes.
    pub(crate) fn grow(
        &mut self,
        row_count: usize,
        n_cols: usize,
        cells_max: usize,
    ) -> Result<(), String> {
        self.changed();
        let rows = self.row_count.max(row_count);
        let columns = self.n_cols.max(n_cols);

        if self.is_paged() {
            self.n_cols = columns;
            self.set_row_count(rows);
            return Ok(());
        }

        let has_room =
            rows <= self.column_room && columns.saturating_mul(self.column_room) <= cells_max;
        if has_room {
            self.add_dense_columns(columns)?;
        } else {
            self.set_column_room(room_with_spare(rows, columns, cells_max), columns)?;
        }
        self.row_count = rows;
        Ok(())
    }

    /// How many dense cells the sheet holds memory for, with its spare rows. None in pages.
    pub(crate) const fn dense_cells(&self) -> usize {
        if self.is_paged() {
            0
        } else {
            self.column_start(self.n_cols)
        }
    }

    /// Takes back what [`Self::grow`] and pages for it have changed, once the lines past this
    /// size are blank again. Every result stays. Without memory for dense cells, the sheet
    /// stays in pages and shows the same.
    pub(crate) fn shrink_back(&mut self, before: StorageSize) -> Result<(), String> {
        if self.row_count <= before.rows && self.n_cols <= before.columns {
            return Ok(());
        }

        self.changed();
        self.n_cols = before.columns;
        if self.is_paged() {
            self.set_row_count(before.rows);
            return if before.is_paged {
                Ok(())
            } else {
                self.convert_to_dense()
            };
        }

        // Its last rows become room for later ones.
        self.row_count = before.rows;
        let cells = self.column_start(before.columns);
        self.kind.truncate(cells);
        self.payload.truncate(cells);
        self.style.truncate(cells);
        Ok(())
    }

    pub(crate) const fn storage_size(&self) -> StorageSize {
        StorageSize {
            rows: self.row_count,
            columns: self.n_cols,
            is_paged: self.is_paged(),
        }
    }

    /// Copies each column to a place with room for `column_room` rows, and adds blank
    /// columns up to `n_cols`.
    fn set_column_room(&mut self, column_room: usize, n_cols: usize) -> Result<(), String> {
        let (mut kind, mut payload, mut style) = try_dense_buffers(n_cols, column_room)?;
        for column in 0..self.n_cols {
            let old = self.index(0, column)..self.index(self.row_count, column);
            let new = column * column_room..column * column_room + self.row_count;
            kind[new.clone()].copy_from_slice(&self.kind[old.clone()]);
            payload[new.clone()].copy_from_slice(&self.payload[old.clone()]);
            style[new].copy_from_slice(&self.style[old]);
        }

        self.kind = kind;
        self.payload = payload;
        self.style = style;
        self.column_room = column_room;
        self.n_cols = n_cols;
        Ok(())
    }

    fn add_dense_columns(&mut self, n_cols: usize) -> Result<(), String> {
        let cells = self.column_start(n_cols);
        let added = cells - self.kind.len();
        self.kind
            .try_reserve(added)
            .and_then(|()| self.payload.try_reserve(added))
            .and_then(|()| self.style.try_reserve(added))
            .map_err(|error| format!("no memory for {n_cols} columns: {error}"))?;

        self.kind.resize(cells, KIND_EMPTY);
        self.payload.resize(cells, 0);
        self.style.resize(cells, 0);
        self.n_cols = n_cols;
        Ok(())
    }

    /// Rebuilds the dense buffers with `new_cols` columns. `old_col` names the
    /// old column each new column copies, or `None` for a blank column. On
    /// error nothing changes.
    fn rebuild_cols(
        &mut self,
        new_cols: usize,
        old_col: impl Fn(usize) -> Option<usize>,
    ) -> Result<(), String> {
        self.changed();
        let (mut kind, mut payload, mut style) = try_dense_buffers(new_cols, self.row_count)?;
        self.invalidate_derived();

        let rows = self.row_count;
        for new_col in 0..new_cols {
            let Some(source_col) = old_col(new_col) else {
                continue;
            };
            let old = self.index(0, source_col)..self.index(rows, source_col);
            let new = new_col * rows..(new_col + 1) * rows;
            kind[new.clone()].copy_from_slice(&self.kind[old.clone()]);
            payload[new.clone()].copy_from_slice(&self.payload[old.clone()]);
            style[new].copy_from_slice(&self.style[old]);
        }

        self.kind = kind;
        self.payload = payload;
        self.style = style;
        self.n_cols = new_cols;
        self.set_row_count(rows);
        Ok(())
    }

    /// Shift rows `[at, row_count)` down by `count`, opening a blank gap. Rows that are
    /// pushed past Excel's last one go. On error nothing changes.
    pub(crate) fn insert_rows(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 {
            return Ok(());
        }

        let clamped_at = at.min(self.row_count);
        let old = self.row_count;
        let new_count = length_after_insert(old, count, Axis::Row);
        let moved = new_count.saturating_sub(clamped_at + count);
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                paged.insert_rows(clamped_at, count, clamped_at + moved..old);
            }
            self.set_row_count(new_count);
            return Ok(());
        }

        self.rebuild_rows(
            new_count,
            &[
                RowRun {
                    from: 0,
                    to: 0,
                    len: clamped_at,
                },
                RowRun {
                    from: clamped_at,
                    to: clamped_at + count,
                    len: moved,
                },
            ],
        )
    }

    /// Delete `count` rows starting at `at`, closing the gap. On error
    /// nothing changes.
    pub(crate) fn delete_rows(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 || at >= self.row_count {
            return Ok(());
        }

        let clamped_count = count.min(self.row_count - at);
        let old = self.row_count;
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                paged.move_rows(at + clamped_count, at, old);
            }
            self.set_row_count(old - clamped_count);
            return Ok(());
        }

        self.rebuild_rows(
            old - clamped_count,
            &[
                RowRun {
                    from: 0,
                    to: 0,
                    len: at,
                },
                RowRun {
                    from: at + clamped_count,
                    to: at,
                    len: old - at - clamped_count,
                },
            ],
        )
    }

    /// Shift columns `[at, n_cols)` right by `count`, opening blank columns. Columns that
    /// are pushed past Excel's last one go. On error nothing changes.
    pub(crate) fn insert_cols(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 {
            return Ok(());
        }

        let clamped_at = at.min(self.n_cols);
        let old_cols = self.n_cols;
        let new_cols = length_after_insert(old_cols, count, Axis::Column);
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                let staying = clamped_at + new_cols.saturating_sub(clamped_at + count);
                paged.insert_cols(clamped_at, count, staying..old_cols);
            }
            self.n_cols = new_cols;
            return Ok(());
        }

        self.rebuild_cols(new_cols, |column| {
            if column < clamped_at {
                Some(column)
            } else {
                (column >= clamped_at + count).then(|| column - count)
            }
        })
    }

    /// Delete `count` columns starting at `at`, closing the gap. On error
    /// nothing changes.
    pub(crate) fn delete_cols(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 || at >= self.n_cols {
            return Ok(());
        }

        let clamped_count = count.min(self.n_cols - at);
        let new_cols = self.n_cols - clamped_count;
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                paged.delete_cols(at, clamped_count);
            }
            self.n_cols = new_cols;
            return Ok(());
        }

        self.rebuild_cols(new_cols, |column| {
            Some(if column < at {
                column
            } else {
                column + clamped_count
            })
        })
    }
}
