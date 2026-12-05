//! Writes wasm-ld's map of the linked engine where `SHEETWRITE_LINK_MAP` says.
//! The family split (`scripts/engine-families.ts`) reads each data object's
//! address and size from it, to move the data only one family uses into that
//! family's module. A link argument from here leaves `RUSTFLAGS` to the caller.

#[allow(
    clippy::print_stdout,
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    reason = "cargo reads a build script's instructions from its standard output, and the \
              link map's path comes from the environment"
)]
fn main() {
    println!("cargo:rerun-if-env-changed=SHEETWRITE_LINK_MAP");
    if let Ok(path) = std::env::var("SHEETWRITE_LINK_MAP") {
        println!("cargo:rustc-link-arg-cdylib=--Map={path}");
    }
}
