/// What one run may take. Exceeding one gives a diagnostic, not partial output.
#[derive(Clone, Debug)]
pub struct Limits {
    pub max_rows: usize,
    /// Keeps a wide projection from bypassing the bound on rows.
    pub max_cells: usize,
    pub max_source_bytes: usize,
    /// Most payload bytes one output may build, counted across all its columns.
    pub max_output_bytes: usize,
    pub max_steps: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rows: 1_000_000,
            max_cells: 16_000_000,
            max_source_bytes: 64 * 1024 * 1024,
            max_output_bytes: 256 * 1024 * 1024,
            max_steps: 256,
        }
    }
}

impl Limits {
    /// Fails with a `limit` diagnostic when `rows` or `rows * columns` is over its bound. The
    /// multiplication is checked, so an expanding step cannot wrap its cell count.
    pub fn shape(&self, rows: usize, columns: usize) -> Result<(), Diagnostic> {
        let cells = rows.checked_mul(columns).ok_or_else(Diagnostic::limit)?;
        if rows > self.max_rows || cells > self.max_cells || u32::try_from(rows).is_err() {
            return Err(Diagnostic::limit());
        }

        Ok(())
    }
}

/// Stable machine-readable failure context; it never contains source values or secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub step: Option<usize>,
    pub column: Option<String>,
    pub row: Option<usize>,
}

impl Diagnostic {
    #[must_use]
    pub fn new(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            step: None,
            column: None,
            row: None,
        }
    }

    #[must_use]
    pub fn limit() -> Self {
        Self::new("limit")
    }

    #[must_use]
    pub fn column(id: &str) -> Self {
        Self {
            column: Some(id.to_owned()),
            ..Self::new("column")
        }
    }
}
