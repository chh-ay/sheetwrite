//! Engine tests through the `CellStore` interface, one file per behaviour
//! owner. `support` holds the fixtures they share.

use super::*;
use crate::sheet::cells::checked_dense_cell_count;
use crate::sheet::cells::encode_num;
use crate::sheet::cells::payload_is_str;
use crate::sheet::cells::DEFAULT_MAX_PAGED_DIRTY_CELLS;
use crate::sheet::cells::MAX_DENSE_CELLS;
use crate::sheet::sheet_handle::SheetHandle;
use support::*;

pub(crate) mod live_bytes;
pub(crate) mod support;

mod cell_shift;
mod chains;
mod circular;
mod external_reference;
mod formula_syntax;
mod formula_text;
mod formulas_e2e;
mod functions;
mod growing_while_calculating;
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
mod sort_order;
mod spill;
mod spill_holders;
mod spill_order;
mod storage;
mod structural;
mod structural_edit;
mod tables;
mod transfer;
mod window;
mod written_size;
