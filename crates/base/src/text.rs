//! Which texts are equal, and which comes first.

pub(crate) mod name_key;
pub(crate) mod sheet_name_key;
pub(crate) mod text_order;
#[cfg(test)]
mod text_order_tests;

pub use name_key::{is_same_name, name_key};
pub use sheet_name_key::sheet_name_key;
pub use text_order::{compare_texts, push_text_key};
