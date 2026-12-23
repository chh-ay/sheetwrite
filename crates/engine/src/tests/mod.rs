//! Engine tests through the `CellStore` interface, one file per behaviour
//! owner. `support` holds the fixtures they share.

use super::*;
use crate::cells::{
    checked_dense_cell_count, encode_num, payload_is_str, DEFAULT_MAX_PAGED_DIRTY_CELLS,
    MAX_DENSE_CELLS,
};
use crate::memory::{StoreMemoryStats, SPILL_OWNERS};
use crate::sheet_handle::SheetHandle;

pub(crate) mod support;
use support::*;

mod cell_shift;
mod chains;
mod circular;
mod external_reference;
mod formula_syntax;
mod formula_text;
mod formulas_e2e;
mod functions;
mod indirect;
mod iteration;
mod local_paged;
mod missing_module;
mod moves;
mod named_formula;
mod nested_brackets;
mod number_search;
mod operator_chains;
mod paged;
mod past_the_edge;
mod query;
mod recalculation;
mod recursive_names;
mod reference_operators;
mod reference_sheets;
mod sort_order;
mod spill;
mod spill_holders;
mod storage;
mod structural;
mod structural_edit;
mod tables;
mod transfer;
mod unreadable_file_formulas;
mod window;
mod written_size;
