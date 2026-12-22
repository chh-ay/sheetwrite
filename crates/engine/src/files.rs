//! Files to sheets and sheets to files. The formats themselves are crates
//! without cells; this module turns what they read into cells and gives them
//! cells to write.

pub mod csv;
// No export uses it yet. Its code alone would make the pivot module 1.4 KB larger to download.
#[cfg(not(target_arch = "wasm32"))]
pub mod xlsx;
