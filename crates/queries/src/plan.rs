//! Plans contain only data; executable callbacks and credentials are excluded.

pub(crate) const DEFAULT_MAX_ROWS: usize = 1_000_000;

/// The cell bound prevents wide projections from bypassing the row bound.
pub(crate) const DEFAULT_MAX_CELLS: usize = 16_000_000;

pub(crate) const DEFAULT_MAX_SOURCE_BYTES: usize = 64 * 1024 * 1024;

pub(crate) const DEFAULT_MAX_OUTPUT_BYTES: usize = 256 * 1024 * 1024;

pub(crate) const DEFAULT_MAX_STEPS: usize = 256;

pub(crate) const MAX_PREDICATE_DEPTH: usize = 64;

/// Ordered string pairs, such as a stable id and its new display name.
pub(crate) type StringPairs = Vec<(String, String)>;

/// Refresh-local resource ceilings; exceeding one returns a diagnostic, not partial output.
#[derive(Clone, Debug)]
pub struct Limits {
    pub max_rows: usize,
    pub max_cells: usize,
    pub max_source_bytes: usize,
    /// Most payload bytes one output may build, counted across all its columns.
    pub max_output_bytes: usize,
    pub max_steps: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rows: DEFAULT_MAX_ROWS,
            max_cells: DEFAULT_MAX_CELLS,
            max_source_bytes: DEFAULT_MAX_SOURCE_BYTES,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            max_steps: DEFAULT_MAX_STEPS,
        }
    }
}

impl Limits {
    /// Fails with a `limit` diagnostic when `rows` or `rows * columns` is over its bound. The
    /// multiplication is checked, so an expanding plan cannot wrap its cell count.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnType {
    Number,
    Logical,
    Text,
    /// Whole days since 1970-01-01.
    Date,
    /// Microseconds since 1970-01-01T00:00:00, without a time zone.
    DateTime,
    Mixed,
}

/// Stable identity and display name are separate so rename cannot break later steps.
#[derive(Clone, Debug)]
pub struct ColumnSpec {
    pub id: String,
    pub name: String,
    pub column_type: ColumnType,
}

#[derive(Clone, Debug)]
pub enum SourceSpec {
    /// A JSON document whose rows are the objects of one array.
    Json {
        /// Declared columns, matched to object members by name.
        columns: Vec<ColumnSpec>,
        /// Member names leading from the root to the row array; empty means the root.
        path: Vec<String>,
    },
    Csv {
        /// Declared columns, matched to headers by name or else taken in order.
        columns: Vec<ColumnSpec>,
        /// Field separator; an ASCII byte other than a quote, a line break or zero.
        delimiter: u8,
        headers: bool,
        /// Whether an empty field reads as null rather than empty text.
        empty_is_null: bool,
    },
}

#[derive(Clone, Debug)]
pub enum Literal {
    Null,
    Logical(bool),
    Number(f64),
    Text(String),
}

/// Relational operators use M null semantics; equality keeps null equal to itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Neq,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Clone, Debug)]
pub enum Predicate {
    Compare {
        column: String,
        op: CompareOp,
        value: Literal,
    },
    IsNull {
        column: String,
    },
    /// The value of a logical column itself; unlike `= true`, null stays null.
    IsTrue {
        column: String,
    },
    Contains {
        column: String,
        text: String,
    },
    And {
        predicates: Vec<Self>,
    },
    Or {
        predicates: Vec<Self>,
    },
    /// Negates a predicate; null stays null.
    Not {
        predicate: Box<Self>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorPolicy {
    /// A value that cannot be converted becomes a `conversion` error; earlier errors stay.
    Error,
    /// Such a value and every earlier error become null, as with `Table.ReplaceErrorValues`.
    Null,
}

/// Semi/anti joins return only one side; outer joins fill absent cells with null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Right,
    Full,
    LeftSemi,
    RightSemi,
    LeftAnti,
    RightAnti,
}

impl JoinKind {
    #[must_use]
    pub const fn keeps_left(self) -> bool {
        !matches!(self, Self::RightSemi | Self::RightAnti)
    }

    #[must_use]
    pub const fn keeps_right(self) -> bool {
        !matches!(self, Self::LeftSemi | Self::LeftAnti)
    }
}

/// Every fold except `CountRows` skips nulls, and an error in the input column makes the
/// result that error.
#[derive(Clone, Copy, Debug)]
pub enum AggregateOp {
    /// Number of rows in the group, nulls included.
    CountRows,
    Count,
    /// Sum of the numbers; null when there are none.
    Sum,
    /// Mean of the numbers; null when there are none.
    Average,
    Min,
    Max,
}

#[derive(Clone, Debug)]
pub struct Aggregate {
    pub id: String,
    pub name: String,
    pub op: AggregateOp,
    /// Stable id of the input column; `None` only for `CountRows`.
    pub column: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OutputColumn {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub enum Step {
    Filter {
        predicate: Predicate,
    },
    /// Keeps the listed columns, in the listed order.
    Select {
        columns: Vec<String>,
    },
    Rename {
        columns: Vec<(String, String)>,
    },
    ChangeType {
        column: String,
        column_type: ColumnType,
        on_error: ErrorPolicy,
    },
    Join {
        input: String,
        /// Pairs of left and right key column ids.
        keys: Vec<(String, String)>,
        join: JoinKind,
    },
    Group {
        keys: Vec<String>,
        aggregates: Vec<Aggregate>,
    },
    /// Turns the listed columns into attribute and value rows, skipping nulls.
    Unpivot {
        columns: Vec<String>,
        attribute: OutputColumn,
        value: OutputColumn,
    },
}

/// Execution order is list order; a failure inside a step records its zero-based step index.
pub type Plan = Vec<Step>;
