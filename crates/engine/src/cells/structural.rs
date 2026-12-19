//! Structural edits of a sheet's cells: inserting and deleting rows and
//! columns. Dense storage copies each run of rows or each column into new
//! buffers; paged storage renumbers its pages and blocks without copying.

use super::{try_dense_buffers, CellStorage, RowRun};

impl CellStorage {
    /// Rebuilds the dense buffers with `new_rows` rows, copying each run of
    /// old rows in every column. On error nothing changes.
    fn rebuild_rows(&mut self, new_rows: usize, runs: &[RowRun]) -> Result<(), String> {
        self.changed();
        let (mut kind, mut payload, mut style) = try_dense_buffers(self.n_cols, new_rows)?;
        self.invalidate_derived();

        for column in 0..self.n_cols {
            let old_base = column * self.row_count;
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
        self.row_count = new_rows;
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
            let old = source_col * rows..(source_col + 1) * rows;
            let new = new_col * rows..(new_col + 1) * rows;
            kind[new.clone()].copy_from_slice(&self.kind[old.clone()]);
            payload[new.clone()].copy_from_slice(&self.payload[old.clone()]);
            style[new].copy_from_slice(&self.style[old]);
        }

        self.kind = kind;
        self.payload = payload;
        self.style = style;
        self.n_cols = new_cols;
        Ok(())
    }

    /// Shift rows `[at, row_count)` down by `count`, opening a blank gap.
    /// Fails only when the row count would overflow `usize`.
    pub(crate) fn insert_rows(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 {
            return Ok(());
        }

        let clamped_at = at.min(self.row_count);
        let old = self.row_count;
        let new_count = old
            .checked_add(count)
            .ok_or_else(|| format!("{old} rows plus {count} rows overflow the row count"))?;
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                paged.move_rows(clamped_at, clamped_at + count, old);
            }
            self.row_count = new_count;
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
                    len: old - clamped_at,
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
            self.row_count = old - clamped_count;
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

    /// Shift columns `[at, n_cols)` right by `count`, opening blank columns.
    /// On error nothing changes.
    pub(crate) fn insert_cols(&mut self, at: usize, count: usize) -> Result<(), String> {
        self.changed();
        if count == 0 {
            return Ok(());
        }

        let clamped_at = at.min(self.n_cols);
        let old_cols = self.n_cols;
        let new_cols = old_cols
            .checked_add(count)
            .ok_or_else(|| format!("{old_cols} columns plus {count} columns overflow"))?;
        if self.is_paged() {
            self.invalidate_derived();
            if let Some(paged) = &mut self.paged {
                paged.insert_cols(clamped_at, count);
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
