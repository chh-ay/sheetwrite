//! Runs the steps of a saved query on columns of values, and translates saved queries to and
//! from Power Query's language. It knows no worksheet and fetches nothing.

#![deny(clippy::indexing_slicing)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod budget;
mod buffers;
mod calendar;
mod column;
mod condition;
mod csv;
mod execute;
mod group;
mod join;
mod keys;
mod limits;
mod mixed;
mod name_index;
mod power_query;
mod source;
mod source_json;
mod unpivot;

pub use buffers::TextParts;
pub use column::{Batch, Column, ColumnParts, ColumnValues, MixedParts, Value};
pub use execute::execute;
pub use limits::{Diagnostic, Limits};
pub use power_query::{emit_section, import_section, Loss, Section, SectionImport, Unsupported};
pub use source::parse_source;
