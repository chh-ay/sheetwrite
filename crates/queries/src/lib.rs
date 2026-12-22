//! An opt-in columnar query engine with no worksheet evaluator or network access.

#![deny(clippy::indexing_slicing)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod budget;
mod buffers;
mod calendar;
mod column;
mod column_input;
mod convert;
mod csv;
mod execute;
mod group;
mod join;
mod json;
mod keys;
#[expect(
    clippy::min_ident_chars,
    reason = "Power Query's formula language is called M; the module carries its name"
)]
mod m;
mod mixed;
mod name_key;
mod plan;
mod plan_wire;
mod power_query_exports;
mod predicate;
mod source;
mod source_json;
mod transport;
mod unpivot;
mod wire;

pub use column::{Batch, Column, Value};
pub use execute::execute;
pub use m::{
    decode_queries, emit_section, import_section, Loss, MQuery, MSource, MSourceKind, Section,
    SectionImport, Unsupported,
};
pub use plan::{
    Aggregate, AggregateOp, ColumnSpec, ColumnType, CompareOp, Diagnostic, ErrorPolicy, JoinKind,
    Limits, Literal, OutputColumn, Plan, Predicate, SourceSpec, Step,
};
pub use plan_wire::{decode_plan, PlanWire};
pub use source::parse_source;
